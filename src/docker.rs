use std::collections::BTreeMap;
use std::os::unix::process::CommandExt as _;

use tokio::process;

pub const RUN_LABEL: &str = "compose.run";
pub const CONFIG_LABEL: &str = "compose.config";

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("docker build failed for {context}: {source}")]
    Build {
        context: String,
        source: std::io::Error,
    },

    #[error("docker build failed for {context} with exit code {code}")]
    BuildFailed { context: String, code: i32 },

    #[error("docker build failed for {context} (killed by signal)")]
    BuildKilled { context: String },

    #[error("docker exec failed: {source}")]
    Exec { source: std::io::Error },

    #[error("docker inspect failed: {source}")]
    Inspect { source: std::io::Error },

    #[error("docker inspect failed: {stderr}")]
    InspectFailed { stderr: String },

    #[error(transparent)]
    InspectOutput(#[from] std::str::ParseBoolError),

    #[error("docker ps failed: {source}")]
    List { source: std::io::Error },

    #[error("docker ps failed with exit code {code}: {stderr}")]
    ListFailed { code: i32, stderr: String },

    #[error("docker ps failed (killed by signal)")]
    ListKilled,

    #[error("docker network create failed: {source}")]
    NetworkCreate { source: std::io::Error },

    #[error("docker network create failed with exit code {code}: {stderr}")]
    NetworkCreateFailed { code: i32, stderr: String },

    #[error("docker network create failed (killed by signal)")]
    NetworkCreateKilled,

    #[error("docker network rm failed: {source}")]
    NetworkRm { source: std::io::Error },

    #[error("docker network rm failed with exit code {code}: {stderr}")]
    NetworkRmFailed { code: i32, stderr: String },

    #[error("docker network rm failed (killed by signal)")]
    NetworkRmKilled,

    #[error("docker rm failed: {source}")]
    Rm { source: std::io::Error },

    #[error("docker rm failed with exit code {code}: {stderr}")]
    RmFailed { code: i32, stderr: String },

    #[error("docker rm failed (killed by signal)")]
    RmKilled,

    #[error("docker stop failed for {name}: {source}")]
    Stop {
        name: String,
        source: std::io::Error,
    },

    #[error("docker stop failed for {name} with exit code {code}: {stderr}")]
    StopFailed {
        name: String,
        code: i32,
        stderr: String,
    },

    #[error("docker stop failed for {name} (killed by signal)")]
    StopKilled { name: String },

    #[error("container {name} no longer exists")]
    StopNotFound { name: String },
}

pub struct RunConfig<'cfg> {
    pub command: Option<&'cfg crate::config::Command>,
    pub config_path: &'cfg std::path::Path,
    pub container_name: &'cfg str,
    pub env: &'cfg BTreeMap<String, String>,
    pub flags: &'cfg [String],
    pub image: &'cfg str,
    pub network: &'cfg str,
    pub network_alias: &'cfg str,
}

pub fn container_name(network: &str, process_name: &str) -> String {
    format!("{network}-{process_name}")
}

pub fn image_tag(network: &str, process_name: &str, image: Option<&str>) -> String {
    match image {
        Some(explicit) => explicit.to_string(),
        None => format!("{network}-{process_name}").to_ascii_lowercase(),
    }
}

pub fn build_command(binary: &str, tag: &str, context: &str, flags: &[String]) -> process::Command {
    let mut cmd = process::Command::new(binary);
    cmd.arg("build");
    if binary == "docker" {
        cmd.arg("--progress=plain");
    }
    cmd.arg("--tag").arg(tag);
    cmd.args(flags).arg("--").arg(context);
    let piped_out = std::process::Stdio::piped();
    let piped_err = std::process::Stdio::piped();
    cmd.stdout(piped_out).stderr(piped_err);
    cmd.kill_on_drop(true);
    cmd
}

