use std::fs::{File, OpenOptions, TryLockError};
use std::path::{Path, PathBuf};

use crate::run_identity::RunIdentity;

const LOCK_DIR: &str = "/tmp";

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("compose is already running {config} as {name} (lock {path})")]
    Held {
        config: PathBuf,
        name: String,
        path: PathBuf,
    },

    #[error("failed to lock {path}: {source}")]
    Lock {
        path: PathBuf,
        source: std::io::Error,
    },

    #[error("failed to open lock file {path}: {source}")]
    Open {
        path: PathBuf,
        source: std::io::Error,
    },
}

pub fn acquire(identity: &RunIdentity) -> Result<File, Error> {
    let file_name = format!("compose-{}.lock", identity.name);
    let path = Path::new(LOCK_DIR).join(file_name);
    let file = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(&path)
        .map_err(|source| Error::Open {
            path: path.clone(),
            source,
        })?;
    file.try_lock()
        .map_err(|error| lock_error(error, identity, path))?;
    Ok(file)
}

fn lock_error(error: TryLockError, identity: &RunIdentity, path: PathBuf) -> Error {
    match error {
        TryLockError::WouldBlock => Error::Held {
            config: identity.config.clone(),
            name: identity.name.clone(),
            path,
        },
        TryLockError::Error(source) => Error::Lock { path, source },
    }
}
