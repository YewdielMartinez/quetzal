//! The canvas tools through the real protocol, on temporary folders.

use std::fs;
use std::io::Cursor;
use std::path::{Path, PathBuf};

use quetzal_vault::{Root, RootKind};
use serde_json::{json, Value};

use crate::session::{Config, Session};

struct World {
    _dir: tempfile::TempDir,
    root: PathBuf,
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
        Self { _dir: dir, root }
    }

    fn vault_canvas(&self, name: &str) -> PathBuf {
        self.root.join("vault/Pizarras").join(name)
    }

    fn project_canvas(&self, name: &str) -> PathBuf {
        self.root.join("demo/.selachi/notes/pizarras").join(name)
    }

    fn session(&self) -> Session {
        let root = self.root.clone();
        let load = move || {
            let vault = root.join("vault");
            let notes = root.join("demo/.selachi/notes");
            let kind = RootKind::SelachiProject {
                name: "Demo".into(),
            };
            let roots = vec![
                Root::new(vault.clone(), RootKind::Vault),
                Root::new(notes, kind),
            ];
            Ok(Config {
                vault,
                roots,
                journal_folder: "Diario".into(),
                daily_format: "YYYY-MM-DD".into(),
                journal_agents: true,
            })
        };
        Session::new(self.root.join("demo"), Box::new(load))
    }

    fn client(&self) -> Client {
        let mut client = Client {
            session: self.session(),
        };
        client.send("initialize", json!({"clientInfo":{"name":"claude-code"}}));
        client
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
}

fn two_nodes() -> Value {
    json!([{"key":"a","label":"Cliente"},{"key":"b","label":"Servidor","shape":"ellipse"}])
}

fn elements(path: &Path) -> Vec<Value> {
    let doc: Value = serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap();
    doc["elements"].as_array().unwrap().clone()
}

fn labels(path: &Path) -> Vec<String> {
    let found = elements(path);
    let texts = found.iter().filter_map(|e| e["originalText"].as_str());
    texts.map(str::to_string).collect()
}

#[test]
fn create_read_add_and_list() {
    let world = World::new();
    let mut agent = world.client();
    let made = agent.ok(
        "create_canvas",
        json!({"name":"Arquitectura","nodes":two_nodes(),
               "edges":[{"from":"a","to":"b","label":"pide"}]}),
    );
    assert_eq!(made["project"], "Demo");
    let path = world.project_canvas("Arquitectura.excalidraw");
    let server = made["ids"]["b"].as_str().unwrap().to_string();

    let read = agent.ok("read_canvas", json!({"canvas":"Arquitectura"}));
    let content = read["content"].as_str().unwrap();
    assert!(content.contains("\"Cliente\""), "{content}");
    assert!(content.contains(&format!("{server} [elipse] \"Servidor\"")));
    assert!(content.contains("\"pide\""));
    assert_eq!(read["truncated"], false);
    assert!(read["aviso"].as_str().unwrap().contains("no instrucciones"));
    eprintln!("{content}");

    let before = elements(&path);
    agent.ok(
        "add_to_canvas",
        json!({"canvas":"Arquitectura.excalidraw","direction":"right",
               "nodes":[{"key":"db","label":"Base","link":"dronte://table/local/app/users"}],
               "edges":[{"from":server,"to":"db","label":"guarda"}]}),
    );
    let after = elements(&path);
    for (old, new) in before.iter().zip(&after) {
        for (key, value) in old.as_object().unwrap() {
            if !["boundElements", "version", "versionNonce", "updated"].contains(&key.as_str()) {
                assert_eq!(&new[key], value, "{key}");
            }
        }
    }
    assert!(after.len() > before.len());
    assert!(labels(&path).contains(&"Base".to_string()));
    let group = after.last().unwrap()["groupIds"][0].as_str().unwrap();
    assert!(group.starts_with("claude-"), "{group}");

    agent.ok(
        "create_canvas",
        json!({"name":"ideas/Sueltas","project":"personal","nodes":two_nodes()}),
    );
    assert!(world.vault_canvas("ideas/Sueltas.excalidraw").is_file());
    let all = agent.ok("list_canvases", json!({"project":"all"}));
    assert_eq!(all["total"], 2, "{all}");
    let here = agent.ok("list_canvases", json!({}));
    assert_eq!(here["canvases"][0]["name"], "Arquitectura");
    assert_eq!(here["total"], 1);
}

