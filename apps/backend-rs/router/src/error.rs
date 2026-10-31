//! What can go wrong in the router, in the words the admin CLI prints. An
//! HTTP answer says the code instead (`api::ApiError`).

use std::path::PathBuf;

#[derive(Debug)]
pub enum Error {
    Sqlite(rusqlite::Error),
    Io(std::io::Error),
    /// The database file was made with another schema than this build has:
    /// the objects that differ.
    SchemaMismatch { path: PathBuf, differences: Vec<String> },
    /// What the admin gave is not usable (a policy, an endpoint table, a
    /// bundle, the configuration file).
    Invalid(String),
    /// What the admin named is not there.
    NotFound(String),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Sqlite(error) => write!(f, "sqlite error: {error}"),
            Error::Io(error) => write!(f, "io error: {error}"),
            Error::SchemaMismatch { path, differences } => write!(
                f,
                "the router database {} was made with another schema ({}); nothing carries a \
                 database across a schema change: delete it (and its -wal/-shm files) so it is made again",
                path.display(),
                differences.join(", ")
            ),
            Error::Invalid(message) => write!(f, "{message}"),
            Error::NotFound(what) => write!(f, "{what} was not found"),
        }
    }
}

impl std::error::Error for Error {}

impl From<rusqlite::Error> for Error {
    fn from(error: rusqlite::Error) -> Self {
        Error::Sqlite(error)
    }
}

impl From<std::io::Error> for Error {
    fn from(error: std::io::Error) -> Self {
        Error::Io(error)
    }
}

pub type Result<T> = std::result::Result<T, Error>;
