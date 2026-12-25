//! Embeds whatever Quetzal assets exist (they are produced separately): the UI icons in both
//! styles, the titlebar logo and, on Windows, the application icon as resource 1 (which gpui uses
//! for the window). A missing folder or file only means that icon falls back to motion-kit.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

/// Asset path prefix of each style's folder under `assets/`.
const STYLES: [(&str, &str); 2] = [("icons", "quetzal/"), ("icons-stroke", "quetzal-stroke/")];

fn include_path(path: &Path) -> String {
    path.display().to_string().replace('\\', "/")
}

/// Appends one `(path, bytes)` entry per svg of `dir`, served under `prefix`.
fn embed_dir(
    code: &mut String,
    dir: &Path,
    prefix: &str,
) -> Result<(), Box<dyn std::error::Error>> {
    println!("cargo:rerun-if-changed={}", dir.display());
    let mut icons: Vec<PathBuf> = std::fs::read_dir(dir)
        .map(|dir| {
            dir.filter_map(Result::ok)
                .map(|e| e.path())
                .filter(|p| p.extension().is_some_and(|x| x == "svg"))
                .collect()
        })
        .unwrap_or_default();
    icons.sort();
    for icon in &icons {
        println!("cargo:rerun-if-changed={}", icon.display());
        let name = icon
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        writeln!(
            code,
            "    (\"{prefix}{name}.svg\", include_bytes!(\"{}\")),",
            include_path(icon)
        )?;
    }
    Ok(())
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    println!("cargo:rerun-if-changed=build.rs");
    let manifest = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR")?);
    let assets = manifest.join("../../assets");
    let out = PathBuf::from(std::env::var("OUT_DIR")?);
    println!("cargo:rerun-if-changed={}", assets.display());

    let mut code = String::from("pub const QUETZAL_ICONS: &[(&str, &[u8])] = &[\n");
    for (folder, prefix) in STYLES {
        embed_dir(&mut code, &assets.join(folder), prefix)?;
    }
    code.push_str("];\n");
    let logo = assets.join("app-icon/quetzal-64.png");
    if logo.is_file() {
        writeln!(
            code,
            "pub const LOGO: Option<&[u8]> = Some(include_bytes!(\"{}\"));",
            include_path(&logo)
        )?;
    } else {
        code.push_str("pub const LOGO: Option<&[u8]> = None;\n");
    }
    std::fs::write(out.join("assets.rs"), code)?;

    #[cfg(windows)]
    {
        let ico = assets.join("app-icon/quetzal.ico");
        if ico.is_file() {
            println!("cargo:rerun-if-changed={}", ico.display());
            let rc = out.join("quetzal.rc");
            let ico = ico.canonicalize().unwrap_or(ico);
            // rc.exe wants forward slashes and no verbatim (`\\?\`) prefix.
            let shown = ico.display().to_string();
            let shown = shown
                .strip_prefix("\\\\?\\")
                .unwrap_or(&shown)
                .replace('\\', "/");
            std::fs::write(&rc, format!("1 ICON \"{shown}\"\n"))?;
            embed_resource::compile(&rc, embed_resource::NONE)
                .manifest_optional()
                .map_err(|e| format!("embedding the icon resource failed: {e}"))?;
        }
    }
    Ok(())
}
