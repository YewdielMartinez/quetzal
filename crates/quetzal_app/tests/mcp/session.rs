use std::fs;
use std::thread;

use serde_json::json;

use crate::harness::World;

#[test]
fn create_claim_work_and_finish_goes_to_review() {
    let world = World::new();
    let mut agent = world.client();
    let made = agent.ok(
        "create_tasks",
        json!({"tasks":[
            {"title":"Diseñar esquema","priority":"high","due":"2026-12-30","tags":["db"]},
            {"title":"Login","blocked_by":["Diseñar esquema"],"body":"- [ ] formulario"}
        ]}),
    );
    let first = made["tasks"][0]["id"].as_str().unwrap().to_string();
    let second = made["tasks"][1]["id"].as_str().unwrap().to_string();
    assert!(world.tasks_dir().join("Login.md").is_file());
    // Creating a task gives the project its identity.
    assert!(world.project.join(".selachi/project.json").is_file());

    let blocked = agent.err("claim_task", json!({"id":second}));
    assert!(blocked.contains("Bloqueada"), "{blocked}");

    let claimed = agent.ok("claim_task", json!({"id":first}));
    let me = claimed["task"]["agent"].as_str().unwrap().to_string();
    assert!(me.starts_with("claude-") && me.len() > 10, "{me}");
    assert_eq!(claimed["task"]["status"], "in-progress");

    agent.ok(
        "comment_task",
        json!({"id":first,"text":"Voy por las tablas"}),
    );
    agent.ok(
        "attach_to_task",
        json!({"id":first,"link":"dronte://table/local/app/users"}),
    );
    world.write("demo/salida.log", "todo bien");
    let attached = agent.ok("attach_to_task", json!({"id":first,"file":"salida.log"}));
    let link = format!("[[tareas/adjuntos/{first}/salida.log]]");
    assert!(attached["task"]["links"].to_string().contains(&link));
    assert!(world
        .tasks_dir()
        .join(format!("adjuntos/{first}/salida.log"))
        .is_file());

    let full = agent.ok("get_task", json!({"id":first}));
    assert!(full["task"]["log"]
        .to_string()
        .contains("Voy por las tablas"));

    let mine = agent.ok("list_tasks", json!({"agent":"me"}));
    assert_eq!(mine["total"], 1);
    assert_eq!(mine["you"], me.as_str());

    let done = agent.ok("finish_task", json!({"id":first,"summary":"Esquema listo"}));
    assert_eq!(done["task"]["status"], "review");
    let text = fs::read_to_string(world.tasks_dir().join("Diseñar esquema.md")).unwrap();
    assert!(text.contains("status: review") && text.contains("Terminó: Esquema listo"));
    assert!(agent.close());
}

#[test]
fn release_returns_the_task() {
    let world = World::new();
    let mut agent = world.client();
    let id = agent.task("Una");
    agent.ok("claim_task", json!({"id":id}));
    let released = agent.ok("release_task", json!({"id":id}));
    assert_eq!(released["task"]["status"], "todo");
    assert_eq!(released["task"]["agent"], serde_json::Value::Null);
}

#[test]
fn two_sessions_with_one_name_cannot_both_take_a_task() {
    let world = World::new();
    let mut one = world.client();
    let mut two = world.client();
    for round in 0..8 {
        let id = one.task(&format!("Carrera {round}"));
        let body = json!({"jsonrpc":"2.0","id":900,"method":"tools/call",
            "params":{"name":"claim_task","arguments":{"id":id}}})
        .to_string();
        let replies = thread::scope(|scope| {
            [&mut one, &mut two]
                .map(|client| {
                    let body = body.clone();
                    scope.spawn(move || {
                        client.send_raw(body.as_bytes());
                        client.read()
                    })
                })
                .map(|handle| handle.join().unwrap())
        });
        let lost: Vec<_> = replies
            .iter()
            .filter(|r| r["result"]["isError"] == true)
            .collect();
        assert_eq!(lost.len(), 1, "{replies:?}");
        let why = lost[0]["result"]["content"][0]["text"].as_str().unwrap();
        assert!(why.contains("La tiene claude-"), "{why}");
    }
}

