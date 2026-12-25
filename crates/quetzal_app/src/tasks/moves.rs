//! Drag and keyboard moves on the board.

use std::collections::BTreeMap;
use std::path::PathBuf;

use eco_tasks::{Actor, GroupBy, TaskId, TaskPatch};
use gpui::Context;
use mk_ui::toast::Toast;
use mk_ui::KanbanMove;

use super::grouping;
use super::model::{self, Filter, OTHER};
use super::open::now;
use crate::app::QuetzalApp;

impl QuetzalApp {
    /// A card dropped elsewhere: the column sets the `status`, the neighbours the `order`.
    pub fn move_card(&mut self, m: &KanbanMove, cx: &mut Context<Self>) {
        let layout = self.tasks.layout.clone();
        let find = |card: &gpui::SharedString| layout.by_card.get(card).copied();
        let Some(moved) = find(&m.card) else {
            return;
        };
        let item = &layout.items[moved];
        let to = m.to.as_ref();
        let group = self.tasks.board().view.group_by;
        if group != GroupBy::Status {
            let Some(column) = layout.columns.iter().find(|c| c.id == to) else {
                return;
            };
            let tags = grouping::tag_columns(&layout.items, &self.tasks.scope, &self.tasks.board());
            let Some(patch) =
                grouping::patch_for(group, &item.task, column.value.as_deref(), &tags)
            else {
                return;
            };
            // Another of its tags may come first, or be a column too.
            if let Some(next) = &patch.tags {
                let mut after = item.task.clone();
                after.tags.clone_from(next);
                let lands = grouping::column_of(group, &after, &tags);
                if lands != to {
                    let title = layout.columns.iter().find(|c| c.id == lands);
                    let title = title.map_or_else(String::new, |c| c.title.clone());
                    self.toast(
                        Toast::info(format!(
                            "La tarea queda en «{title}» porque también tiene esa etiqueta"
                        )),
                        cx,
                    );
                }
            }
            let (dir, id) = (item.dir().to_path_buf(), item.task.id.clone());
            self.patch_task(dir, id, patch, cx);
            return;
        }
        if to == OTHER && m.from.as_ref() != OTHER {
            self.toast(
                Toast::info("«Otras» reúne estados sin columna: no se puede mover ahí"),
                cx,
            );
            return;
        }
        // The whole column, also what a filter hides.
        let columns = model::columns(
            &layout.items,
            &self.tasks.scope,
            &self.tasks.board(),
            &Filter::default(),
        );
        let column: Vec<usize> = columns
            .iter()
            .find(|c| c.id == to)
            .map(|c| c.cards.iter().copied().filter(|&i| i != moved).collect())
            .unwrap_or_default();
        let orders: Vec<(TaskId, f64)> = column
            .iter()
            .map(|&i| (layout.items[i].task.id.clone(), layout.items[i].task.order))
            .collect();
        let neighbour = |card: &Option<gpui::SharedString>| {
            let index = find(card.as_ref()?)?;
            Some(layout.items[index].task.id.clone())
        };
        let changes = model::plan_move(
            &orders,
            (&item.task.id, item.task.order),
            neighbour(&m.before).as_ref(),
            neighbour(&m.after).as_ref(),
        );
        let status =
            (to != OTHER && !item.task.status.eq_ignore_ascii_case(to)).then(|| to.to_string());
        let mut patches: BTreeMap<TaskId, TaskPatch> = changes
            .into_iter()
            .map(|(id, order)| {
                let patch = TaskPatch {
                    order: Some(order),
                    ..TaskPatch::default()
                };
                (id, patch)
            })
            .collect();
        if let Some(status) = status {
            patches.entry(item.task.id.clone()).or_default().status = Some(status);
        }
        // Each folder writes its own.
        let mut folders: BTreeMap<PathBuf, Vec<(TaskId, TaskPatch)>> = BTreeMap::new();
        for (id, patch) in patches {
            let owner = column
                .iter()
                .chain([&moved])
                .find(|&&i| layout.items[i].task.id == id);
            if let Some(&owner) = owner {
                let dir = layout.items[owner].dir().to_path_buf();
                folders.entry(dir).or_default().push((id, patch));
            }
        }
        let board = self.tasks.board();
        for (dir, patches) in folders {
            let (job, board) = (patches.clone(), board.clone());
            self.task_write(
                dir,
                patches,
                move |store| {
                    job.into_iter()
                        .map(|(id, patch)| store.update(&id, patch, &Actor::User, &board, &now()))
                        .collect()
                },
                |_, _, _| {},
                cx,
            );
        }
    }
}
