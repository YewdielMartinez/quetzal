//! Tasks between apps: "Enviar a Selachi" and the tasks Selachi and Dronte ask for.

use eco_link::{Reply, Request, Responder};
use eco_tasks::{Actor, NewTask, Priority, Task, TaskError};
use gpui::{AppContext as _, Context, Window};
use mk_ui::toast::Toast;

use super::open::{checked_dir, now};
use crate::app::QuetzalApp;
use crate::eco::{self, Draft};

/// The composer text for a task. Selachi only fills it; the user sends it.
pub fn prompt_of(task: &Task) -> String {
    let mut text = format!("Tarea: {}\n", task.title);
    let body = task.body.trim();
    if !body.is_empty() {
        text.push_str(&format!("\n{body}\n"));
    }
    if let Some(plan) = &task.plan {
        text.push_str(&format!("\nPlan: {plan}\n"));
    }
    if !task.links.is_empty() {
        text.push_str(&format!("\nVínculos:\n- {}\n", task.links.join("\n- ")));
    }
    text.push_str(&format!("\nId de la tarea: {}\n", task.id));
    text
}

/// Whether a refusal means the other app is too old for the request.
pub fn too_old(message: &str) -> bool {
    let message = message.to_lowercase();
    ["admite", "unknown message type", "unsupported protocol"]
        .iter()
        .any(|m| message.contains(m))
}

impl QuetzalApp {
    pub fn send_task_to_selachi(&mut self, cx: &mut Context<Self>) {
        if !self.settings.ecosystem.bridge_selachi {
            self.toast(
                Toast::warning("Ese puente está desactivado en Configuración"),
                cx,
            );
            return;
        }
        if !self.flush_detail(cx) {
            return;
        }
        let Some(detail) = &self.tasks.detail else {
            return;
        };
        let mut task = detail.task.clone();
        task.body = detail.editor.read(cx).text().to_string();
        let project = self
            .scope_of_dir(&detail.dir)
            .and_then(|s| s.project.clone());
        let bridge = self.bridge.clone();
        let work = cx.background_spawn(async move {
            let project = project.map(|p| {
                super::load::project_id(&p).unwrap_or_else(|| p.to_string_lossy().into_owned())
            });
            bridge.start_task(Request::StartTask {
                project,
                text: prompt_of(&task),
                task_uri: Some(format!("quetzal://task/{}", task.id)),
            })
        });
        cx.spawn(async move |this, cx| {
            let result = work.await;
            let _ = this.update(cx, |app, cx| {
                let toast = match result {
                    Ok(()) => Toast::success("Añadido al mensaje de Selachi, sin enviar"),
                    Err(e) if too_old(&e.to_string()) => Toast::warning("Actualiza Selachi"),
                    Err(e) => Toast::error(e.to_string()),
                };
                app.toast(toast, cx);
            });
        })
        .detach();
    }

    /// A task another app asked for. `queued` is its number when it was already acknowledged.
    pub(crate) fn create_received_task(
        &mut self,
        draft: Draft,
        responder: Option<Responder>,
        queued: Option<u64>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(service) = self.service.clone() else {
            eco::answer(responder, Reply::error("la bóveda no está abierta"));
            return;
        };
        // Selachi may have added the project since the vault was opened.
        let unknown = draft.project.as_ref().is_some_and(|p| !p.trim().is_empty());
        let projects = self.selachi_projects(unknown, cx);
        let vault_dir = self.vault_dir.clone();
        cx.spawn_in(window, async move |this, cx| {
            let projects = projects.await;
            let mounted = (!projects.is_empty()).then(|| service.mount(projects));
            if let Some(mounted) = mounted {
                if let Ok((true, changes)) = mounted.await {
                    let _ = this.update(cx, |app, cx| app.on_changes(&changes, cx));
                }
            }
            let shared = service.shared();
            let wanted = draft.project.clone();
            let found = cx
                .background_spawn(async move {
                    eco::resolve_project(&crate::service::read(&shared), wanted.as_deref())
                })
                .await;
            let written = match found {
                Ok(project) => {
                    let folder = project.as_ref().map(|p| p.path.clone());
                    let dir = match &folder {
                        Some(p) => p.join(".selachi").join("notes").join("tareas"),
                        None => vault_dir.join("Tareas"),
                    };
                    let name = project.map(|p| p.name).unwrap_or_default();
                    let new = new_task(&draft);
                    let done = this.update(cx, |app, _| {
                        app.tasks.writers.run(&dir, move |store| {
                            checked_dir(&vault_dir, folder.as_deref())
                                .map_err(TaskError::Invalid)?;
                            if let Some(project) = &folder {
                                quetzal_mcp::ensure_project_id(project, &name);
                            }
                            store.create(vec![new], &Actor::User, &now())
                        })
                    });
                    let Ok(done) = done else {
                        return;
                    };
                    match done.await {
                        Ok(Ok(mut tasks)) => tasks.pop().ok_or_else(|| "no se creó".to_string()),
                        Ok(Err(e)) => Err(e.to_string()),
                        Err(_) => Err("el hilo de escritura terminó".into()),
                    }
                }
                Err(e) => Err(e),
            };
            let _ = this.update(cx, |app, cx| match written {
                Ok(task) => {
                    app.queued_done(queued, true);
                    app.index_written(vec![task.path.clone()], cx);
                    app.toast(
                        Toast::success(format!("Tarea recibida: {}", task.title)),
                        cx,
                    );
                    eco::answer(responder, Reply::ok(format!("quetzal://task/{}", task.id)));
                }
                Err(e) => {
                    app.queued_done(queued, false);
                    let kept = if queued.is_some() {
                        ". Sigue en cola para el próximo arranque"
                    } else {
                        ""
                    };
                    app.toast(
                        Toast::error(format!("No se pudo crear la tarea: {e}{kept}")),
                        cx,
                    );
                    eco::answer(responder, Reply::error(e));
                }
            });
        })
        .detach();
    }
}

fn new_task(draft: &Draft) -> NewTask {
    let extra = draft.task.clone().unwrap_or_default();
    let title = eco::file_stem(&draft.title);
    // A title the file name cannot hold whole stays in the description.
    let body = if draft.title.trim().chars().count() > title.chars().count() + 4 {
        format!("{}\n\n{}", draft.title.trim(), draft.body)
    } else {
        draft.body.clone()
    };
    NewTask {
        title,
        body,
        links: extra.links,
        priority: extra.priority.as_deref().and_then(Priority::parse),
        ..NewTask::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_prompt_carries_the_task_and_old_apps_are_recognised() {
        let mut task = crate::tasks::model::tests::task(1, "Login", "todo", 1.0);
        task.body = "Arreglar".into();
        task.links = vec!["dronte://query/1".into()];
        task.plan = Some("[[Plan login]]".into());
        let text = prompt_of(&task);
        for part in [
            "Tarea: Login",
            "Arreglar",
            "[[Plan login]]",
            "dronte://query/1",
            "t-000001",
        ] {
            assert!(text.contains(part), "{part} in {text}");
        }
        assert!(too_old(
            "Esta versión de Selachi aún no admite iniciar tareas"
        ));
        assert!(too_old("unknown message type `start_task`"));
        assert!(!too_old("no hay nada que añadir"));
    }
}
