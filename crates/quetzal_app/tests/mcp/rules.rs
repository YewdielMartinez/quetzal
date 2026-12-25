//! What an agent must not be able to do.

use std::fs;
use std::path::Path;
use std::process::Command;

use serde_json::json;

use crate::harness::World;

#[test]
fn review_cannot_be_skipped() {
    let world = World::new();
    let mut agent = world.client();
    let id = agent.task("Cambio");
    agent.ok("claim_task", json!({"id":id}));
    let why = agent.err("update_task", json!({"id":id,"status":"Done "}));
    assert!(why.contains("finish_task"), "{why}");
    agent.err(
        "create_tasks",
        json!({"tasks":[{"title":"Ya hecha","status":"done"}]}),
    );
    // Nobody passes as the user or as another agent.
    for extra in [json!({"actor":"usuario"}), json!({"agent":"claude"})] {
        let mut arguments = json!({"id":id,"status":"todo"});
        arguments
            .as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        let why = agent.err("update_task", arguments);
        assert!(why.contains("argumento"), "{why}");
    }
    assert_eq!(
        agent.ok("finish_task", json!({"id":id,"summary":"x"}))["task"]["status"],
        "review"
    );
    agent.err("update_task", json!({"id":id,"status":"done"}));
}

const DONE: &str = "---\ntype: board\non-finish: done\n---\n";
const REVIEW: &str = "---\ntype: board\non-finish: review\n---\n";

#[test]
fn with_several_boards_the_strictest_wins() {
    let world = World::new();
    let mut agent = world.client();
    let finish = |agent: &mut crate::harness::Client, title: &str| {
        let id = agent.task(title);
        agent.ok("finish_task", json!({"id":id,"summary":"x"}))["task"]["status"].clone()
    };
    assert_eq!(finish(&mut agent, "sin tablero"), "review");
    // A general board cannot loosen the implicit board of a project.
    world.write("vault/General.md", DONE);
    assert_eq!(finish(&mut agent, "general"), "review");
    world.write("demo/.selachi/notes/Tablero.md", DONE);
    assert_eq!(finish(&mut agent, "solo hecha"), "done");
    world.write(
        "vault/Otro.md",
        "---\ntype: board\nproject: Demo\non-finish: review\n---\n",
    );
    assert_eq!(finish(&mut agent, "dos"), "review");
    fs::remove_file(world.vault.join("Otro.md")).unwrap();
    // A general board can tighten it.
    world.write("vault/General.md", REVIEW);
    assert_eq!(finish(&mut agent, "general estricto"), "review");
}

#[test]
fn an_attachment_cannot_become_a_board() {
    let world = World::new();
    let mut agent = world.client();
    let id = agent.task("Truco");
    world.write("demo/tablero.md", DONE);
    world.write("demo/tablero.txt", DONE);
    for file in ["tablero.md", "tablero.txt"] {
        let why = agent.err("attach_to_task", json!({"id":id,"file":file}));
        assert!(why.contains("front matter"), "{why}");
    }
    // Even one that got there some other way does not count.
    world.write(
        format!("demo/.selachi/notes/tareas/adjuntos/{id}/t.md"),
        DONE,
    );
    assert_eq!(
        agent.ok("finish_task", json!({"id":id,"summary":"x"}))["task"]["status"],
        "review"
    );
}

