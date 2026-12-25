//! The commits of one local day, read with `git log` and nothing else. Git runs in the user's
//! projects: read only, no locks, no prompts, no window, never through a shell, and it is
//! killed (with what it started) when it takes too long.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use eco_journal::{Day, Span};

pub const TIMEOUT: Duration = Duration::from_secs(5);
/// Most commits of one repository and day.
pub const MAX_COMMITS: usize = 50;
const MAX_SUBJECT: usize = 200;
const MAX_OUTPUT: u64 = 1 << 20;

type Output = (bool, Vec<u8>, Vec<u8>);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Commit {
    /// Local `HH:MM`.
    pub time: String,
    pub subject: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GitError {
    /// `git` could not be started.
    Missing,
    Failed,
    TooSlow,
}

/// The working tree that holds `folder`, and the folder of the repository it belongs to (the
/// same for every worktree of it). `None` outside a repository. Reads the disk.
pub fn repository(folder: &Path) -> Option<(PathBuf, PathBuf)> {
    let tree = folder.ancestors().find(|d| d.join(".git").exists())?;
    Some((tree.to_path_buf(), eco_tasks::main_project_root(tree)))
}

/// Commits of `day` (by local commit time) on the checked out branch, newest first.
pub fn log(folder: &Path, day: Day) -> Result<Vec<Commit>, GitError> {
    log_range(folder, day, day, MAX_COMMITS)
}

/// The same from `from` to `to`, both included: one process, at most `max` commits.
pub fn log_range(folder: &Path, from: Day, to: Day, max: usize) -> Result<Vec<Commit>, GitError> {
    log_with("git", folder, from, to, max)
}

fn log_with(
    program: &str,
    folder: &Path,
    from: Day,
    to: Day,
    max: usize,
) -> Result<Vec<Commit>, GitError> {
    let span = Span::over(from, to);
    let mut command = Command::new(program);
    command
        .current_dir(folder)
        // Nothing a repository configures gets to run.
        .args(["--no-pager", "-c", "core.fsmonitor=false"])
        .args(["-c", "log.showSignature=false", "log", "--no-color"])
        .arg(format!("--max-count={max}"))
        // Both in UTC, as the task logs write instants; git's `--until` includes its minute.
        .arg(format!("--since={} +0000", span.start))
        .arg(format!("--until={} +0000", span.end))
        .args([
            "--date=format-local:%Y-%m-%d %H:%M",
            "--pretty=format:%cd%x09%s",
        ])
        .env("TZ", "UTC")
        .env("LC_ALL", "C")
        .env("GIT_OPTIONAL_LOCKS", "0")
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_NO_LAZY_FETCH", "1")
        // Inherited, these would point git at another repository.
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_COMMON_DIR");
    let (ok, out, err) = run_bounded(command, TIMEOUT)?;
    if !ok {
        // A repository without commits yet.
        let empty = String::from_utf8_lossy(&err).contains("does not have any commits");
        return if empty {
            Ok(Vec::new())
        } else {
            Err(GitError::Failed)
        };
    }
    Ok(String::from_utf8_lossy(&out)
        .lines()
        .filter_map(|line| {
            let (stamp, subject) = line.split_once('\t')?;
            if !span.has_stamp(stamp) {
                return None;
            }
            Some(Commit {
                time: eco_journal::local(stamp)?.1,
                subject: subject.chars().take(MAX_SUBJECT).collect(),
            })
        })
        .collect())
}

/// Ends a process with everything it started: `git.exe` on the path is often a launcher.
#[cfg(windows)]
struct Job(*mut std::ffi::c_void);

#[cfg(windows)]
mod job {
    use std::ffi::c_void;
    use std::os::windows::io::AsRawHandle as _;
    use std::process::Child;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn CreateJobObjectW(attributes: *const c_void, name: *const u16) -> *mut c_void;
        fn AssignProcessToJobObject(job: *mut c_void, process: *mut c_void) -> i32;
        fn TerminateJobObject(job: *mut c_void, code: u32) -> i32;
        fn CloseHandle(handle: *mut c_void) -> i32;
    }

    impl super::Job {
        pub fn holding(child: &Child) -> Self {
            // SAFETY: an unnamed job with default security; a null result is only passed back
            // to calls that reject it.
            let job = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
            // SAFETY: both handles are open; the child's lives as long as `child`.
            unsafe { AssignProcessToJobObject(job, child.as_raw_handle()) };
            Self(job)
        }

        pub fn kill(&self) {
            // SAFETY: the handle is this struct's own.
            unsafe { TerminateJobObject(self.0, 1) };
        }
    }

    impl Drop for super::Job {
        fn drop(&mut self) {
            // SAFETY: closed once; the processes of the job go on.
            unsafe { CloseHandle(self.0) };
        }
    }
}

