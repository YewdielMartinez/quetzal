//! `quetzal --mcp`: the same folders as the window, served to agents. Nothing is written here.

use std::path::{absolute, PathBuf};

use crate::args::Args;
use crate::roots::{self, Hosts};
use crate::settings;

pub fn run(args: Args) -> Result<(), String> {
    let data_dir = match args.data_dir {
        Some(dir) => dir,
        None => dirs::config_dir()
            .ok_or("no se encontró la carpeta de datos del usuario; usa --data-dir")?
            .join("Quetzal"),
    };
    let cwd = std::env::current_dir().map_err(|e| format!("sin carpeta de trabajo: {e}"))?;
    let (vault, no_auto_mount) = (args.vault, args.no_auto_mount);
    // Read on every call, so what the user mounts meanwhile counts.
    let load = move || {
        let settings = settings::peek(&data_dir)?;
        let vault: PathBuf = vault
            .clone()
            .or_else(|| settings.vault.clone())
            .or_else(|| dirs::document_dir().map(|d| d.join("Quetzal")))
            .ok_or("no se encontró la carpeta Documentos; usa --vault")?;
        let vault = absolute(&vault).map_err(|e| format!("ruta de bóveda no válida: {e}"))?;
        let hosts = (!no_auto_mount)
            .then(|| Hosts::detect(settings.auto_mount_selachi, settings.auto_mount_dronte))
            .flatten();
        let (roots, warnings) = roots::build(
            &vault,
            &settings.folders,
            hosts.as_ref(),
            &settings.project_docs,
        );
        for warning in warnings {
            eprintln!("quetzal --mcp: {warning}");
        }
        Ok(quetzal_mcp::Config {
            vault,
            roots,
            journal_folder: settings.journal_folder,
            daily_format: settings.daily_format,
            journal_agents: settings.journal_agents,
        })
    };
    quetzal_mcp::run_stdio(cwd, load).map_err(|e| e.to_string())
}