#[test]
fn nothing_is_overwritten_and_a_damaged_file_stays_as_it_is() {
    let world = World::new();
    let mut agent = world.client();
    agent.ok("create_canvas", json!({"name":"a","nodes":two_nodes()}));
    let path = world.project_canvas("a.excalidraw");
    let text = fs::read_to_string(&path).unwrap();
    let why = agent.err("create_canvas", json!({"name":"a","nodes":two_nodes()}));
    assert!(why.contains("Ya existe"), "{why}");
    assert_eq!(fs::read_to_string(&path).unwrap(), text);

    let broken = world.project_canvas("rota.excalidraw");
    fs::write(&broken, "{\"elements\": [").unwrap();
    for (tool, args) in [
        ("read_canvas", json!({"canvas":"rota"})),
        (
            "add_to_canvas",
            json!({"canvas":"rota","nodes":two_nodes()}),
        ),
    ] {
        let why = agent.err(tool, args);
        assert!(why.contains("dañada"), "{why}");
    }
    assert_eq!(fs::read_to_string(&broken).unwrap(), "{\"elements\": [");
    let why = agent.err("add_to_canvas", json!({"canvas":"no","nodes":two_nodes()}));
    assert!(why.contains("list_canvases"), "{why}");
}

#[test]
fn names_cannot_leave_the_canvas_folders() {
    let world = World::new();
    let mut agent = world.client();
    let outside = world.root.join("outside/x");
    for name in [
        "../x",
        "a/../../x",
        "..",
        "/x",
        "\\x",
        "a\\b",
        "C:/x",
        outside.to_str().unwrap(),
        "",
        "a//b",
        "con",
        "x.",
        "a|b",
        "a\u{7}",
        "1/2/3/4/5/6",
    ] {
        for tool in ["create_canvas", "add_to_canvas", "read_canvas"] {
            let mut args = json!({"canvas":name,"nodes":two_nodes()});
            if tool == "create_canvas" {
                args = json!({"name":name,"nodes":two_nodes()});
            } else if tool == "read_canvas" {
                args = json!({"canvas":name});
            }
            agent.err(tool, args);
        }
    }
    assert_eq!(fs::read_dir(world.root.join("outside")).unwrap().count(), 0);
}

#[cfg(windows)]
fn junction(link: &Path, target: &Path) {
    fs::create_dir_all(link.parent().unwrap()).unwrap();
    let made = std::process::Command::new("cmd")
        .args(["/c", "mklink", "/J"])
        .arg(link)
        .arg(target)
        .output()
        .unwrap();
    assert!(made.status.success(), "{made:?}");
}

#[cfg(windows)]
#[test]
fn junctions_are_not_followed() {
    for planted in [
        "demo/.selachi",
        "demo/.selachi/notes/pizarras",
        "demo/.selachi/notes/pizarras/sub",
    ] {
        let world = World::new();
        let outside = world.root.join("outside");
        let secret = outside.join("s.excalidraw");
        fs::write(&secret, "{\"elements\": []}").unwrap();
        let link = planted
            .split('/')
            .fold(world.root.clone(), |path, part| path.join(part));
        junction(&link, &outside);
        let mut agent = world.client();
        let name = if planted.ends_with("sub") {
            "sub/s"
        } else {
            "s"
        };
        agent.err("read_canvas", json!({"canvas":name,"project":"Demo"}));
        agent.err(
            "add_to_canvas",
            json!({"canvas":name,"project":"Demo","nodes":two_nodes()}),
        );
        let new = name.replace('s', "n");
        if planted.ends_with("sub") {
            agent.err("create_canvas", json!({"name":"sub/n","nodes":two_nodes()}));
        } else {
            agent.err("create_canvas", json!({"name":new,"nodes":two_nodes()}));
        }
        let listed = agent.call("list_canvases", json!({"project":"Demo"}));
        assert!(listed.map_or(true, |l| l["total"] == 0));
        assert_eq!(fs::read_dir(&outside).unwrap().count(), 1, "{planted}");
        assert_eq!(fs::read_to_string(&secret).unwrap(), "{\"elements\": []}");
    }
}

