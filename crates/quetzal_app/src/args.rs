//! Command line flags.

use std::ffi::OsString;
use std::path::PathBuf;

use crate::app::{Demo, Section};
use crate::graph::model::Mode;

pub const HELP: &str =
    "quetzal [--data-dir <ruta>] [--vault <ruta>] [--no-auto-mount] [quetzal://…]

  --data-dir <ruta>  Carpeta de ajustes (por defecto %APPDATA%\\Quetzal)
  --vault <ruta>     Bóveda (por defecto la de los ajustes o Documentos\\Quetzal)
  --no-auto-mount    No montar las notas de Selachi ni de Dronte
  --mcp              Servidor MCP por stdio para agentes, sin ventana
  quetzal://…        Abrir una nota o una búsqueda
  --help, --version";

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Args {
    pub data_dir: Option<PathBuf>,
    pub vault: Option<PathBuf>,
    pub no_auto_mount: bool,
    /// Development: start on the settings screen (`--open-settings[=section]`). Not in the help.
    pub open_settings: Option<Section>,
    /// Development: start on the graph (`--open-graph[=local]`). Not in the help.
    pub open_graph: Option<Mode>,
    /// Development: open the autocomplete at the last `[[` of the restored note
    /// (`--open-completion`). Not in the help.
    pub open_completion: bool,
    /// Development: `--demo-caret <text>`, `--demo-select <text>`, `--open-help`,
    /// `--open-plans`, `--focus-mode` and the ones of [`Demo`] for plans, to take pictures.
    /// Not in the help.
    pub demo: Demo,
    /// A `quetzal://` link, as the registered scheme passes it.
    pub uri: Option<String>,
    /// Serve MCP over stdio instead of opening a window.
    pub mcp: bool,
    pub help: bool,
    pub version: bool,
}

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum ArgError {
    #[error("falta la ruta de {0}")]
    MissingValue(&'static str),
    #[error("argumento desconocido: {0}")]
    Unknown(String),
}

pub fn parse(raw: impl IntoIterator<Item = OsString>) -> Result<Args, ArgError> {
    let mut args = Args::default();
    let mut raw = raw.into_iter();
    while let Some(arg) = raw.next() {
        let mut value = |flag| {
            raw.next()
                .filter(|v| !v.is_empty() && !v.to_string_lossy().starts_with("--"))
                .map(PathBuf::from)
                .ok_or(ArgError::MissingValue(flag))
        };
        match arg.to_str() {
            Some("--data-dir") => args.data_dir = Some(value("--data-dir")?),
            Some("--vault") => args.vault = Some(value("--vault")?),
            Some("--no-auto-mount") => args.no_auto_mount = true,
            Some("--open-completion") => args.open_completion = true,
            Some("--open-canvas") => args.demo.canvas = Some(value("--open-canvas")?),
            Some("--canvas-bench") => args.demo.bench = true,
            Some("--open-canvases") => args.demo.canvases = true,
            Some("--demo-import") => args.demo.import = Some(value("--demo-import")?),
            Some("--scroll-bench") => args.demo.scroll = true,
            Some("--canvas-demo") => {
                let state = value("--canvas-demo")?;
                args.demo.canvas_demo = Some(state.to_string_lossy().into_owned());
            }
            Some("--open-help") => args.demo.help = true,
            Some("--open-day") => {
                let day = value("--open-day")?;
                args.demo.day = Some(day.to_string_lossy().into_owned());
            }
            Some("--open-calendar") => args.demo.calendar = true,
            Some("--open-carry") => args.demo.carry = true,
            Some("--open-capture") => {
                let text = value("--open-capture")?;
                args.demo.capture = Some(text.to_string_lossy().into_owned());
            }
            Some("--open-release") => {
                let version = value("--open-release")?;
                args.demo.release = Some(version.to_string_lossy().into_owned());
            }
            Some("--demo-make") => args.demo.make = true,
            Some("--open-plans") => args.demo.plans = true,
            Some("--focus-mode") => args.demo.focus = true,
            Some("--open-documents") => args.demo.documents = true,
            Some("--open-split") => args.demo.split = true,
            Some("--review-panel") => args.demo.sheet = true,
            Some("--demo-changes") => args.demo.changes = true,
            Some("--demo-project") => args.demo.project = Some(value("--demo-project")?),
            Some("--open-note") => {
                let name = value("--open-note")?;
                args.demo.note = Some(name.to_string_lossy().into_owned());
            }
            Some("--demo-rename") => {
                let name = value("--demo-rename")?;
                args.demo.rename = Some(name.to_string_lossy().into_owned());
            }
            Some("--open-board") => args.demo.board = Some("board".into()),
            Some(flag) if flag.starts_with("--open-board=") => {
                let view = flag.split_once('=').map_or("", |(_, v)| v);
                args.demo.board = Some(view.to_string());
            }
            Some("--open-task") => {
                let title = value("--open-task")?;
                args.demo.task = Some(title.to_string_lossy().into_owned());
            }
            Some("--demo-caret") => {
                let text = value("--demo-caret")?;
                args.demo.caret = Some(text.to_string_lossy().into_owned());
            }
            Some("--demo-select") => {
                let text = value("--demo-select")?;
                args.demo.select = Some(text.to_string_lossy().into_owned());
            }
            Some("--open-graph") => args.open_graph = Some(Mode::Global),
            Some("--open-graph=local") => args.open_graph = Some(Mode::Local),
            Some("--open-settings") => args.open_settings = Some(Section::default()),
            Some(flag) if flag.starts_with("--open-settings=") => {
                let section = flag.split_once('=').and_then(|(_, s)| Section::parse(s));
                args.open_settings =
                    Some(section.ok_or_else(|| ArgError::Unknown(flag.to_string()))?);
            }
            Some("--mcp") => args.mcp = true,
            Some("--help" | "-h") => args.help = true,
            Some("--version" | "-V") => args.version = true,
            Some(link) if args.uri.is_none() && is_link(link) => args.uri = Some(link.into()),
            _ => return Err(ArgError::Unknown(arg.to_string_lossy().into_owned())),
        }
    }
    Ok(args)
}

fn is_link(arg: &str) -> bool {
    arg.get(..10)
        .is_some_and(|s| s.eq_ignore_ascii_case("quetzal://"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(list: &[&str]) -> Result<Args, ArgError> {
        parse(list.iter().map(OsString::from))
    }

    #[test]
    fn flags_and_paths() {
        let args = run(&["--data-dir", "d", "--vault", "v x", "--no-auto-mount"]).unwrap();
        assert_eq!(args.data_dir, Some("d".into()));
        assert_eq!(args.vault, Some("v x".into()));
        assert!(args.no_auto_mount);
        assert_eq!(args.open_graph, None);
        let open = |flag| run(&[flag]).map(|a| a.open_graph);
        assert_eq!(open("--open-graph"), Ok(Some(Mode::Global)));
        assert_eq!(open("--open-graph=local"), Ok(Some(Mode::Local)));
        assert_eq!(run(&[]).unwrap(), Args::default());
    }

    #[test]
    fn settings_flag_takes_a_section() {
        let open = |flag| run(&[flag]).map(|a| a.open_settings);
        assert_eq!(open("--open-settings"), Ok(Some(Section::Appearance)));
        assert_eq!(open("--open-settings=about"), Ok(Some(Section::About)));
        assert!(open("--open-settings=nope").is_err());
    }

    #[test]
    fn one_quetzal_link_is_accepted() {
        let uri = "quetzal://note/a.md";
        assert_eq!(run(&[uri]).unwrap().uri.as_deref(), Some(uri));
        assert!(run(&[uri, uri]).is_err());
        assert!(run(&["selachi://chat/1"]).is_err());
    }

    #[test]
    fn missing_values_and_unknown_flags() {
        assert_eq!(run(&["--vault"]), Err(ArgError::MissingValue("--vault")));
        assert_eq!(
            run(&["--data-dir", "--vault", "v"]),
            Err(ArgError::MissingValue("--data-dir"))
        );
        assert_eq!(run(&["x"]), Err(ArgError::Unknown("x".into())));
    }
}