#[test]
fn the_host_can_keep_one_identity_across_restarts() {
    let world = World::new();
    let start = || {
        let mut client = world.raw_client(&world.project, &[("QUETZAL_SESSION_ID", "chat-7")]);
        client.initialize("codex-mcp-client");
        client
    };
    let mut first = start();
    let id = first.task("Larga");
    let claimed = first.ok("claim_task", json!({"id":id}));
    assert!(first.close());
    let mut second = start();
    let done = second.ok("finish_task", json!({"id":id,"summary":"ok"}));
    assert_eq!(done["task"]["agent"], claimed["task"]["agent"]);
    assert!(done["task"]["agent"]
        .as_str()
        .unwrap()
        .starts_with("codex-"));
}

#[test]
fn a_worktree_uses_the_main_project_tasks() {
    let world = World::new();
    let admin = world.project.join(".git/worktrees/wt");
    let worktree = world.root().join("wt");
    fs::create_dir_all(&admin).unwrap();
    fs::create_dir_all(worktree.join("src")).unwrap();
    world.write(
        "wt/.git",
        &format!("gitdir: {}\n", admin.to_string_lossy().replace('\\', "/")),
    );
    fs::write(
        admin.join("gitdir"),
        format!("{}\n", worktree.join(".git").to_string_lossy()),
    )
    .unwrap();

    let mut agent = world.client_in(&worktree.join("src"), "claude-code");
    agent.task("Desde el worktree");
    assert!(world.tasks_dir().join("Desde el worktree.md").is_file());
    assert!(!worktree.join(".selachi").exists());
    // A file of the worktree can be attached.
    world.write("wt/captura.txt", "x");
    let id = agent.task("Con captura");
    agent.ok("attach_to_task", json!({"id":id,"file":"../captura.txt"}));
}

#[test]
fn outside_a_project_tasks_need_a_destination() {
    let world = World::new();
    let elsewhere = world.root().join("data");
    let mut agent = world.client_in(&elsewhere, "gemini");
    let why = agent.err("create_tasks", json!({"tasks":[{"title":"x"}]}));
    assert!(why.contains("project") && why.contains("Demo"), "{why}");
    agent.ok(
        "create_tasks",
        json!({"project":"personal","tasks":[{"title":"Mía"}]}),
    );
    assert!(world.vault.join("Tareas/Mía.md").is_file());
    let by_name = agent.ok(
        "create_tasks",
        json!({"project":"demo","tasks":[{"title":"Del proyecto"}]}),
    );
    assert_eq!(by_name["tasks"][0]["project"], "Demo");
    assert_eq!(agent.ok("list_tasks", json!({}))["total"], 2);
}

#[test]
fn lists_and_long_notes_are_paged() {
    let world = World::new();
    let mut agent = world.client();
    let many: Vec<_> = (0..50)
        .map(|i| json!({"title":format!("T{i:02}")}))
        .collect();
    agent.ok("create_tasks", json!({ "tasks": many }));
    let too_many: Vec<_> = (0..51).map(|i| json!({"title":format!("U{i}")})).collect();
    let why = agent.err("create_tasks", json!({ "tasks": too_many }));
    assert!(why.contains("50"), "{why}");
    agent.task("Una más");
    let page = agent.ok("list_tasks", json!({}));
    assert_eq!(page["total"], 51);
    assert_eq!(page["tasks"].as_array().unwrap().len(), 50);
    let rest = agent.ok("list_tasks", json!({"offset":page["next_offset"]}));
    assert_eq!(rest["tasks"].as_array().unwrap().len(), 1);

    world.write("vault/Grande.md", &"ñandú ".repeat(80_000));
    let found = agent.ok("search_notes", json!({"query":"Grande"}));
    let note = found["results"][0]["id"].as_str().unwrap().to_string();
    let first = agent.ok("read_note", json!({"note":note}));
    let size = first["content"].as_str().unwrap().len();
    assert!(size <= 256 * 1024 && size > 200_000);
    let next = agent.ok(
        "read_note",
        json!({"note":note,"offset":first["next_offset"]}),
    );
    assert!(next["content"]
        .as_str()
        .unwrap()
        .starts_with(|c: char| c.is_alphabetic() || c == ' '));
}
