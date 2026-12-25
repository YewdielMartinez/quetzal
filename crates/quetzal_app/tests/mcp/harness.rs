//! A throwaway world (project, vault, Selachi list) and a client that speaks to `quetzal --mcp`.
//! Every path the server can read or write is inside a temporary folder.

use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

use serde_json::{json, Value};
use tempfile::TempDir;

pub struct World {
    _dir: TempDir,
    pub project: PathBuf,
    pub vault: PathBuf,
}

impl World {
    pub fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let root = fs::canonicalize(dir.path()).unwrap();
        // Without the `\\?\` prefix, which `mklink` and Selachi do not use.
        let root = PathBuf::from(root.to_string_lossy().trim_start_matches(r"\\?\"));
        let project = root.join("demo");
        let vault = root.join("vault");
        for sub in ["demo/.git", "vault", "data", "selachi", "appdata"] {
            fs::create_dir_all(root.join(sub)).unwrap();
        }
        let db = rusqlite::Connection::open(root.join("selachi/state.db")).unwrap();
        db.execute_batch(
            "CREATE TABLE projects (name TEXT, path TEXT, pinned INTEGER, last_opened INTEGER)",
        )
        .unwrap();
        db.execute(
            "INSERT INTO projects VALUES ('Demo', ?1, 0, 1)",
            [project.to_string_lossy()],
        )
        .unwrap();
        Self {
            _dir: dir,
            project,
            vault,
        }
    }

    pub fn root(&self) -> &Path {
        self.project.parent().unwrap()
    }

    pub fn tasks_dir(&self) -> PathBuf {
        self.project.join(".selachi/notes/tareas")
    }

    pub fn write(&self, path: impl AsRef<Path>, text: &str) -> PathBuf {
        let path = self.root().join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, text).unwrap();
        path
    }

    /// A server started in `cwd`, already initialized as `client`.
    pub fn client_in(&self, cwd: &Path, client: &str) -> Client {
        let mut client_ = self.raw_client(cwd, &[]);
        client_.initialize(client);
        client_
    }

    pub fn client(&self) -> Client {
        self.client_in(&self.project, "claude-code")
    }

    pub fn raw_client(&self, cwd: &Path, env: &[(&str, &str)]) -> Client {
        let root = self.root();
        let mut command = Command::new(env!("CARGO_BIN_EXE_quetzal"));
        command
            .arg("--mcp")
            .arg("--data-dir")
            .arg(root.join("data"))
            .arg("--vault")
            .arg(&self.vault)
            .env("SELACHI_DATA_DIR", root.join("selachi"))
            .env("APPDATA", root.join("appdata"))
            .env_remove("QUETZAL_SESSION_ID")
            .envs(env.iter().copied())
            .current_dir(cwd)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped());
        let mut child = command.spawn().unwrap();
        let stdin = child.stdin.take();
        let stdout = BufReader::new(child.stdout.take().unwrap());
        Client {
            child,
            stdin,
            stdout,
            id: 0,
        }
    }
}

pub struct Client {
    child: Child,
    stdin: Option<ChildStdin>,
    stdout: BufReader<ChildStdout>,
    id: u64,
}

impl Client {
    pub fn send_raw(&mut self, bytes: &[u8]) {
        let stdin = self.stdin.as_mut().unwrap();
        stdin.write_all(bytes).unwrap();
        stdin.write_all(b"\n").unwrap();
        stdin.flush().unwrap();
    }

    /// The next line of stdout, which must be protocol.
    pub fn read(&mut self) -> Value {
        let mut line = String::new();
        assert!(self.stdout.read_line(&mut line).unwrap() > 0, "server gone");
        serde_json::from_str(&line).unwrap_or_else(|_| panic!("not protocol: {line}"))
    }

    pub fn request(&mut self, method: &str, params: Value) -> Value {
        self.id += 1;
        let message = json!({"jsonrpc":"2.0","id":self.id,"method":method,"params":params});
        self.send_raw(message.to_string().as_bytes());
        let reply = self.read();
        assert_eq!(reply["id"], self.id, "{reply}");
        reply
    }

    pub fn initialize(&mut self, client: &str) -> Value {
        self.request(
            "initialize",
            json!({"protocolVersion":"2025-06-18","clientInfo":{"name":client,"version":"1"}}),
        )
    }

    fn call(&mut self, name: &str, arguments: Value) -> (bool, String) {
        let reply = self.request("tools/call", json!({"name":name,"arguments":arguments}));
        let result = &reply["result"];
        let text = result["content"][0]["text"]
            .as_str()
            .unwrap_or_else(|| panic!("{reply}"));
        (result["isError"] == true, text.to_string())
    }

    pub fn ok(&mut self, name: &str, arguments: Value) -> Value {
        let (failed, text) = self.call(name, arguments);
        assert!(!failed, "{name}: {text}");
        serde_json::from_str(&text).unwrap()
    }

    pub fn err(&mut self, name: &str, arguments: Value) -> String {
        let (failed, text) = self.call(name, arguments);
        assert!(failed, "{name} should fail: {text}");
        text
    }

    /// Creates one task and returns its id.
    pub fn task(&mut self, title: &str) -> String {
        let made = self.ok("create_tasks", json!({"tasks":[{"title":title}]}));
        made["tasks"][0]["id"].as_str().unwrap().to_string()
    }

    /// Closes stdin and waits: the server must leave on its own.
    pub fn close(mut self) -> bool {
        self.stdin = None;
        self.child.wait().unwrap().success()
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        self.stdin = None;
        // Already gone after `close`.
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
