use std::ffi::OsStr;
use std::path::{Path, PathBuf};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("failed to resolve path {path}: {source}")]
    Canonicalize {
        path: PathBuf,
        source: std::io::Error,
    },

    #[error("git common directory {path} has no repository name")]
    GitCommonDir { path: PathBuf },

    #[error("{path} does not start with \"gitdir: \"")]
    GitFile { path: PathBuf },

    #[error("{path} has no directory name to use as the project name")]
    ProjectDir { path: PathBuf },

    #[error("failed to read {path}: {source}")]
    Read {
        path: PathBuf,
        source: std::io::Error,
    },
}

pub struct RunIdentity {
    pub config: PathBuf,
    pub name: String,
}

pub fn resolve(config_path: &Path) -> Result<RunIdentity, Error> {
    let config = canonicalize(config_path)?;
    let Some(dir) = config.parent() else {
        return Err(Error::ProjectDir { path: config });
    };
    let project = project_name(dir)?;
    let hash = config_hash(&config);
    let name = format!("{project}-{hash}");
    Ok(RunIdentity { config, name })
}

fn project_name(dir: &Path) -> Result<String, Error> {
    let git_entry = dir
        .ancestors()
        .map(|ancestor| ancestor.join(".git"))
        .find(|entry| entry.exists());
    let Some(entry) = git_entry else {
        return directory_name(dir);
    };
    let common = common_dir(&entry)?;
    repository_name(&common)
}

fn common_dir(entry: &Path) -> Result<PathBuf, Error> {
    let entry_path = entry.to_path_buf();
    if entry.is_dir() {
        return Ok(entry_path);
    }
    let git_dir = linked_git_dir(entry)?;
    let commondir_file = git_dir.join("commondir");
    if !commondir_file.exists() {
        return Ok(git_dir);
    }
    let content = read(&commondir_file)?;
    let relative = content.trim();
    let common = git_dir.join(relative);
    canonicalize(&common)
}

fn linked_git_dir(entry: &Path) -> Result<PathBuf, Error> {
    let content = read(entry)?;
    let Some(target) = content.trim().strip_prefix("gitdir: ") else {
        return Err(Error::GitFile {
            path: entry.to_path_buf(),
        });
    };
    let Some(parent) = entry.parent() else {
        return Err(Error::GitFile {
            path: entry.to_path_buf(),
        });
    };
    let git_dir = parent.join(target);
    canonicalize(&git_dir)
}

fn repository_name(common: &Path) -> Result<String, Error> {
    let git_dir = OsStr::new(".git");
    let repository = if common.file_name() == Some(git_dir) {
        common.parent()
    } else {
        Some(common)
    };
    repository
        .and_then(Path::file_name)
        .map(|name| name.to_string_lossy().trim_end_matches(".git").to_string())
        .filter(|name| !name.is_empty())
        .ok_or_else(|| Error::GitCommonDir {
            path: common.to_path_buf(),
        })
}

fn directory_name(dir: &Path) -> Result<String, Error> {
    dir.file_name()
        .map(|name| name.to_string_lossy().to_string())
        .ok_or_else(|| Error::ProjectDir {
            path: dir.to_path_buf(),
        })
}

fn config_hash(config: &Path) -> String {
    const FNV_OFFSET: u32 = 0x811c_9dc5;
    const FNV_PRIME: u32 = 0x0100_0193;
    let bytes = config.as_os_str().as_encoded_bytes();
    let hash = bytes.iter().fold(FNV_OFFSET, |hash, byte| {
        (hash ^ u32::from(*byte)).wrapping_mul(FNV_PRIME)
    });
    format!("{hash:08x}")
}

fn canonicalize(path: &Path) -> Result<PathBuf, Error> {
    path.canonicalize().map_err(|source| Error::Canonicalize {
        path: path.to_path_buf(),
        source,
    })
}

fn read(path: &Path) -> Result<String, Error> {
    std::fs::read_to_string(path).map_err(|source| Error::Read {
        path: path.to_path_buf(),
        source,
    })
}
