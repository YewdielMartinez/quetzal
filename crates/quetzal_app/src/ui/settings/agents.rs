//! The agents section: how to connect Claude Code, Codex or another MCP client to Quetzal.

use std::path::{Path, PathBuf};

use gpui::{div, prelude::*, px, AnyElement, Context};
use mk_ui::toast::Toast;
use mk_ui::{ButtonSize, CodeBlock, CopyButton};

use super::kit::Kit;
use crate::app::QuetzalApp;

const INTRO: &str = "Los agentes pueden leer notas, tomar y terminar tareas, proponer planes y \
dibujar en pizarras. Solo ven la bóveda y los proyectos montados, y no pueden borrar nada.";

/// The text the section shows and copies.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Commands {
    pub claude: String,
    pub codex: String,
    pub json: String,
}

/// The running program, or the bare name when the system does not tell its path.
pub fn program() -> PathBuf {
    std::env::current_exe().unwrap_or_else(|_| PathBuf::from("quetzal"))
}

/// The commands for the program at `exe`. `vault` and `data_dir` are given only when the app was
/// started with `--vault` or `--data-dir`; their flags come after `--mcp`, each path quoted.
pub fn commands(exe: &Path, vault: Option<&Path>, data_dir: Option<&Path>) -> Commands {
    let exe = exe.display().to_string();
    let mut flags = String::new();
    let mut args = vec!["--mcp".to_string()];
    for (flag, path) in [("--vault", vault), ("--data-dir", data_dir)] {
        if let Some(path) = path {
            let path = path.display().to_string();
            flags.push_str(&format!(" {flag} \"{path}\""));
            args.push(flag.to_string());
            args.push(path);
        }
    }
    let config = serde_json::json!({
        "mcpServers": { "quetzal": { "command": exe, "args": args } }
    });
    Commands {
        claude: format!("claude mcp add --scope user quetzal -- \"{exe}\" --mcp{flags}"),
        codex: format!("codex mcp add quetzal -- \"{exe}\" --mcp{flags}"),
        json: serde_json::to_string_pretty(&config).unwrap_or_default(),
    }
}

impl QuetzalApp {
    pub(super) fn agents_section(&mut self, kit: Kit, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let theme = kit.theme;
        let c = theme.colors;
        let exe = program();
        let vault = self.custom_vault.then_some(self.vault_dir.as_path());
        let data_dir = self.custom_data_dir.then_some(self.data_dir.as_path());
        let text = commands(&exe, vault, data_dir);

        let copy = |id: &'static str, text: String| {
            let app = cx.weak_entity();
            div().flex_none().debug_selector(move || id.into()).child(
                CopyButton::new(id, &theme, text)
                    .size(ButtonSize::Sm)
                    .on_copy(move |_, cx| {
                        let _ = app.update(cx, |app, cx| app.toast(Toast::success("Copiado"), cx));
                    }),
            )
        };
        let snippet = |id: &'static str, code: String| {
            div()
                .w_full()
                .min_w_0()
                .px(px(16.0))
                .pb(px(10.0))
                .debug_selector(move || id.into())
                .child(
                    CodeBlock::new(id, &theme, code)
                        .copyable(false)
                        .line_numbers(false)
                        .wrap(true),
                )
                .into_any_element()
        };

        let intro = div()
            .px(px(16.0))
            .py(px(12.0))
            .text_color(c.muted)
            .child(INTRO)
            .into_any_element();
        let claude = kit.group(
            "Claude Code",
            vec![
                kit.row(
                    "Comando",
                    "Ejecútalo una vez en una terminal.",
                    copy("settings-agents-copy-claude", text.claude.clone()),
                ),
                snippet("settings-agents-claude", text.claude),
            ],
        );
        let codex = kit.group(
            "Codex",
            vec![
                kit.row(
                    "Comando",
                    "Ejecútalo una vez en una terminal.",
                    copy("settings-agents-copy-codex", text.codex.clone()),
                ),
                snippet("settings-agents-codex", text.codex),
            ],
        );
        let other = kit.group(
            "Otro cliente",
            vec![
                kit.row(
                    "Configuración MCP",
                    "Para cualquier cliente que lea «mcpServers».",
                    copy("settings-agents-copy-json", text.json.clone()),
                ),
                snippet("settings-agents-json", text.json),
            ],
        );
        vec![kit.group("", vec![intro]), claude, codex, other]
    }
}

#[cfg(test)]
mod tests {
    use gpui::{px, size, Modifiers, TestAppContext};

    use super::*;
    use crate::app::Section;
    use crate::tasks::window_tests::open;

