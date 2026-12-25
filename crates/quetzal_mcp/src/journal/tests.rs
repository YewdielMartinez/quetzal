//! The diary tools through the real protocol, on temporary folders and today's date.

use std::cell::Cell;
use std::fs;
use std::io::Cursor;
use std::path::PathBuf;
use std::rc::Rc;

use eco_journal::{local, Day};
use quetzal_vault::{Root, RootKind};
use serde_json::{json, Value};

use crate::session::{Config, Session};

struct World {
    _dir: tempfile::TempDir,
    root: PathBuf,
    agents_on: Rc<Cell<bool>>,
}

fn today() -> Day {
    local(&crate::clock::now()).unwrap().0
}

impl World {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let root = fs::canonicalize(dir.path()).unwrap();
        // `mklink` does not take the `\\?\` prefix.
        let root = PathBuf::from(root.to_string_lossy().trim_start_matches(r"\\?\"));
        for sub in ["demo/.git", "vault", "outside"] {
            fs::create_dir_all(root.join(sub)).unwrap();
        }
        Self {
            _dir: dir,
            root,
            agents_on: Rc::new(Cell::new(true)),
        }
    }

    fn agents_file(&self) -> PathBuf {
        let name = format!("{} (agentes).md", today().iso());
        self.root.join("vault/Diario/Agentes").join(name)
    }

    fn client_in(&self, cwd: &str) -> Client {
        let (root, agents_on) = (self.root.clone(), self.agents_on.clone());
        let load = move || {
            let vault = root.join("vault");
            let kind = RootKind::SelachiProject {
                name: "Demo".into(),
            };
            let roots = vec![
                Root::new(vault.clone(), RootKind::Vault),
                Root::new(root.join("demo/.selachi/notes"), kind),
            ];
            Ok(Config {
                vault,
                roots,
                journal_folder: "Diario".into(),
                daily_format: "YYYY-MM-DD".into(),
                journal_agents: agents_on.get(),
            })
        };
        let mut client = Client {
            session: Session::new(self.root.join(cwd), Box::new(load)),
        };
        client.send("initialize", json!({"clientInfo":{"name":"claude-code"}}));
        client
    }

    fn client(&self) -> Client {
        self.client_in("demo")
    }
}

struct Client {
    session: Session,
}

impl Client {
    /// One message in, one line out, through `protocol::serve`.
    fn send(&mut self, method: &str, params: Value) -> Value {
        let message = json!({"jsonrpc":"2.0","id":1,"method":method,"params":params});
        let mut input = Cursor::new(format!("{message}\n").into_bytes());
        let mut output = Vec::new();
        crate::protocol::serve(&mut self.session, &mut input, &mut output).unwrap();
        serde_json::from_slice(&output).unwrap()
    }

    fn call(&mut self, name: &str, arguments: Value) -> Result<Value, String> {
        let reply = self.send("tools/call", json!({"name":name,"arguments":arguments}));
        let text = reply["result"]["content"][0]["text"].as_str().unwrap();
        if reply["result"]["isError"] == true {
            Err(text.to_string())
        } else {
            Ok(serde_json::from_str(text).unwrap())
        }
    }

    fn ok(&mut self, name: &str, arguments: Value) -> Value {
        self.call(name, arguments).unwrap()
    }

    fn err(&mut self, name: &str, arguments: Value) -> String {
        self.call(name, arguments).unwrap_err()
    }

    fn task(&mut self, title: &str) -> String {
        let made = self.ok("create_tasks", json!({"tasks":[{"title":title}]}));
        made["tasks"][0]["id"].as_str().unwrap().to_string()
    }

