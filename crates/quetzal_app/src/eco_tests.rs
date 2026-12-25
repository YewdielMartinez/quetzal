use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use eco_link::Reply;

use super::*;

fn unique_pipe(tag: &str) -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    format!(
        r"\\.\pipe\quetzal-test-{tag}-{}-{nanos}",
        std::process::id()
    )
}

struct Fixture {
    dir: tempfile::TempDir,
    vault: Vault,
}

impl Fixture {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let project = dir.path().join("mi-app").join(".selachi").join("notes");
        let roots = vec![
            Root::new(dir.path().join("vault"), RootKind::Vault),
            Root::new(
                &project,
                RootKind::SelachiProject {
                    name: "Mi App".into(),
                },
            ),
        ];
        fs::create_dir_all(dir.path().join("vault")).unwrap();
        let vault = Vault::open(roots).unwrap();
        Self { dir, vault }
    }

    fn write(&mut self, rel: &str, text: &str) -> PathBuf {
        let path = self.dir.path().join(rel);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, text).unwrap();
        self.vault.resync();
        path
    }

    fn rel(&self, id: &NoteId) -> (usize, String) {
        let note = self.vault.get(id).unwrap();
        (note.root, note.rel_path.clone())
    }
}

fn draft(project: Option<&str>, title: &str, front: &[(&str, &str)]) -> Draft {
    Draft {
        task: None,
        project: project.map(Into::into),
        title: title.into(),
        body: "cuerpo\n".into(),
        front_matter: front
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect(),
    }
}

#[test]
fn a_note_goes_to_its_project_or_to_the_sender_folder() {
    let fixture = Fixture::new();
    let roots = fixture.vault.roots();
    let full = fixture
        .dir
        .path()
        .join("mi-app")
        .to_string_lossy()
        .into_owned();
    let at =
        |project, front: &[(&str, &str)]| target_of(roots, &draft(project, "t", front), "Entrada");
    // By Selachi's name, by folder name and by path.
    assert_eq!(at(Some("mi app"), &[]), (1, String::new()));
    assert_eq!(at(Some("MI-APP"), &[]), (1, String::new()));
    assert_eq!(at(Some(&full), &[]), (1, String::new()));
    let chat = [("source", "selachi://chat/1")];
    let table = [("type", "table")];
    assert_eq!(at(Some("otro"), &chat), (0, "Selachi".into()));
    assert_eq!(at(None, &table), (0, "Dronte".into()));
    assert_eq!(at(None, &[]), (0, "Entrada".into()));
}

#[test]
fn titles_become_safe_file_names() {
    assert_eq!(file_stem("a: b/c? [x] #1 |"), "a bc x 1");
    assert_eq!(file_stem("..oculto.md"), "oculto");
    assert_eq!(file_stem("../../fuera"), "fuera");
    for reserved in ["CON", "con.txt", "  ", "///"] {
        assert_eq!(file_stem(reserved), "Nota", "{reserved}");
    }
    assert_eq!(file_stem(&"x".repeat(500)).len(), MAX_STEM_CHARS);
}

#[test]
fn saving_keeps_the_front_matter_and_never_overwrites() {
    let mut fixture = Fixture::new();
    let front = [
        ("tags", "[a, b]"),
        ("source", "selachi://chat/7"),
        ("type", "chat"),
        ("bad key", "x"),
        ("extra", "a\nb: c"),
    ];
    let note = draft(Some("nadie"), "Plan", &front);
    let first = save_note(&mut fixture.vault, &note, "").unwrap();
    let second = save_note(&mut fixture.vault, &note, "").unwrap();
    assert_eq!(fixture.rel(&first), (0, "Selachi/Plan.md".into()));
    assert_eq!(fixture.rel(&second), (0, "Selachi/Plan-2.md".into()));
    let text = fs::read_to_string(fixture.vault.get(&first).unwrap().path()).unwrap();
    assert_eq!(
        text,
        "---\ntype: chat\nsource: selachi://chat/7\nproject: nadie\ntags: [a, b]\n\
         extra: \"a b: c\"\n---\ncuerpo\n"
    );
    let record = fixture.vault.get(&first).unwrap();
    assert_eq!(record.tags, ["a", "b"]);
    assert_eq!(note_uri(record), "quetzal://note/Selachi/Plan.md");

    let odd = draft(Some("mi app"), "a: b", &[]);
    let id = save_note(&mut fixture.vault, &odd, "").unwrap();
    assert_eq!(fixture.rel(&id), (1, "a b.md".into()));
    assert_eq!(fixture.vault.get(&id).unwrap().title(), "a: b");
}

#[test]
fn a_bad_new_note_folder_falls_back_to_the_vault_top() {
    let mut fixture = Fixture::new();
    let id = save_note(&mut fixture.vault, &draft(None, "t", &[]), "a/../..").unwrap();
    assert_eq!(fixture.rel(&id), (0, "t.md".into()));
}

#[test]
fn links_resolve_by_path_or_bare_name() {
    let mut fixture = Fixture::new();
    fixture.write("vault/Nota.md", "bóveda");
    fixture.write("vault/dir/Otra.md", "otra");
    fixture.write("mi-app/.selachi/notes/Nota.md", "proyecto");
    let body = |path: &str| {
        find_note(&fixture.vault, path, None)
            .map(|id| fixture.vault.get(&id).unwrap().body().to_string())
    };
    assert_eq!(body("Nota.md").as_deref(), Some("proyecto"));
    assert_eq!(body("nota").as_deref(), Some("proyecto"));
    assert_eq!(body("dir/Otra.md").as_deref(), Some("otra"));
    assert_eq!(body("Otra.md").as_deref(), Some("otra"));
    assert_eq!(body("no-existe.md"), None);
}

