//! `quetzal_mcp`: the MCP server behind `quetzal --mcp`. It works on the files, so the app may be
//! closed. No window, no watcher, no timers: it blocks on stdin and ends at EOF.
//!
//! * Task rules (review, blockers, ownership, cycles) are those of `eco_tasks`; the agent's name is
//!   set here and never taken from a tool argument.
//! * Only the vault and the mounted folders are read or written. stdout carries only protocol.

#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used))]

mod args;
mod attach;
mod boards;
mod canvases;
mod clock;
mod identity;
mod journal;
mod links;
mod notes;
mod paths;
mod plans;
mod protocol;
mod session;
mod tasks;
mod tools;

use std::io;
use std::path::PathBuf;

pub use attach::copy_into as attach_copy;
pub use clock::now;
pub use paths::plain_dir;
pub use session::{ensure_project_id, Config};

/// Serves MCP on stdin/stdout until EOF. `load` is called on every tool call, so folders mounted
/// meanwhile count. `cwd` says which project the agent works in.
pub fn run_stdio(
    cwd: PathBuf,
    load: impl FnMut() -> Result<Config, String> + 'static,
) -> io::Result<()> {
    let mut session = session::Session::new(cwd, Box::new(load));
    protocol::serve(
        &mut session,
        &mut io::stdin().lock(),
        &mut io::stdout().lock(),
    )
}
