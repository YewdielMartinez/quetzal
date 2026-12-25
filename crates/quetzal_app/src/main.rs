//! Quetzal: the notes app of the ecosystem, built with GPUI and motion-kit-gpui.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used))]

mod app;
mod args;
mod bridge;
mod canvas;
mod complete;
mod document;
mod eco;
mod format_ops;
mod graph;
mod icons;
mod live;
mod markdown;
mod mcp;
mod plans;
mod queue;
mod roots;
mod service;
mod settings;
mod tabs;
mod tasks;
mod templates;
mod tree;
mod ui;

use gpui::{
    prelude::*, px, size, App, Application, Bounds, Size, TitlebarOptions, WindowBounds,
    WindowOptions,
};

use app::{Boot, LinkBoot, QuetzalApp};
use bridge::Bridge;

fn boot(args: args::Args, link: LinkBoot) -> Result<Boot, String> {
    let (custom_vault, custom_data_dir) = (args.vault.is_some(), args.data_dir.is_some());
    let data_dir = match args.data_dir {
        Some(dir) => dir,
        None => dirs::config_dir()
            .ok_or("no se encontró la carpeta de datos del usuario; usa --data-dir")?
            .join("Quetzal"),
    };
    std::fs::create_dir_all(&data_dir)
        .map_err(|e| format!("no se pudo crear {}: {e}", data_dir.display()))?;
    let (settings, warning) = settings::load(&data_dir);
    let vault_dir = match args.vault.or_else(|| settings.vault.clone()) {
        Some(dir) => dir,
        None => dirs::document_dir()
            .ok_or("no se encontró la carpeta Documentos; usa --vault")?
            .join("Quetzal"),
    };
    let vault_dir = std::path::absolute(&vault_dir)
        .map_err(|e| format!("ruta de bóveda no válida {}: {e}", vault_dir.display()))?;
    std::fs::create_dir_all(&vault_dir)
        .map_err(|e| format!("no se pudo crear la bóveda {}: {e}", vault_dir.display()))?;
    Ok(Boot {
        data_dir,
        vault_dir,
        auto_mount: !args.no_auto_mount,
        custom_vault,
        custom_data_dir,
        settings,
        warning,
        open_settings: args.open_settings,
        open_graph: args.open_graph,
        open_completion: args.open_completion,
        link,
    })
}

fn main() {
    let args = match args::parse(std::env::args_os().skip(1)) {
        Ok(args) => args,
        Err(error) => {
            eprintln!("quetzal: {error}");
            std::process::exit(2);
        }
    };
    if args.help {
        println!("{}", args::HELP);
        return;
    }
    if args.version {
        println!("quetzal {}", env!("CARGO_PKG_VERSION"));
        return;
    }
    // Before the pipe and GPUI: no window, no single instance.
    if args.mcp {
        if let Err(error) = mcp::run(args) {
            eprintln!("quetzal --mcp: {error}");
            std::process::exit(1);
        }
        return;
    }
    // One instance per data directory: a second one hands its link over and leaves.
    let isolated = args
        .data_dir
        .as_deref()
        .map(|dir| std::path::absolute(dir).unwrap_or_else(|_| dir.to_path_buf()));
    let pipe = eco::pipe_name(eco_link::App::Quetzal, isolated.as_deref());
    let listening = match eco::start(&pipe, args.uri.as_deref()) {
        eco::Startup::Continue(listening) => listening,
        eco::Startup::HandedOver => return,
    };
    let link = LinkBoot {
        listening,
        bridge: Bridge::new(isolated.as_deref()),
        uri: args.uri.clone(),
    };
    let demo = args.demo.clone();
    let boot = match boot(args, link) {
        Ok(boot) => boot,
        Err(error) => {
            eprintln!("quetzal: {error}");
            std::process::exit(1);
        }
    };

    Application::new()
        .with_assets(icons::Assets)
        .run(move |cx: &mut App| {
            if let Err(error) = cx.text_system().add_fonts(mk_theme::fonts::embedded()) {
                eprintln!("quetzal: no se pudieron registrar las fuentes: {error}");
            }
            // The hand written font of the boards.
            let hand = std::borrow::Cow::Borrowed(canvas::rotated::HAND_FONT);
            if let Err(error) = cx.text_system().add_fonts(vec![hand]) {
                eprintln!("quetzal: no se pudo registrar la letra manuscrita: {error}");
            }
            let text_system = cx.text_system().clone();
            mk_theme::fonts::register_source(move || text_system.all_font_names());
            mk_ui::init(cx);
            // The icon set (`icon_style` in the settings) before the first window paints.
            icons::apply_style(boot.settings.icon_style, cx);
            app::bind_keys(cx);
            cx.on_window_closed(|cx| {
                if cx.windows().is_empty() {
                    cx.quit();
                }
            })
            .detach();

            let bounds = Bounds::centered(None, size(px(1180.0), px(760.0)), cx);
            let opened = cx.open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    titlebar: Some(TitlebarOptions {
                        title: Some("Quetzal".into()),
                        appears_transparent: true,
                        ..Default::default()
                    }),
                    window_min_size: Some(Size {
                        width: px(640.0),
                        height: px(480.0),
                    }),
                    ..Default::default()
                },
                move |window, cx| cx.new(|cx| QuetzalApp::new(boot, window, cx)),
            );
            match opened {
                Ok(window) => {
                    // Before the vault answers, so the tabs find it.
                    let _ = window.update(cx, |app, _, _| app.typing.demo = demo);
                    cx.activate(true);
                }
                Err(error) => {
                    eprintln!("quetzal: no se pudo abrir la ventana: {error}");
                    cx.quit();
                }
            }
        });
}