    fn json_args(json: &str) -> (String, Vec<String>) {
        let value: serde_json::Value = serde_json::from_str(json).unwrap();
        let quetzal = &value["mcpServers"]["quetzal"];
        let command = quetzal["command"].as_str().unwrap().to_string();
        let args = quetzal["args"]
            .as_array()
            .unwrap()
            .iter()
            .map(|a| a.as_str().unwrap().to_string())
            .collect();
        (command, args)
    }

    #[test]
    fn default_paths_have_no_flags_and_keep_spaces() {
        let exe = Path::new(r"C:\Program Files\Quetzal\quetzal.exe");
        let built = commands(exe, None, None);
        assert_eq!(
            built.claude,
            r#"claude mcp add --scope user quetzal -- "C:\Program Files\Quetzal\quetzal.exe" --mcp"#
        );
        assert_eq!(
            built.codex,
            r#"codex mcp add quetzal -- "C:\Program Files\Quetzal\quetzal.exe" --mcp"#
        );
        let (command, args) = json_args(&built.json);
        assert_eq!(command, r"C:\Program Files\Quetzal\quetzal.exe");
        assert_eq!(args, ["--mcp"]);
        assert!(built
            .json
            .contains(r#""C:\\Program Files\\Quetzal\\quetzal.exe""#));
    }

    #[test]
    fn accents_and_apostrophes_are_kept_and_quoted() {
        let exe = Path::new(r"C:\Users\José O'Brien\AppData\Quetzal\quetzal.exe");
        let vault = Path::new(r"D:\Bóveda ñ\Notas");
        let data = Path::new(r"E:\Datos de Quetzal");
        let built = commands(exe, Some(vault), Some(data));
        assert_eq!(
            built.claude,
            concat!(
                r#"claude mcp add --scope user quetzal -- "C:\Users\José O'Brien\AppData\Quetzal\quetzal.exe" --mcp"#,
                r#" --vault "D:\Bóveda ñ\Notas" --data-dir "E:\Datos de Quetzal""#,
            )
        );
        assert_eq!(
            built.codex,
            concat!(
                r#"codex mcp add quetzal -- "C:\Users\José O'Brien\AppData\Quetzal\quetzal.exe" --mcp"#,
                r#" --vault "D:\Bóveda ñ\Notas" --data-dir "E:\Datos de Quetzal""#,
            )
        );
        let (command, args) = json_args(&built.json);
        assert_eq!(
            command,
            r"C:\Users\José O'Brien\AppData\Quetzal\quetzal.exe"
        );
        assert_eq!(
            args,
            [
                "--mcp",
                "--vault",
                r"D:\Bóveda ñ\Notas",
                "--data-dir",
                r"E:\Datos de Quetzal"
            ]
        );
    }

    #[test]
    fn only_the_custom_vault_adds_its_flag() {
        let exe = Path::new("quetzal.exe");
        let built = commands(exe, Some(Path::new(r"D:\Notas")), None);
        assert_eq!(
            built.claude,
            r#"claude mcp add --scope user quetzal -- "quetzal.exe" --mcp --vault "D:\Notas""#
        );
        let (_, args) = json_args(&built.json);
        assert_eq!(args, ["--mcp", "--vault", r"D:\Notas"]);
    }

    #[gpui::test]
    fn the_copy_buttons_copy_the_command_and_show_a_notice(cx: &mut TestAppContext) {
        let rig = open(cx, &[]);
        rig.app.update_in(rig.cx, |app, window, cx| {
            app.open_settings(Section::Agents, window, cx);
        });
        rig.cx.run_until_parked();
        let expected = commands(&program(), None, None);

        let copy = rig.cx.debug_bounds("settings-agents-copy-claude").unwrap();
        rig.cx.simulate_click(copy.center(), Modifiers::none());
        rig.cx.run_until_parked();
        let copied = rig.cx.read_from_clipboard().and_then(|item| item.text());
        assert_eq!(copied.as_deref(), Some(expected.claude.as_str()));
        let toasts = rig
            .app
            .read_with(rig.cx, |app, cx| app.toaster.read(cx).len());
        assert_eq!(toasts, 1);

        // A narrow window: the commands wrap inside the window, the buttons stay on screen.
        rig.cx.simulate_resize(size(px(520.0), px(700.0)));
        rig.cx.run_until_parked();
        let window_w = 520.0;
        for id in [
            "settings-agents-claude",
            "settings-agents-codex",
            "settings-agents-json",
            "settings-agents-copy-json",
        ] {
            let bounds = rig.cx.debug_bounds(id).unwrap();
            assert!(f32::from(bounds.right()) <= window_w, "{id} overflows");
        }
    }
}
