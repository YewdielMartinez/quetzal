//! Note templates: the ones built in and the `.md` files of the vault's `Plantillas/` folder,
//! with their `{{fecha}}`, `{{titulo}}` and `{{proyecto}}` placeholders. Nothing here writes.

use std::path::Path;

/// The folder of the vault with the user's own templates.
pub const FOLDER: &str = "Plantillas";

/// Larger files are not templates.
const MAX_BYTES: u64 = 200_000;

const BUILT_IN: [(&str, &str); 5] = [
    (
        "Reunión",
        include_str!("../../../assets/templates/Reunion.md"),
    ),
    ("Bug", include_str!("../../../assets/templates/Bug.md")),
    ("Plan", include_str!("../../../assets/templates/Plan.md")),
    (
        "Decisión",
        include_str!("../../../assets/templates/Decision.md"),
    ),
    (
        "Diario",
        include_str!("../../../assets/templates/Diario.md"),
    ),
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Template {
    pub name: String,
    pub source: String,
}

/// What a template says for one note.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Filled {
    /// The lines between the `---` of the front matter.
    pub front: Option<String>,
    pub body: String,
}

/// `Reunion.md` replaces the built-in "Reunión".
fn key(name: &str) -> String {
    name.to_lowercase()
        .chars()
        .map(|c| match c {
            'á' => 'a',
            'é' => 'e',
            'í' => 'i',
            'ó' => 'o',
            'ú' => 'u',
            other => other,
        })
        .collect()
}

/// The built-in templates, then the vault's own; a vault file with the same name wins.
pub fn all(vault: &Path) -> Vec<Template> {
    let mut out: Vec<Template> = BUILT_IN
        .iter()
        .map(|(name, source)| Template {
            name: (*name).to_string(),
            source: (*source).to_string(),
        })
        .collect();
    let Ok(files) = std::fs::read_dir(vault.join(FOLDER)) else {
        return out;
    };
    let mut paths: Vec<_> = files.filter_map(Result::ok).map(|e| e.path()).collect();
    paths.sort();
    for path in paths {
        let markdown = path
            .extension()
            .is_some_and(|x| x.eq_ignore_ascii_case("md"));
        let small = path
            .metadata()
            .is_ok_and(|m| m.is_file() && m.len() <= MAX_BYTES);
        let (true, true, Some(stem)) = (markdown, small, path.file_stem()) else {
            continue;
        };
        let Ok(source) = std::fs::read_to_string(&path) else {
            continue;
        };
        let name = stem.to_string_lossy().into_owned();
        match out.iter_mut().find(|t| key(&t.name) == key(&name)) {
            Some(same) => *same = Template { name, source },
            None => out.push(Template { name, source }),
        }
    }
    out
}

/// One pass, so a title that looks like a placeholder is not replaced again.
fn replace(source: &str, values: &[(&str, &str)]) -> String {
    let mut out = String::with_capacity(source.len());
    let mut rest = source;
    while let Some(at) = rest.find("{{") {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        match values.iter().find(|(name, _)| rest[2..].starts_with(name)) {
            Some((name, value)) if rest[2 + name.len()..].starts_with("}}") => {
                out.push_str(value);
                rest = &rest[name.len() + 4..];
            }
            _ => {
                out.push('{');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// `(front matter lines, body)`.
fn split(text: &str) -> (Option<&str>, &str) {
    let Some(rest) = text.strip_prefix("---\n") else {
        return (None, text);
    };
    let mut at = 0;
    for line in rest.split_inclusive('\n') {
        if line.trim_end() == "---" {
            return (Some(&rest[..at]), &rest[at + line.len()..]);
        }
        at += line.len();
    }
    (None, text)
}

pub fn fill(source: &str, date: &str, title: &str, project: &str) -> Filled {
    let source = source.trim_start_matches('\u{feff}').replace("\r\n", "\n");
    let (front, body) = split(&source);
    let values = [("fecha", date), ("titulo", title), ("proyecto", project)];
    let front = front.map(|front| {
        front
            .lines()
            // A field left empty (a note of no project) goes.
            .filter_map(|line| {
                let filled = replace(line, &values);
                let emptied = line.contains("{{")
                    && filled
                        .split_once(':')
                        .is_some_and(|(_, v)| v.trim().is_empty());
                (!emptied).then_some(filled)
            })
            .collect::<Vec<_>>()
            .join("\n")
    });
    Filled {
        front: front.filter(|f| !f.trim().is_empty()),
        body: replace(body, &values),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn placeholders_are_replaced_and_unknown_ones_stay() {
        let out = fill(
            "---\nproject: {{proyecto}}\ntags: [x]\n---\n# {{titulo}} {{fecha}} {{otra}} {{{titulo}}}",
            "2026-12-24",
            "{{fecha}} 🦜",
            "",
        );
        assert_eq!(out.front.as_deref(), Some("tags: [x]"));
        assert_eq!(
            out.body,
            "# {{fecha}} 🦜 2026-12-24 {{otra}} {{{fecha}} 🦜}"
        );
        let out = fill(
            "---\r\nproject: {{proyecto}}\r\n---\r\nhola",
            "d",
            "t",
            "eco",
        );
        assert_eq!(out.front.as_deref(), Some("project: eco"));
        assert_eq!(out.body, "hola");
        let out = fill("---\nproject: {{proyecto}}\n---\nx", "d", "t", "");
        assert_eq!(out.front, None);
        assert_eq!(
            fill("---\nsin cierre", "d", "t", "p").body,
            "---\nsin cierre"
        );
    }

    #[test]
    fn built_in_ones_are_offered_and_the_vault_wins() {
        let dir = tempfile::tempdir().unwrap();
        let names = |all: &[Template]| all.iter().map(|t| t.name.clone()).collect::<Vec<_>>();
        assert_eq!(
            names(&all(dir.path())),
            ["Reunión", "Bug", "Plan", "Decisión", "Diario"]
        );
        assert!(!dir.path().join(FOLDER).exists(), "nothing is written");
        let folder = dir.path().join(FOLDER);
        std::fs::create_dir(&folder).unwrap();
        std::fs::write(folder.join("Reunion.md"), "mía").unwrap();
        std::fs::write(folder.join("Receta.md"), "r").unwrap();
        std::fs::write(folder.join("nota.txt"), "no").unwrap();
        let found = all(dir.path());
        assert_eq!(
            names(&found),
            ["Reunion", "Bug", "Plan", "Decisión", "Diario", "Receta"]
        );
        assert_eq!(found[0].source, "mía");
    }
}