#[test]
fn a_project_in_the_link_picks_among_notes_of_one_name() {
    let dir = tempfile::tempdir().unwrap();
    let roots: Vec<Root> = ["uno", "dos"]
        .map(|name| {
            let notes = dir.path().join(name).join(".selachi").join("notes");
            fs::create_dir_all(&notes).unwrap();
            fs::write(notes.join("Nota.md"), name).unwrap();
            Root::new(notes, RootKind::SelachiProject { name: name.into() })
        })
        .into();
    let vault = Vault::open(roots).unwrap();
    for name in ["uno", "DOS"] {
        let id = find_note(&vault, "Nota.md", Some(name)).unwrap();
        assert_eq!(vault.get(&id).unwrap().body(), name.to_lowercase());
    }
    assert!(find_note(&vault, "Nota.md", Some("otro")).is_some());

    let open = |uri: &str| action_of_uri(uri);
    let with = |project: Option<&str>| {
        Ok(Action::OpenNote {
            path: "Nota.md".into(),
            project: project.map(Into::into),
        })
    };
    assert_eq!(
        open("quetzal://note/Nota.md?project=Mi%20App"),
        with(Some("Mi App"))
    );
    assert_eq!(
        open("quetzal://note/Nota.md?x=1&project=dos/"),
        with(Some("dos"))
    );
    assert_eq!(open("quetzal://note/Nota.md?project="), with(None));
    assert_eq!(open("quetzal://note/Nota.md"), with(None));
}

#[test]
fn only_an_unmounted_project_asks_for_the_list_again() {
    let fixture = Fixture::new();
    let roots = fixture.vault.roots();
    let lacks = |project| lacks_project(roots, &draft(project, "t", &[]));
    assert!(lacks(Some("nuevo")));
    assert!(!lacks(Some("mi app")));
    assert!(!lacks(Some("  ")));
    assert!(!lacks(None));
}

#[test]
fn requests_and_links_map_to_actions() {
    let open = |uri: &str| action_of(Request::Open { target: uri.into() });
    assert_eq!(
        open("quetzal://note/a%20b.md"),
        Ok(Action::OpenNote {
            path: "a b.md".into(),
            project: None
        })
    );
    assert_eq!(
        open("quetzal://search?q=hola"),
        Ok(Action::Search("hola".into()))
    );
    assert_eq!(open(FOCUS_TARGET), Ok(Action::Focus));
    for bad in [
        "quetzal://note/..%2Fx",
        "quetzal://note/C:/x",
        "selachi://chat/1",
        "nada",
    ] {
        assert!(open(bad).is_err(), "{bad}");
    }
    assert!(action_of(Request::SendToComposer {
        text: "x".into(),
        attachments: Vec::new()
    })
    .is_err());
}

#[test]
fn an_isolated_data_dir_has_its_own_pipes() {
    let real = pipe_name(App::Quetzal, None);
    let a = pipe_name(App::Quetzal, Some(Path::new("C:/tmp/a")));
    assert_eq!(a, pipe_name(App::Quetzal, Some(Path::new("c:/TMP/a"))));
    assert_ne!(a, pipe_name(App::Quetzal, Some(Path::new("C:/tmp/b"))));
    assert!(a.starts_with(&real) && a != real);
    assert_ne!(pipe_name(App::Selachi, Some(Path::new("C:/tmp/a"))), a);
}

#[test]
fn a_note_travels_over_the_pipe_and_a_second_instance_hands_over() {
    let pipe = unique_pipe("e2e");
    let Startup::Continue(Some(listening)) = start(&pipe, None) else {
        panic!("expected to listen");
    };
    let app = std::thread::spawn(move || {
        let mut fixture = Fixture::new();
        let mut seen = Vec::new();
        for _ in 0..3 {
            let incoming = listening.requests.recv_blocking().unwrap();
            let action = action_of(incoming.request).unwrap();
            let reply = match &action {
                Action::Save(draft) => {
                    let id = save_note(&mut fixture.vault, draft, "").unwrap();
                    Reply::ok(note_uri(fixture.vault.get(&id).unwrap()))
                }
                _ => Reply::ok("ok"),
            };
            seen.push(action);
            incoming.responder.reply(reply);
        }
        (seen, listening.server)
    });
    let request = Request::SaveNote {
        project: None,
        title: "Tabla clientes".into(),
        body: "x".into(),
        front_matter: [("type".to_string(), "table".to_string())].into(),
    };
    assert_eq!(
        LinkClient::send_to(&pipe, &request, DEFAULT_TIMEOUT).unwrap(),
        Reply::ok("quetzal://note/Dronte/Tabla%20clientes.md")
    );
    assert!(matches!(start(&pipe, None), Startup::HandedOver));
    assert!(matches!(
        start(&pipe, Some("quetzal://search?q=a")),
        Startup::HandedOver
    ));
    let (seen, _server) = app.join().unwrap();
    assert_eq!(seen[1], Action::Focus);
    assert_eq!(seen[2], Action::Search("a".into()));
}

#[test]
fn a_whiteboard_link_opens_it_with_its_project() {
    let open = |uri: &str| action_of_uri(uri).unwrap();
    assert_eq!(
        open("quetzal://canvas/Pizarras/Mapa.excalidraw"),
        Action::OpenCanvas {
            path: "Pizarras/Mapa.excalidraw".into(),
            project: None
        }
    );
    assert_eq!(
        open("quetzal://canvas/pizarras/Mapa.excalidraw?project=Mi%20demo"),
        Action::OpenCanvas {
            path: "pizarras/Mapa.excalidraw".into(),
            project: Some("Mi demo".into())
        }
    );
    assert!(action_of_uri("quetzal://canvas/../fuera").is_err());
}
