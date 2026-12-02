use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::fs::{OpenOptions, TryLockError};
use std::os::unix::fs::{MetadataExt as _, OpenOptionsExt as _};
use std::path::Path;

use crate::docker;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("failed to run {runtime}: {source}")]
    Command {
        runtime: String,
        source: std::io::Error,
    },
    #[error(transparent)]
    Format(#[from] std::fmt::Error),
    #[error("invalid runtime output: {0}")]
    Json(#[from] serde_json::Error),
    #[error("runtime returned a resource without {0}")]
    MissingLabel(&'static str),
    #[error("{runtime} query failed: {stderr}")]
    Query { runtime: String, stderr: String },
}

#[derive(serde::Deserialize)]
struct NetworkRecord {
    id: String,
    labels: BTreeMap<String, String>,
}

#[derive(Default)]
struct Group {
    configs: BTreeSet<String>,
    containers: Vec<String>,
    missing_config: bool,
    networks: Vec<String>,
}

pub async fn run(runtime: &str) -> Result<String, Error> {
    let mut groups = BTreeMap::<String, Group>::new();
    let format =
        r#"[{{json .ID}},{{json (.Label "compose.run")}},{{json (.Label "compose.config")}}]"#;
    for (kind, args) in [
        (
            "container",
            vec![
                "ps",
                "--all",
                "--filter",
                "label=compose.run",
                "--format",
                format,
            ],
        ),
        (
            "network",
            vec![
                "network",
                "ls",
                "--filter",
                "label=compose.run",
                "--format",
                if runtime == "podman" {
                    "{{json .}}"
                } else {
                    format
                },
            ],
        ),
    ] {
        let records = query(runtime, &args).await?;
        for line in records.lines() {
            let (id, run, config) = if kind == "network" && runtime == "podman" {
                let record: NetworkRecord = serde_json::from_str(line)?;
                let missing = Error::MissingLabel(docker::RUN_LABEL);
                let run = record.labels.get(docker::RUN_LABEL).ok_or(missing)?.clone();
                let config = record.labels.get(docker::CONFIG_LABEL).cloned();
                (record.id, run, config)
            } else {
                let (id, run, config): (String, String, String) = serde_json::from_str(line)?;
                let config = if config.is_empty() {
                    None
                } else {
                    Some(config)
                };
                (id, run, config)
            };
            let group = groups.entry(run).or_default();
            match config {
                Some(path) => {
                    group.configs.insert(path);
                }
                None => group.missing_config = true,
            }
            if kind == "container" {
                group.containers.push(id);
            } else {
                group.networks.push(id);
            }
        }
    }
    let mut output = String::new();
    for (name, group) in groups {
        let status = lock_status(&name);
        let display_name: String = name.chars().flat_map(char::escape_debug).collect();
        writeln!(output, "run: {display_name}\n  lock: {status}")?;
        if group.missing_config || group.configs.is_empty() {
            output.push_str("  config: unknown\n");
        }
        for path in group.configs {
            let display_path: String = path.chars().flat_map(char::escape_debug).collect();
            writeln!(output, "  config: {display_path}")?;
        }
        for id in group.containers {
            writeln!(output, "  container: {id}")?;
        }
        for id in group.networks {
            writeln!(output, "  network: {id}")?;
        }
    }
    Ok(output)
}

async fn query(runtime: &str, args: &[&str]) -> Result<String, Error> {
    let output = match tokio::process::Command::new(runtime)
        .args(args)
        .output()
        .await
    {
        Ok(output) => output,
        Err(source) => {
            return Err(Error::Command {
                runtime: runtime.to_string(),
                source,
            });
        }
    };
    if !output.status.success() {
        return Err(Error::Query {
            runtime: runtime.to_string(),
            stderr: String::from_utf8_lossy(&output.stderr).trim().to_string(),
        });
    }
    let text = String::from_utf8_lossy(&output.stdout).to_string();
    Ok(text)
}

fn lock_status(name: &str) -> String {
    if name.is_empty()
        || !name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'))
        || name == "."
        || name == ".."
    {
        return "unknown (invalid run name)".to_string();
    }
    let filename = format!("compose-{name}.lock");
    let path = Path::new("/tmp").join(filename);
    let opened = OpenOptions::new()
        .read(true)
        .custom_flags(nix::libc::O_NOFOLLOW | nix::libc::O_NONBLOCK)
        .open(path);
    if let Err(error) = &opened {
        return format!("unknown (lock unavailable: {error})");
    }
    let Ok(file) = opened else {
        return "unknown (lock unavailable)".to_string();
    };
    let metadata = match file.metadata() {
        Ok(metadata) => metadata,
        Err(error) => return format!("unknown (lock inaccessible: {error})"),
    };
    if metadata.mode() & nix::libc::S_IFMT != nix::libc::S_IFREG {
        return "unknown (lock path is not a regular file)".to_string();
    }
    let result = file.try_lock_shared();
    if matches!(result, Err(TryLockError::WouldBlock)) {
        return "locked".to_string();
    }
    if let Err(TryLockError::Error(error)) = result {
        return format!("unknown (lock inaccessible: {error})");
    }
    "unlocked".to_string()
}
