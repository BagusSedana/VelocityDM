use thiserror::Error;

#[derive(Debug, Error)]
pub enum CoreError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("HTTP error: {0}")]
    Http(String),

    #[error("Server returned permanent HTTP status {0}")]
    PermanentHttp(u16),

    #[error("Database error: {0}")]
    Database(#[from] rusqlite::Error),

    #[error("Serialization error: {0}")]
    Serialization(#[from] serde_json::Error),

    #[error("Destination file already exists: {0}")]
    NameConflict(String),

    #[error("Invalid or corrupted resume metadata: {0}")]
    InvalidMeta(String),

    #[error("Relink rejected: {0}")]
    RelinkMismatch(String),

    #[error("Task not found: {0}")]
    NotFound(String),

    #[error("Operation cancelled")]
    Cancelled,

    #[error("Invalid URL: {0}")]
    InvalidUrl(String),

    #[error("{0}")]
    Other(String),
}