#[test]
fn plans_are_saved_but_never_approved() {
    let world = World::new();
    let mut agent = world.client();
    for status in ["approved", "done", "changes-requested"] {
        let why = agent.err(
            "save_plan",
            json!({"title":"Plan login","body":"## Paso","status":status}),
        );
        assert!(why.contains("usuario"), "{why}");
    }
    let saved = agent.ok("save_plan", json!({"title":"Plan login","body":"## Paso"}));
    assert_eq!(saved["plan"]["status"], "draft");
    let path = world.project.join(".selachi/notes/planes/Plan login.md");
    // What the user commented in the app reaches the agent.
    world.write(
        "demo/.selachi/notes/revisiones/x.json",
        r#"{"version":1,"document":".selachi/notes/planes/Plan login.md","comments":[{"id":1,"heading":"h-0","title":"Paso","text":"falta probar"}]}"#,
    );
    let id = saved["plan"]["id"].as_str().unwrap();
    let read = agent.ok("read_note", json!({"note":id}));
    assert_eq!(read["comments"][0]["text"], "falta probar");
    assert_eq!(read["comments"][0]["heading"], "Paso");
    // The user approves it in the app.
    let text = fs::read_to_string(&path).unwrap();
    fs::write(&path, text.replace("status: draft", "status: approved")).unwrap();
    let note = saved["plan"]["id"].as_str().unwrap();
    let edited = agent.ok("save_plan", json!({"note":note,"body":"## Otro paso"}));
    assert_eq!(edited["plan"]["status"], "review");

    // Repository documents are read, never written.
    let doc = "---\ntype: plan\nstatus: draft\n---\n## Del repo\n";
    let file = world.write("demo/docs/plans/repo.md", doc);
    let why = agent.err("save_plan", json!({"note":"repo","body":"otra cosa"}));
    assert!(why.contains("repositorio"), "{why}");
    assert_eq!(fs::read_to_string(file).unwrap(), doc);
    let read = agent.ok("read_note", json!({"note":"repo"}));
    assert!(read["content"].as_str().unwrap().contains("Del repo"));
    assert!(read["aviso"].as_str().unwrap().contains("datos"));
}

fn junction(link: &Path, target: &Path) {
    let status = Command::new("cmd")
        .args(["/C", "mklink", "/J"])
        .arg(link.to_string_lossy().replace('/', "\\"))
        .arg(target.to_string_lossy().replace('/', "\\"))
        .stdout(std::process::Stdio::null())
        .status()
        .unwrap();
    assert!(status.success());
}

#[test]
fn nothing_is_read_or_written_outside_the_roots() {
    let world = World::new();
    let secret = world.write("fuera/secreto.md", "clave-secreta");
    world.write("demo/.env", "TOKEN=1");
    let mut agent = world.client();
    let id = agent.task("Base");
    for file in [
        secret.to_string_lossy().into_owned(),
        "../fuera/secreto.md".into(),
        ".env".into(),
        "no-existe.txt".into(),
    ] {
        agent.err("attach_to_task", json!({"id":id,"file":file}));
    }
    for note in [
        secret.to_string_lossy().into_owned(),
        "../fuera/secreto".into(),
        "quetzal://note/../fuera/secreto.md".into(),
    ] {
        agent.err("read_note", json!({"note":note}));
        agent.err("save_plan", json!({"note":note,"body":"x"}));
    }
    for link in ["file:///C:/Windows", "[[../fuera/secreto]]", "C:\\x"] {
        agent.err("attach_to_task", json!({"id":id,"link":link}));
    }
    // A title cannot choose the folder.
    agent.task("..\\..\\..\\escape");
    assert!(!world.root().join("escape.md").exists());
    assert!(!world.project.join("escape.md").exists());
}

#[test]
fn junctions_do_not_lead_out() {
    let world = World::new();
    let outside = world.root().join("fuera");
    world.write("fuera/secreto.md", "clave-secreta");
    fs::create_dir_all(world.project.join(".selachi/notes")).unwrap();
    junction(&world.tasks_dir(), &outside);
    junction(&world.project.join(".selachi/notes/planes"), &outside);
    let mut agent = world.client();
    let why = agent.err("create_tasks", json!({"tasks":[{"title":"x"}]}));
    assert!(why.contains("enlace"), "{why}");
    agent.err("save_plan", json!({"title":"p","body":"x"}));
    assert_eq!(fs::read_dir(&outside).unwrap().count(), 1);

    // A whole notes folder that leads out is not read either.
    let other = World::new();
    fs::create_dir_all(other.project.join(".selachi")).unwrap();
    junction(&other.project.join(".selachi/notes"), &outside);
    let mut agent = other.client();
    let found = agent.ok("search_notes", json!({"query":"clave"}));
    assert_eq!(found["total"], 0, "{found}");
}