pub fn run_command(binary: &str, run: &RunConfig<'_>) -> std::process::Command {
    let label = run_label(run.network);
    let config = config_label(run.config_path);
    let mut cmd = crate::parent_death::command(binary);
    cmd.arg("run")
        .arg("--rm")
        .arg("--name")
        .arg(run.container_name)
        .arg("--network")
        .arg(run.network)
        .arg("--network-alias")
        .arg(run.network_alias)
        .arg("--label")
        .arg(label)
        .arg("--label")
        .arg(config)
        .arg("--log-driver")
        .arg("none");

    for (key, value) in run.env {
        cmd.arg("--env").arg(key).env(key, value);
    }

    cmd.args(run.flags).arg("--").arg(run.image);

    match run.command {
        Some(crate::config::Command::String(command)) => {
            let args = command.split_whitespace();
            cmd.args(args);
        }
        Some(crate::config::Command::List(args)) => {
            cmd.args(args);
        }
        None => {}
    }

    let piped_out = std::process::Stdio::piped();
    let piped_err = std::process::Stdio::piped();
    cmd.stdout(piped_out).stderr(piped_err).process_group(0);

    cmd
}

pub async fn exec_check(
    binary: &str,
    container: &str,
    args: &[String],
) -> Result<std::process::Output, Error> {
    let mut cmd = process::Command::new(binary);
    cmd.arg("exec").arg(container);
    for arg in args {
        cmd.arg(arg);
    }
    cmd.output().await.map_err(|source| Error::Exec { source })
}

pub async fn is_running(binary: &str, name: &str) -> Result<bool, Error> {
    let output = match process::Command::new(binary)
        .args([
            "container",
            "inspect",
            "--format",
            "{{.State.Running}}",
            name,
        ])
        .output()
        .await
    {
        Ok(output) => output,
        Err(source) => return Err(Error::Inspect { source }),
    };
    if output.status.success() {
        let running = String::from_utf8_lossy(&output.stdout).trim().parse()?;
        return Ok(running);
    }
    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
    if stderr.contains("No such container") || stderr.contains("no such container") {
        return Ok(false);
    }
    Err(Error::InspectFailed { stderr })
}

pub async fn stop(binary: &str, name: &str, timeout_secs: Option<u64>) -> Result<(), Error> {
    let mut cmd = process::Command::new(binary);
    cmd.arg("stop");
    if let Some(secs) = timeout_secs {
        let secs_str = secs.to_string();
        cmd.arg("--time").arg(secs_str);
    }
    cmd.arg(name);
    let output = cmd.output().await.map_err(|source| Error::Stop {
        name: name.to_string(),
        source,
    })?;

    if !output.status.success() {
        let Some(code) = output.status.code() else {
            return Err(Error::StopKilled {
                name: name.to_string(),
            });
        };
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        if stderr.contains("No such container") || stderr.contains("no such container") {
            return Err(Error::StopNotFound {
                name: name.to_string(),
            });
        }
        return Err(Error::StopFailed {
            name: name.to_string(),
            code,
            stderr,
        });
    }

    Ok(())
}

pub async fn rm(binary: &str, name: &str) -> Result<(), Error> {
    let output = process::Command::new(binary)
        .arg("rm")
        .arg("--force")
        .arg(name)
        .output()
        .await
        .map_err(|source| Error::Rm { source })?;

    if !output.status.success() {
        let Some(code) = output.status.code() else {
            return Err(Error::RmKilled);
        };
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        let already_gone =
            stderr.contains("No such container") || stderr.contains("already in progress");
        if !already_gone {
            return Err(Error::RmFailed { code, stderr });
        }
    }

    Ok(())
}

fn run_label(run_name: &str) -> String {
    format!("{RUN_LABEL}={run_name}")
}

