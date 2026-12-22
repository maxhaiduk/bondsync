use std::path::PathBuf;

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("io error at {path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },

    #[error("parse error at {path}: {message}")]
    Parse { path: PathBuf, message: String },

    #[error(
        "refusing to write to the running system at {path}; \
mount the target partition read-write at another path, \
or use the live-USB image (M13) once it ships"
    )]
    LiveRoot { path: PathBuf },

    #[error("permission denied writing {path}: {source} (try running with sudo)")]
    Permission {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
}