    fn read_today(&mut self, extra: Value) -> Value {
        let mut args = json!({"from":today().iso(),"to":today().iso()});
        for (key, value) in extra.as_object().unwrap() {
            args[key] = value.clone();
        }
        self.ok("read_days", args)
    }
}

#[test]
fn logs_under_the_current_project_signed_and_linked() {
    let world = World::new();
    let mut agent = world.client();
    let id = agent.task("Flechas");
    let logged = agent.ok(
        "log_day",
        json!({"kind":"agregado","text":"Flechas que\nesquivan","task":id}),
    );
    assert_eq!(logged["project"], "Demo");
    assert_eq!(logged["day"], today().iso());
    let text = fs::read_to_string(world.agents_file()).unwrap();
    let name = logged["agent"].as_str().unwrap();
    assert!(name.starts_with("claude-"), "{name}");
    assert!(text.starts_with("## Demo\n\n- "), "{text}");
    let tail = format!(" · {name} · agregado · Flechas que esquivan · [[Flechas]]\n");
    assert!(text.ends_with(&tail), "{text}");

    agent.ok(
        "log_day",
        json!({"kind":"interno","text":"mío","project":"personal"}),
    );
    let text = fs::read_to_string(world.agents_file()).unwrap();
    assert!(text.contains("\n## personal\n"), "{text}");
}

#[test]
fn bad_calls_write_nothing() {
    let world = World::new();
    let mut agent = world.client();
    for (args, word) in [
        (json!({"kind":"arreglado","text":"x"}), "corregido"),
        (json!({"text":"x"}), "kind"),
        (json!({"kind":"agregado","text":"  "}), "text"),
        (json!({"kind":"agregado","text":"a".repeat(501)}), "500"),
        (
            json!({"kind":"agregado","text":"x","project":"nada"}),
            "Demo",
        ),
        (
            json!({"kind":"agregado","text":"x","project":"all"}),
            "Demo",
        ),
        (
            json!({"kind":"agregado","text":"x","task":"t-zzzzzz"}),
            "t-zzzzzz",
        ),
        (
            json!({"kind":"agregado","text":"x","day":"2020-01-01"}),
            "day",
        ),
    ] {
        let why = agent.err("log_day", args);
        assert!(why.contains(word), "{word}: {why}");
    }
    let mut outsider = world.client_in("outside");
    let why = outsider.err("log_day", json!({"kind":"agregado","text":"x"}));
    assert!(why.contains("project"), "{why}");

    // The switch is read on every call.
    world.agents_on.set(false);
    let why = agent.err("log_day", json!({"kind":"agregado","text":"x"}));
    assert!(why.contains("Ajustes"), "{why}");
    assert!(!world.root.join("vault/Diario").exists());
}

#[test]
fn reads_lines_and_finished_tasks_but_never_the_users_note() {
    let world = World::new();
    let mut agent = world.client();
    let note = world.root.join("vault/Diario");
    fs::create_dir_all(&note).unwrap();
    let mine = note.join(format!("{}.md", today().iso()));
    fs::write(mine, "## Demo\n- 10:00 · yo · agregado · secreto\n").unwrap();
    let id = agent.task("Calendario");
    agent.ok("claim_task", json!({"id":id}));
    agent.ok("finish_task", json!({"id":id,"summary":"listo"}));
    // In review: not finished yet.
    assert_eq!(agent.read_today(json!({}))["total"], 0);
    let board = "---\ntype: board\non-finish: done\n---\n";
    let tasks = world.root.join("demo/.selachi/notes/tareas");
    fs::write(tasks.join("tablero.md"), board).unwrap();
    let done = agent.task("Puntos");
    agent.ok("finish_task", json!({"id":done,"summary":"listo"}));
    agent.ok("log_day", json!({"kind":"cambiado","text":"uno"}));
    agent.ok(
        "log_day",
        json!({"kind":"quitado","text":"dos","project":"personal"}),
    );

    let read = agent.read_today(json!({}));
    assert_eq!(read["total"], 2, "{read}");
    assert!(!read.to_string().contains("secreto"));
    let entries = read["entries"].as_array().unwrap();
    let finished = entries.iter().find(|e| e["type"] == "finished").unwrap();
    assert_eq!(finished["title"], "Puntos");
    assert_eq!(finished["id"], done.as_str());
    let line = entries.iter().find(|e| e["type"] == "line").unwrap();
    assert_eq!(
        (&line["kind"], &line["text"]),
        (&json!("cambiado"), &json!("uno"))
    );
    assert_eq!(line["project"], "Demo");

    assert_eq!(agent.read_today(json!({"project":"all"}))["total"], 3);
    assert_eq!(agent.read_today(json!({"project":"personal"}))["total"], 1);
    let first = agent.read_today(json!({"project":"all","limit":2}));
    assert_eq!(first["next_offset"], 2);
    let rest = agent.read_today(json!({"project":"all","limit":2,"offset":2}));
    assert_eq!(rest["entries"].as_array().unwrap().len(), 1);
    assert_eq!(rest["next_offset"], Value::Null);
}

#[test]
fn the_range_is_limited() {
    let world = World::new();
    let mut agent = world.client();
    agent.ok("read_days", json!({"from":"2026-01-01","to":"2026-04-02"}));
    for (from, to, word) in [
        ("2026-01-01", "2026-04-03", "92"),
        ("2026-01-02", "2026-01-01", "from"),
        ("ayer", "2026-01-01", "AAAA-MM-DD"),
    ] {
        let why = agent.err("read_days", json!({"from":from,"to":to}));
        assert!(why.contains(word), "{why}");
    }
    let why = agent.err(
        "read_days",
        json!({"from":"2026-01-01","to":"2026-01-01","project":"nada"}),
    );
    assert!(why.contains("Demo"), "{why}");
}

#[cfg(windows)]
#[test]
fn junctions_are_not_followed() {
    for planted in ["vault/Diario", "vault/Diario/Agentes"] {
        let world = World::new();
        // `mklink` reads `/` as the start of an option.
        let link = planted
            .split('/')
            .fold(world.root.clone(), |p, part| p.join(part));
        fs::create_dir_all(link.parent().unwrap()).unwrap();
        let made = std::process::Command::new("cmd")
            .args(["/c", "mklink", "/J"])
            .arg(&link)
            .arg(world.root.join("outside"))
            .output()
            .unwrap();
        assert!(made.status.success(), "{made:?}");
        let mut agent = world.client();
        agent.err("log_day", json!({"kind":"agregado","text":"x"}));
        let day = today().iso();
        agent.err("read_days", json!({"from":day,"to":day}));
        assert_eq!(fs::read_dir(world.root.join("outside")).unwrap().count(), 0);
    }
}