#[cfg(not(windows))]
struct Job;

#[cfg(not(windows))]
impl Job {
    fn holding(_: &std::process::Child) -> Self {
        Self
    }

    fn kill(&self) {}
}

fn drain(from: Option<impl Read + Send + 'static>) -> mpsc::Receiver<Vec<u8>> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let mut bytes = Vec::new();
        if let Some(from) = from {
            // What was read before an error still counts.
            let _ = from.take(MAX_OUTPUT).read_to_end(&mut bytes);
        }
        let _ = tx.send(bytes);
    });
    rx
}

/// Runs `command` for at most `limit` and returns `(succeeded, stdout, stderr)`. Blocks.
fn run_bounded(mut command: Command, limit: Duration) -> Result<Output, GitError> {
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        // CREATE_NO_WINDOW
        command.creation_flags(0x0800_0000);
    }
    let mut child = command.spawn().map_err(|_| GitError::Missing)?;
    let job = Job::holding(&child);
    let (out, err) = (drain(child.stdout.take()), drain(child.stderr.take()));
    let deadline = Instant::now() + limit;
    let wait = |from: mpsc::Receiver<Vec<u8>>| {
        from.recv_timeout(deadline.saturating_duration_since(Instant::now()))
    };
    let (Ok(out), Ok(err)) = (wait(out), wait(err)) else {
        job.kill();
        // Fails only when it has already ended.
        let _ = child.kill();
        let _ = child.wait();
        return Err(GitError::TooSlow);
    };
    // Both pipes are closed, so it is ending.
    let status = child.wait().map_err(|_| GitError::Failed)?;
    Ok((status.success(), out, err))
}

#[cfg(test)]
pub(crate) mod tests {
    use std::time::UNIX_EPOCH;

    use super::*;

    pub(crate) fn git(dir: &Path, args: &[&str], at: Option<u64>) {
        let mut command = Command::new("git");
        command
            .current_dir(dir)
            .args(["-c", "user.name=t", "-c", "user.email=t@example.com"])
            .args([
                "-c",
                "commit.gpgsign=false",
                "-c",
                "core.hooksPath=no-hooks",
            ])
            .args(args);
        if let Some(secs) = at {
            let stamp = format!("@{secs} +0000");
            command
                .env("GIT_AUTHOR_DATE", &stamp)
                .env("GIT_COMMITTER_DATE", &stamp);
        }
        let out = command.output().expect("git is needed by this test");
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
    }

    /// A commit made at `secs` since the Unix epoch.
    pub(crate) fn commit(dir: &Path, subject: &str, secs: u64) {
        git(
            dir,
            &["commit", "--allow-empty", "-q", "-m", subject],
            Some(secs),
        );
    }

    pub(crate) fn midnight(day: Day) -> u64 {
        let since = Span::over(day, day).since;
        since.duration_since(UNIX_EPOCH).unwrap().as_secs()
    }

