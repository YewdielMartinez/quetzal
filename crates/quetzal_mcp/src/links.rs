//! The links an agent may write: `[[names]]` and URIs, never file paths.

use eco_link::LinkUri;

pub fn check(text: &str) -> Result<String, String> {
    let text = text.trim();
    let wrong = || {
        format!(
            "Vínculo no válido: «{text}». Usa [[Nombre]], quetzal://, selachi://, dronte:// o \
             https://; para adjuntar un archivo usa «file» en attach_to_task."
        )
    };
    if text.chars().any(char::is_control) || text.len() > 2000 {
        return Err(wrong());
    }
    let ok = if let Some(name) = text.strip_prefix("[[").and_then(|t| t.strip_suffix("]]")) {
        !name.trim().is_empty()
            && !name.contains(['[', ']', ':'])
            && !name.starts_with(['/', '\\'])
            && !name.split(['/', '\\']).any(|p| p.trim() == "..")
    } else if let Some((scheme, rest)) = text.split_once("://") {
        match scheme {
            "http" | "https" => !rest.is_empty() && !rest.contains(' '),
            _ => text.parse::<LinkUri>().is_ok(),
        }
    } else {
        false
    };
    if ok {
        Ok(text.to_string())
    } else {
        Err(wrong())
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn names_and_uris_but_no_paths() {
        for good in [
            "[[Plan login]]",
            "[[tareas/adjuntos/t-aaaaaa/a.png]]",
            "https://example.com/x",
            "dronte://table/local/app/users",
            "quetzal://task/t-abc123",
            "quetzal://canvas/tableros/Mapa%20de%20ideas.md",
        ] {
            assert!(super::check(good).is_ok(), "{good}");
        }
        for bad in [
            "C:\\x",
            "[[../x]]",
            "[[a\\..\\b]]",
            "[[/etc/x]]",
            "[[C:/x]]",
            "file:///c:/x",
            "quetzal://note/../x.md",
            "quetzal://canvas/../x.md",
            "quetzal://canvas/",
            "texto",
            "[[]]",
        ] {
            assert!(super::check(bad).is_err(), "{bad}");
        }
    }
}