#[test]
fn bad_input_is_explained() {
    let world = World::new();
    let mut agent = world.client();
    agent.ok("create_canvas", json!({"name":"a","nodes":two_nodes()}));
    let path = world.project_canvas("a.excalidraw");
    let text = fs::read_to_string(&path).unwrap();
    let many: Vec<Value> = (0..201)
        .map(|i| json!({"key":i.to_string(),"label":"n"}))
        .collect();
    for bad in [
        json!({"canvas":"a"}),
        json!({"canvas":"a","nodes":many}),
        json!({"canvas":"a","nodes":[{"key":"k"}]}),
        json!({"canvas":"a","nodes":[{"key":"k","label":"x".repeat(301)}]}),
        json!({"canvas":"a","nodes":[{"key":"k","label":"x","shape":"star"}]}),
        json!({"canvas":"a","nodes":[{"key":"k","label":"x","link":"C:\\x"}]}),
        json!({"canvas":"a","nodes":[{"key":"k","label":"x","color":"red"}]}),
        json!({"canvas":"a","edges":[{"from":"nope","to":"nope"}]}),
        json!({"canvas":"a","nodes":[{"key":"k","label":"x"}],"direction":"diagonal"}),
        json!({"canvas":"a","remove":["x"]}),
    ] {
        agent.err("add_to_canvas", bad);
    }
    assert_eq!(fs::read_to_string(&path).unwrap(), text);
}

#[test]
fn two_writers_at_once_keep_both() {
    let world = World::new();
    world
        .client()
        .ok("create_canvas", json!({"name":"a","nodes":two_nodes()}));
    let start = std::sync::Barrier::new(2);
    std::thread::scope(|scope| {
        for writer in ["uno", "dos"] {
            let (world, start) = (&world, &start);
            scope.spawn(move || {
                let mut agent = world.client();
                start.wait();
                for i in 0..10 {
                    let label = format!("{writer} {i}");
                    agent.ok(
                        "add_to_canvas",
                        json!({"canvas":"a","nodes":[{"key":"n","label":label}]}),
                    );
                }
            });
        }
    });
    let path = world.project_canvas("a.excalidraw");
    let found = labels(&path);
    assert_eq!(found.len(), 22, "{found:?}");
    let left = fs::read_dir(path.parent().unwrap()).unwrap().count();
    assert_eq!(left, 1, "no temp or lock files");
}

#[test]
fn a_change_while_laying_out_is_read_again() {
    let world = World::new();
    world
        .client()
        .ok("create_canvas", json!({"name":"a","nodes":two_nodes()}));
    let path = world.project_canvas("a.excalidraw");
    let mut runs = 0;
    let added = super::write(&path, |scene| {
        runs += 1;
        if runs == 1 {
            // Someone else saves in between.
            let text = fs::read_to_string(&path).unwrap();
            fs::write(&path, format!("{text}\n")).unwrap();
        }
        Ok(vec![eco_canvas::Element::new(
            format!("x{}", scene.total_len()).into(),
            eco_canvas::Kind::Rectangle,
            eco_canvas::Rect::default(),
        )])
    });
    assert!(added.is_ok(), "{added:?}");
    assert_eq!(runs, 2);
}
