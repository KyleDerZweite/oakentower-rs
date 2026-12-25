use std::fmt;
use std::path::PathBuf;

/// Errors returned while locating, loading, or parsing catalog records.
#[derive(Debug)]
pub enum CatalogError {
    /// `OAKEN_DATA_DIR` was set, but does not point to a valid catalog root.
    InvalidDataDir { path: PathBuf },
    /// No catalog root was found via `OAKEN_DATA_DIR`, the workspace root, or `.`.
    NotFound,
    /// `GAME_VERSION` did not match the version expected by this build.
    VersionMismatch { expected: String, found: String },
    /// Filesystem error while reading a catalog path.
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    /// JSON syntax error while parsing a record or metadata overlay.
    Json {
        context: String,
        source: serde_json::Error,
    },
    /// A required catalog collection was missing or empty.
    MissingCollection { collection: String },
    /// A catalog record or metadata overlay failed structural validation.
    InvalidRecord { context: String, message: String },
}

impl CatalogError {
    pub(crate) fn io(path: impl Into<PathBuf>, source: std::io::Error) -> Self {
        Self::Io {
            path: path.into(),
            source,
        }
    }

    pub(crate) fn json(context: impl Into<String>, source: serde_json::Error) -> Self {
        Self::Json {
            context: context.into(),
            source,
        }
    }

    pub(crate) fn missing_collection(collection: impl Into<String>) -> Self {
        Self::MissingCollection {
            collection: collection.into(),
        }
    }

    pub(crate) fn invalid_record(context: impl Into<String>, message: impl Into<String>) -> Self {
        Self::InvalidRecord {
            context: context.into(),
            message: message.into(),
        }
    }
}

impl fmt::Display for CatalogError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidDataDir { path } => write!(
                f,
                "OAKEN_DATA_DIR='{}' is not a valid catalog root (expected GAME_VERSION and data/items)",
                path.display()
            ),
            Self::NotFound => write!(
                f,
                "could not locate catalog root (set OAKEN_DATA_DIR or run from workspace with data/)"
            ),
            Self::VersionMismatch { expected, found } => {
                write!(f, "expected game {expected}, found {found}")
            }
            Self::Io { path, source } => write!(f, "{}: {source}", path.display()),
            Self::Json { context, source } => write!(f, "{context}: {source}"),
            Self::MissingCollection { collection } => {
                write!(f, "missing or empty catalog collection: {collection}")
            }
            Self::InvalidRecord { context, message } => write!(f, "{context}: {message}"),
        }
    }
}

impl std::error::Error for CatalogError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io { source, .. } => Some(source),
            Self::Json { source, .. } => Some(source),
            _ => None,
        }
    }
}