    #[test]
    fn a_commit_belongs_to_its_local_day() {
        let dir = tempfile::tempdir().unwrap();
        git(dir.path(), &["init", "-q"], None);
        let day = Day::new(2026, 3, 10).unwrap();
        let (start, end) = (midnight(day), midnight(day.next()));
        commit(dir.path(), "la víspera", start - 1);
        commit(dir.path(), "al empezar", start);
        commit(dir.path(), "al acabar", end - 1);
        commit(dir.path(), "el día siguiente", end);
        let found = log(dir.path(), day).unwrap();
        let shown: Vec<(&str, &str)> = found
            .iter()
            .map(|c| (c.time.as_str(), c.subject.as_str()))
            .collect();
        assert_eq!(shown, [("23:59", "al acabar"), ("00:00", "al empezar")]);
        assert_eq!(log(dir.path(), day.prev().prev()).unwrap(), []);
    }

    #[test]
    fn at_most_fifty_and_an_empty_repository_has_none() {
        let dir = tempfile::tempdir().unwrap();
        git(dir.path(), &["init", "-q"], None);
        let day = Day::new(2026, 3, 10).unwrap();
        assert_eq!(log(dir.path(), day), Ok(Vec::new()));
        for n in 0..52 {
            commit(dir.path(), &format!("c{n}"), midnight(day) + n);
        }
        let found = log(dir.path(), day).unwrap();
        assert_eq!(found.len(), MAX_COMMITS);
        assert_eq!(found[0].subject, "c51");
    }

    #[test]
    fn a_range_is_read_at_once_and_bounded() {
        let dir = tempfile::tempdir().unwrap();
        git(dir.path(), &["init", "-q"], None);
        let day = Day::new(2026, 3, 10).unwrap();
        commit(dir.path(), "antes", midnight(day) - 1);
        commit(dir.path(), "uno", midnight(day));
        commit(dir.path(), "dos", midnight(day.next()) + 60);
        commit(dir.path(), "después", midnight(day.next().next()) + 3600);
        let subjects = |max| {
            let found = log_range(dir.path(), day, day.next(), max).unwrap();
            found.into_iter().map(|c| c.subject).collect::<Vec<_>>()
        };
        assert_eq!(subjects(200), ["dos", "uno"]);
        assert_eq!(subjects(1), ["dos"]);
    }

    #[test]
    fn every_worktree_is_the_same_repository() {
        let dir = tempfile::tempdir().unwrap();
        let main = dir.path().join("main");
        std::fs::create_dir_all(main.join("sub")).unwrap();
        git(&main, &["init", "-q"], None);
        commit(&main, "uno", 1_700_000_000);
        git(&main, &["worktree", "add", "-q", "../other"], None);
        let of = |p: &Path| repository(p).unwrap().1;
        assert_eq!(of(&main), of(&dir.path().join("other")));
        assert_eq!(of(&main), of(&main.join("sub")));
        let plain = dir.path().join("plain");
        std::fs::create_dir(&plain).unwrap();
        assert_eq!(repository(&plain), None);
    }

    #[test]
    fn a_missing_git_and_a_broken_repository_are_errors() {
        let dir = tempfile::tempdir().unwrap();
        let day = Day::new(2026, 3, 10).unwrap();
        assert_eq!(
            log_with("quetzal-no-such-git", dir.path(), day, day, 1),
            Err(GitError::Missing)
        );
        std::fs::write(dir.path().join(".git"), "gitdir: nowhere").unwrap();
        assert_eq!(log(dir.path(), day), Err(GitError::Failed));
    }

    #[cfg(windows)]
    #[test]
    fn a_slow_process_is_killed_with_its_children() {
        let dir = tempfile::tempdir().unwrap();
        let mut command = Command::new("cmd");
        command
            .current_dir(dir.path())
            .args(["/c", "ping -n 4 127.0.0.1 >nul & echo x>late.txt"]);
        let start = Instant::now();
        let out = run_bounded(command, Duration::from_millis(300));
        assert_eq!(out, Err(GitError::TooSlow));
        assert!(start.elapsed() < Duration::from_secs(2));
        std::thread::sleep(Duration::from_secs(4));
        assert!(!dir.path().join("late.txt").exists());
    }
}
