//! The name an agent signs with: `<client>-<6 chars>`, unique per process unless the host that
//! starts the server gives it a session id.

use std::collections::hash_map::RandomState;
use std::hash::{BuildHasher, Hasher};

const ALPHABET: &[u8; 36] = b"abcdefghijklmnopqrstuvwxyz0123456789";
const KNOWN: [&str; 5] = ["claude", "codex", "gemini", "opencode", "antigravity"];

/// The client's own name, reduced to something safe to write in a log.
pub fn base(client: &str) -> String {
    let lower = client.to_lowercase();
    if let Some(known) = KNOWN.iter().find(|k| lower.contains(*k)) {
        return (*known).to_string();
    }
    let clean: String = lower
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .take(24)
        .collect();
    let clean = clean
        .split('-')
        .filter(|p| !p.is_empty())
        .collect::<Vec<_>>()
        .join("-");
    match clean.as_str() {
        "" | "user" | "usuario" => "agente".into(),
        _ => clean,
    }
}

/// `session` makes the suffix repeatable (FNV-1a); without it, it is random.
pub fn suffix(session: Option<&str>) -> String {
    let mut n = match session {
        Some(session) => session.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| {
            (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
        }),
        // `RandomState` is seeded by the OS in each process.
        None => {
            let mut hasher = RandomState::new().build_hasher();
            hasher.write_u32(std::process::id());
            hasher.finish()
        }
    };
    let mut out = String::new();
    for _ in 0..6 {
        out.push(char::from(ALPHABET[(n % 36) as usize]));
        n /= 36;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_safe_and_never_the_user() {
        assert_eq!(base("claude-code"), "claude");
        assert_eq!(base("codex-mcp-client"), "codex");
        assert_eq!(base("My · Tool\n"), "my-tool");
        for name in ["", "Usuario", "user", "··"] {
            assert_eq!(base(name), "agente");
        }
    }

    #[test]
    fn a_session_id_repeats_the_suffix() {
        assert_eq!(suffix(Some("a")), suffix(Some("a")));
        assert_ne!(suffix(Some("a")), suffix(Some("b")));
        assert_eq!(suffix(None).len(), 6);
    }
}
