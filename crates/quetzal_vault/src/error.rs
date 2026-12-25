use std::path::PathBuf;

use crate::model::NoteId;

/// What a vault operation can fail with.
#[derive(Debug, thiserror::Error)]
pub enum VaultError {
    #[error("la carpeta es de solo lectura: {}", .0.display())]
    ReadOnly(PathBuf),
    #[error("no existe la nota {0}")]
    NotFound(NoteId),
    #[error("ya existe: {}", .0.display())]
    Exists(PathBuf),
    /// A note name, relative path or front-matter key/value that cannot be written.
    #[error("nombre no válido")]
    InvalidName,
    /// The file is not UTF-8, so writing it back would damage it.
    #[error("el archivo no es UTF-8: {}", .0.display())]
    NotUtf8(PathBuf),
    /// Front matter is never added to a file of a project's repository.
    #[error("no se agrega front-matter a un documento del repositorio: {}", .0.display())]
    RepoDocument(PathBuf),
    /// Links and reviews are only stored for project documentation.
    #[error("no es un documento de proyecto: {0}")]
    NotADocument(NoteId),
    #[error("el archivo cambió mientras se escribía: {}", .0.display())]
    Changed(PathBuf),
    #[error("revisión ilegible, no se reescribe: {}", .0.display())]
    BrokenReview(PathBuf),
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error(transparent)]
    Watch(#[from] notify::Error),
    #[error(transparent)]
    Database(#[from] rusqlite::Error),
}
