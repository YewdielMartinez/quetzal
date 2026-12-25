#![allow(dead_code, clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::path::Path;

use quetzal_vault::{NoteId, Root, RootKind, Vault};

pub fn write(dir: &Path, rel: &str, text: &str) {
    let path = dir.join(rel);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

pub fn read(dir: &Path, rel: &str) -> String {
    fs::read_to_string(dir.join(rel)).unwrap()
}

pub fn vault(dir: &Path) -> Vault {
    Vault::open(vec![Root::new(dir, RootKind::Vault)]).unwrap()
}

pub fn id(vault: &Vault, title: &str) -> NoteId {
    vault
        .notes()
        .find(|n| n.title() == title)
        .unwrap_or_else(|| panic!("no note {title}"))
        .id
        .clone()
}

pub fn titles<'a>(notes: impl IntoIterator<Item = &'a quetzal_vault::NoteRecord>) -> Vec<String> {
    let mut out: Vec<String> = notes.into_iter().map(|n| n.title().to_string()).collect();
    out.sort();
    out
}