pub async fn labeled_containers(binary: &str, run_name: &str) -> Result<Vec<String>, Error> {
    let label = run_label(run_name);
    let filter = format!("label={label}");
    let output = process::Command::new(binary)
        .args(["ps", "--all", "--format", "{{.Names}}", "--filter"])
        .arg(filter)
        .output()
        .await
        .map_err(|source| Error::List { source })?;

    if !output.status.success() {
        let Some(code) = output.status.code() else {
            return Err(Error::ListKilled);
        };
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        return Err(Error::ListFailed { code, stderr });
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    let names = stdout.lines().map(str::to_string).collect();
    Ok(names)
}

fn config_label(path: &std::path::Path) -> std::ffi::OsString {
    let mut label = std::ffi::OsString::from(format!("{CONFIG_LABEL}="));
    label.push(path);
    label
}

pub async fn network_create(
    binary: &str,
    name: &str,
    config_path: &std::path::Path,
) -> Result<(), Error> {
    let label = run_label(name);
    let config = config_label(config_path);
    let output = process::Command::new(binary)
        .arg("network")
        .arg("create")
        .arg("--label")
        .arg(label)
        .arg("--label")
        .arg(config)
        .arg(name)
        .output()
        .await
        .map_err(|source| Error::NetworkCreate { source })?;

    if !output.status.success() {
        let Some(code) = output.status.code() else {
            return Err(Error::NetworkCreateKilled);
        };
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        return Err(Error::NetworkCreateFailed { code, stderr });
    }

    Ok(())
}

pub async fn network_rm(binary: &str, name: &str) -> Result<bool, Error> {
    const MAX_ATTEMPTS: u8 = 10;
    const RETRY_DELAY: std::time::Duration = std::time::Duration::from_millis(500);

    let mut attempt = 0_u8;
    loop {
        let output = process::Command::new(binary)
            .arg("network")
            .arg("rm")
            .arg(name)
            .output()
            .await
            .map_err(|source| Error::NetworkRm { source })?;

        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();

        if output.status.success() {
            return Ok(true);
        }
        if stderr.contains("not found") {
            return Ok(false);
        }

        attempt += 1;
        if attempt < MAX_ATTEMPTS && stderr.contains("active endpoints") {
            tokio::time::sleep(RETRY_DELAY).await;
            continue;
        }

        return match output.status.code() {
            Some(code) => Err(Error::NetworkRmFailed { code, stderr }),
            None => Err(Error::NetworkRmKilled),
        };
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::ffi::OsStr;

    use crate::config;
    use crate::docker;
    use crate::docker_flags;

    #[test]
    fn explicit_image_reference_preserves_tag_case() {
        let image = "registry.example/app:ReleaseCandidate";
        assert_eq!(
            docker::image_tag("MixedCase-123", "build-main", Some(image)),
            image
        );
    }

    #[test]
    fn init_flag_is_opt_in_for_both_runtimes() {
        let env = BTreeMap::new();
        for binary in ["docker", "podman"] {
            for (field, flag) in [
                ("", None),
                ("run: {init: false}", Some("--init=false")),
                ("run: {init: true}", Some("--init=true")),
            ] {
                let yaml = format!("image: alpine:3.21\n{field}\n");
                let config: config::DockerConfig = match serde_yml::from_str(&yaml) {
                    Ok(config) => config,
                    Err(error) => panic!("failed to parse init config: {error}"),
                };
                let flags = docker_flags::args(&config.run, &env);
                let run = docker::RunConfig {
                    command: None,
                    container_name: "test-service",
                    config_path: std::path::Path::new("/tmp/config.yaml"),
                    env: &env,
                    image: "alpine:3.21",
                    flags: &flags,
                    network: "test-network",
                    network_alias: "service",
                };
                let command = docker::run_command(binary, &run);
                let args: Vec<_> = command.get_args().collect();
                let program_name = command.get_program();
                let program = std::iter::once(program_name);
                let arg_values = args.iter().copied();
                let invocation: Vec<_> = program.chain(arg_values).collect();
                let runtime = OsStr::new(binary);
                let subcommand = OsStr::new("run");
                assert!(
                    invocation
                        .windows(2)
                        .any(|pair| pair == [runtime, subcommand])
                );
                assert_eq!(
                    args.iter()
                        .find(|arg| arg.to_string_lossy().starts_with("--init"))
                        .copied(),
                    flag.map(OsStr::new)
                );
                if let Some(flag) = flag {
                    let init = args.iter().position(|arg| *arg == flag);
                    let image = args.iter().position(|arg| *arg == "alpine:3.21");
                    assert!(
                        init.zip(image)
                            .is_some_and(|(flag_pos, image_pos)| flag_pos < image_pos)
                    );
                }
            }
        }
    }
}
