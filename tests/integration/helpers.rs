use std::path::PathBuf;
use std::process::Output;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(
        "expected successful HTTP response {expected:?}, got {status}\nstdout: {stdout}\nstderr: {stderr}"
    )]
    HttpResponse {
        expected: String,
        status: std::process::ExitStatus,
        stdout: String,
        stderr: String,
    },
    #[error(transparent)]
    Io(#[from] std::io::Error),
}

pub struct InterruptedOutput {
    pub pid: i32,
    pub status: std::process::ExitStatus,
    pub stderr: String,
    pub stdout: String,
}

pub fn binary_path() -> PathBuf {
    env!("CARGO_BIN_EXE_compose").into()
}

pub fn fixture_path(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
        .join(name)
}

pub fn run_fixture(fixture: &str, subcommand: &str) -> Output {
    let bin = binary_path();
    let config = fixture_path(fixture);
    match std::process::Command::new(bin)
        .arg(subcommand)
        .arg("--config")
        .arg(config)
        .output()
    {
        Ok(output) => output,
        Err(err) => panic!("failed to execute binary: {err}"),
    }
}

pub fn run_fixture_with_temporary_marker(fixture: &str, subcommand: &str) -> Output {
    let bin = binary_path();
    let config = fixture_path(fixture);
    let script = format!(
        "set -eu\nCOMPOSE_TEST_DIR=$(mktemp -d)\ntrap 'rm -r \"$COMPOSE_TEST_DIR\"' EXIT\nCOMPOSE_TEST_MARKER=\"$COMPOSE_TEST_DIR/ready\" {bin} {subcommand} --config {config}",
        bin = bin.display(),
        config = config.display(),
    );
    run_shell_script(&script)
}

pub fn run_with_env_file(fixture: &str, subcommand: &str, env_file: &str) -> Output {
    let bin = binary_path();
    let config = fixture_path(fixture);
    let env = fixture_path(env_file);
    match std::process::Command::new(bin)
        .arg(subcommand)
        .arg("--config")
        .arg(config)
        .arg("--env-file")
        .arg(env)
        .output()
    {
        Ok(output) => output,
        Err(err) => panic!("failed to execute binary: {err}"),
    }
}

pub fn run_docker_fixture(fixture_dir: &str, subcommand: &str) -> Output {
    let dir = fixture_path(fixture_dir);
    let bin = binary_path();
    match std::process::Command::new(bin)
        .arg(subcommand)
        .arg("--config")
        .arg("compose.yaml")
        .current_dir(&dir)
        .output()
    {
        Ok(output) => output,
        Err(err) => panic!("failed to execute binary: {err}"),
    }
}

pub fn run_docker_http_fixture(
    fixture_dir: &str,
    port: u16,
    env_vars: &[(&str, &str)],
) -> Result<Output, Error> {
    let dir = fixture_path(fixture_dir);
    let bin = binary_path();
    let script = format!(
        "curl --version >&2 || exit $?\n{bin} up --config compose.yaml >&2 &\nPID=$!\ntrap 'kill -INT \"$PID\"; wait \"$PID\"' EXIT\ncurl --fail --silent --show-error --retry 30 --retry-connrefused --retry-delay 1 --retry-max-time 30 --max-time 2 http://localhost:{port}/",
        bin = bin.display(),
    );
    let env = env_vars.iter().copied();
    let output = std::process::Command::new("sh")
        .arg("-c")
        .arg(script)
        .current_dir(dir)
        .envs(env)
        .output()?;
    Ok(output)
}

pub fn check_http_response(output: &Output, expected: &str) -> Result<(), Error> {
    let stdout = stdout_of(output);
    if !output.status.success() || stdout.trim() != expected {
        return Err(Error::HttpResponse {
            expected: expected.to_string(),
            status: output.status,
            stdout,
            stderr: stderr_of(output),
        });
    }
    Ok(())
}

pub fn interrupt_docker_fixture_after_container_starts(
    fixture_dir: &str,
    subcommand: &str,
    process_name: &str,
) -> InterruptedOutput {
    let readiness = format!(
        "docker container inspect \"{fixture_dir}-$COMPOSE_PID-{process_name}\" >/dev/null 2>&1"
    );
    interrupt_docker_fixture(fixture_dir, subcommand, &readiness)
}

pub fn interrupt_docker_fixture_after_healthy(
    fixture_dir: &str,
    subcommand: &str,
    process_name: &str,
) -> InterruptedOutput {
    let readiness = format!(
        "rg --no-config --fixed-strings --line-regexp --quiet \"[{process_name}] healthy\" \"$COMPOSE_CAPTURE\""
    );
    interrupt_docker_fixture(fixture_dir, subcommand, &readiness)
}

fn interrupt_docker_fixture(
    fixture_dir: &str,
    subcommand: &str,
    readiness: &str,
) -> InterruptedOutput {
    let dir = fixture_path(fixture_dir);
    let config = dir.join("compose.yaml");
    let bin = binary_path();
    let command = format!(
        "exec {bin} {subcommand} --config {config}",
        bin = bin.display(),
        config = config.display(),
    );
    let script = build_interrupt_script(&command, readiness, ":", 60);
    let dir_path = dir.as_path();
    let current_dir = Some(dir_path);
    run_interrupt_script(&script, current_dir)
}

pub fn interrupt_docker_fixture_after_stdout_closes(
    fixture_dir: &str,
    process_name: &str,
) -> InterruptedOutput {
    let dir = fixture_path(fixture_dir);
    let config = dir.join("compose.yaml");
    let bin = binary_path();
    let support = include_str!("../support/interrupt.sh");
    let script = format!(
        r#"{support}
COMPOSE_STDOUT="$COMPOSE_TEST_DIR/stdout"
mkfifo "$COMPOSE_STDOUT" || exit $?
rg --no-config --fixed-strings --line-regexp --max-count 1 "[{process_name}] healthy" <"$COMPOSE_STDOUT" >/dev/null &
READER_PID=$!
"{bin}" up --config "{config}" >"$COMPOSE_STDOUT" 2>"$COMPOSE_CAPTURE" &
COMPOSE_PID=$!
echo compose-pid=$COMPOSE_PID
trap cleanup_interrupt EXIT
trap 'exit 124' TERM
wait "$READER_PID" || exit $?
kill -INT "$COMPOSE_PID"
wait "$COMPOSE_PID"
exit $?
"#,
        bin = bin.display(),
        config = config.display(),
    );
    let dir_path = dir.as_path();
    let current_dir = Some(dir_path);
    run_interrupt_script(&script, current_dir)
}

pub fn kill_docker_fixture_after_healthy(
    fixture_dir: &str,
    process_name: &str,
) -> InterruptedOutput {
    let dir = fixture_path(fixture_dir);
    let config = dir.join("compose.yaml");
    let bin = binary_path();
    let support = include_str!("../support/interrupt.sh");
    let script = format!(
        r#"{support}
COMPOSE_STARTUP_TIMEOUT=60
"{bin}" up --config "{config}" >"$COMPOSE_CAPTURE" 2>&1 &
COMPOSE_PID=$!
echo compose-pid=$COMPOSE_PID
trap cleanup_interrupt EXIT
trap 'exit 124' TERM
wait_for_startup 'rg --no-config --fixed-strings --line-regexp --quiet "[{process_name}] healthy" "$COMPOSE_CAPTURE"' || exit $?
kill -KILL "$COMPOSE_PID"
wait "$COMPOSE_PID"
CONTAINER="{fixture_dir}-$COMPOSE_PID-{process_name}"
DEADLINE=$(( $(date +%s) + 20 ))
while docker container inspect "$CONTAINER" >/dev/null 2>&1; do
    if test "$(date +%s)" -ge "$DEADLINE"; then
        echo container-survived
        exit 0
    fi
    sleep 0.1
done
echo container-removed
exit 0
"#,
        bin = bin.display(),
        config = config.display(),
    );
    let dir_path = dir.as_path();
    let current_dir = Some(dir_path);
    run_interrupt_script(&script, current_dir)
}

pub fn scan_command_lines_after_healthy(
    fixture_dir: &str,
    process_name: &str,
    needle_parts: [&str; 2],
) -> InterruptedOutput {
    let readiness = format!(
        "rg --no-config --fixed-strings --line-regexp --quiet \"[{process_name}] healthy\" \"$COMPOSE_CAPTURE\""
    );
    let [head, tail] = needle_parts;
    let after_ready = format!(
        r#"printf '%s%s\n' '{head}' '{tail}' > "$COMPOSE_TEST_DIR/needle"
for CMDLINE in /proc/[0-9]*/cmdline; do
    tr '\0' ' ' < "$CMDLINE" 2>/dev/null
    echo
done > "$COMPOSE_TEST_DIR/cmdlines"
if rg --no-config --fixed-strings --quiet --file "$COMPOSE_TEST_DIR/needle" "$COMPOSE_TEST_DIR/cmdlines"; then
    echo secret-in-cmdline
else
    echo secret-hidden
fi"#
    );
    let dir = fixture_path(fixture_dir);
    let config = dir.join("compose.yaml");
    let bin = binary_path();
    let command = format!(
        "exec {bin} up --config {config}",
        bin = bin.display(),
        config = config.display(),
    );
    let script = build_interrupt_script(&command, &readiness, &after_ready, 60);
    let dir_path = dir.as_path();
    let current_dir = Some(dir_path);
    run_interrupt_script(&script, current_dir)
}

pub fn interrupt_fixture_after_process_starts(
    fixture: &str,
    subcommand: &str,
) -> InterruptedOutput {
    let config = fixture_path(fixture);
    let bin = binary_path();
    let command = format!(
        "COMPOSE_TEST_MARKER=\"$COMPOSE_MARKER\" exec {bin} {subcommand} --config {config}",
        bin = bin.display(),
        config = config.display(),
    );
    let readiness = "test -s \"$COMPOSE_MARKER\"";
    let after_ready =
        "COMPOSE_SERVICE_PID=$(cat \"$COMPOSE_MARKER\")\necho service-pid=$COMPOSE_SERVICE_PID";
    let script = build_interrupt_script(&command, readiness, after_ready, 60);
    run_interrupt_script(&script, None)
}

pub fn signal_shutdown_fixture(fixture: &str, signal: &str) -> InterruptedOutput {
    let action = format!("kill -{signal} \"$COMPOSE_PID\"");
    shutdown_fixture(fixture, "up", &action, "")
}

pub fn shutdown_fixture(
    fixture: &str,
    subcommand: &str,
    action: &str,
    extra_config: &str,
) -> InterruptedOutput {
    let config = fixture_path(fixture);
    let bin = binary_path();
    let support = include_str!("../support/interrupt.sh");
    let script = format!(
        r#"{support}
export COMPOSE_TEST_DIR
COMPOSE_STARTUP_TIMEOUT=10
cp "{config}" "$COMPOSE_TEST_DIR/compose.yaml" || exit $?
cat >> "$COMPOSE_TEST_DIR/compose.yaml" <<'COMPOSE_CONFIG'
{extra_config}
COMPOSE_CONFIG
"{bin}" {subcommand} --config "$COMPOSE_TEST_DIR/compose.yaml" >"$COMPOSE_CAPTURE" 2>&1 &
COMPOSE_PID=$!
echo compose-pid=$COMPOSE_PID
trap cleanup_interrupt EXIT
trap 'exit 124' TERM
wait_for_startup 'test -s "$COMPOSE_TEST_DIR/ready"' || exit $?
{action}
wait "$COMPOSE_PID"
STATUS=$?
if test -f "$COMPOSE_TEST_DIR/stopped"; then
    echo marker-at-compose-exit=present
else
    echo marker-at-compose-exit=absent
fi
DEADLINE=$(( $(date +%s) + 5 ))
until test -f "$COMPOSE_TEST_DIR/stopped"; do
    if test "$(date +%s)" -ge "$DEADLINE"; then
        read -r SERVICE_PID < "$COMPOSE_TEST_DIR/ready"
        kill -KILL "$SERVICE_PID" || exit $?
        exit 124
    fi
    sleep 0.01
done
echo marker-eventually=present
exit "$STATUS"
"#,
        bin = bin.display(),
        config = config.display(),
    );
    run_interrupt_script(&script, None)
}

pub fn docker_runtime_shutdown_fixture(runtime_script: &str) -> InterruptedOutput {
    let dir = fixture_path("docker_stop_timeout");
    let bin = binary_path();
    let support = include_str!("../support/interrupt.sh");
    let script = format!(
        r#"{support}
COMPOSE_REAL_DOCKER=$(command -v docker) || exit $?
export COMPOSE_REAL_DOCKER
mkdir "$COMPOSE_TEST_DIR/bin" || exit $?
cat > "$COMPOSE_TEST_DIR/bin/docker" <<'DOCKER_SCRIPT'
#!/bin/sh
{runtime_script}
DOCKER_SCRIPT
chmod +x "$COMPOSE_TEST_DIR/bin/docker" || exit $?
export PATH="$COMPOSE_TEST_DIR/bin:$PATH"
cd "{dir}" || exit $?
"{bin}" run --config compose.yaml >"$COMPOSE_CAPTURE" 2>&1 &
COMPOSE_PID=$!
echo compose-pid=$COMPOSE_PID
trap cleanup_interrupt EXIT
trap 'exit 124' TERM
wait "$COMPOSE_PID"
exit $?
"#,
        bin = bin.display(),
        dir = dir.display(),
    );
    run_interrupt_script(&script, None)
}

pub fn escalation_shutdown_fixture() -> InterruptedOutput {
    let config = fixture_path("exec_ignores_term.yaml");
    let bin = binary_path();
    let support = include_str!("../support/interrupt.sh");
    let script = format!(
        r#"{support}
export COMPOSE_TEST_DIR
COMPOSE_STARTUP_TIMEOUT=10
"{bin}" up --config "{config}" >"$COMPOSE_CAPTURE" 2>&1 &
COMPOSE_PID=$!
echo compose-pid=$COMPOSE_PID
trap cleanup_interrupt EXIT
trap 'exit 124' TERM
wait_for_startup 'test -s "$COMPOSE_TEST_DIR/ready"' || exit $?
read -r SERVICE_PID < "$COMPOSE_TEST_DIR/ready"
START=$(date +%s)
kill -INT "$COMPOSE_PID"
wait "$COMPOSE_PID"
STATUS=$?
ELAPSED=$(( $(date +%s) - START ))
echo shutdown-seconds=$ELAPSED
if test "$ELAPSED" -gt 6; then exit 124; fi
if test -f "/proc/$SERVICE_PID/stat"; then
    read -r PID COMM STATE REST < "/proc/$SERVICE_PID/stat"
    if test "$STATE" != Z; then
        kill -KILL "$SERVICE_PID" || exit $?
        echo descendant-survived
        exit 1
    fi
fi
echo descendant-stopped
exit "$STATUS"
"#,
        bin = bin.display(),
        config = config.display(),
    );
    run_interrupt_script(&script, None)
}

pub fn build_interrupt_script(
    command: &str,
    readiness: &str,
    after_ready: &str,
    timeout_secs: u32,
) -> String {
    let support = include_str!("../support/interrupt.sh");
    format!(
        "{support}\nCOMPOSE_STARTUP_TIMEOUT={timeout_secs}\nCOMPOSE_MARKER=\"$COMPOSE_TEST_DIR/ready\"\n{command} >\"$COMPOSE_CAPTURE\" 2>&1 &\nCOMPOSE_PID=$!\necho compose-pid=$COMPOSE_PID\ntrap cleanup_interrupt EXIT\ntrap 'exit 124' TERM\nwait_for_startup '{readiness}' || exit $?\n{after_ready}\nkill -INT \"$COMPOSE_PID\"\nwait \"$COMPOSE_PID\"\nexit $?"
    )
}

fn run_interrupt_script(script: &str, current_dir: Option<&std::path::Path>) -> InterruptedOutput {
    let mut command = std::process::Command::new("timeout");
    command
        .args(["--signal=TERM", "--kill-after=15s", "90s", "sh", "-c"])
        .arg(script);
    if let Some(dir) = current_dir {
        command.current_dir(dir);
    }
    let output = match command.output() {
        Ok(output) => output,
        Err(err) => panic!("failed to execute binary: {err}"),
    };
    let stdout = stdout_of(&output);
    let stderr = stderr_of(&output);
    let pid = stdout
        .lines()
        .find(|line| line.starts_with("compose-pid="))
        .and_then(|line| line.split_once('=').map(|(_, pid)| pid));
    let Some(pid) = pid else {
        panic!("compose PID missing from stdout: {stdout}\nstderr: {stderr}");
    };
    let pid = match pid.parse::<i32>() {
        Ok(pid) => pid,
        Err(err) => panic!("invalid compose PID {pid:?}: {err}"),
    };
    InterruptedOutput {
        pid,
        status: output.status,
        stderr,
        stdout,
    }
}

pub fn run_fixture_with_host_env(
    fixture: &str,
    subcommand: &str,
    env_vars: &[(&str, &str)],
) -> Output {
    let bin = binary_path();
    let config = fixture_path(fixture);
    let mut cmd = std::process::Command::new(bin);
    cmd.arg(subcommand).arg("--config").arg(config);
    for (key, value) in env_vars {
        cmd.env(key, value);
    }
    match cmd.output() {
        Ok(output) => output,
        Err(err) => panic!("failed to execute binary: {err}"),
    }
}

pub fn run_docker_fixture_with_host_env(
    fixture_dir: &str,
    subcommand: &str,
    env_vars: &[(&str, &str)],
) -> Output {
    let dir = fixture_path(fixture_dir);
    let bin = binary_path();
    let mut cmd = std::process::Command::new(bin);
    cmd.arg(subcommand)
        .arg("--config")
        .arg("compose.yaml")
        .current_dir(&dir);
    for (key, value) in env_vars {
        cmd.env(key, value);
    }
    match cmd.output() {
        Ok(output) => output,
        Err(err) => panic!("failed to execute binary: {err}"),
    }
}

pub fn run_shell_script(script: &str) -> Output {
    match std::process::Command::new("sh")
        .arg("-c")
        .arg(script)
        .output()
    {
        Ok(output) => output,
        Err(err) => panic!("failed to run shell script: {err}"),
    }
}

pub fn stdout_of(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).to_string()
}

pub fn stderr_of(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).to_string()
}

pub fn assert_stdout_contains(output: &Output, needle: &str) {
    let stdout = stdout_of(output);
    assert!(
        stdout.contains(needle),
        "expected {needle:?} in stdout\nstdout: {stdout}\nstderr: {}",
        stderr_of(output)
    );
}

pub fn assert_stdout_order(output: &Output, items: &[&str]) {
    let stdout = stdout_of(output);
    let mut prev_pos = 0;
    let mut prev_item = "";
    for item in items {
        let Some(pos) = stdout.find(item) else {
            panic!("stdout-order: {item:?} not found in stdout\nstdout: {stdout}")
        };
        assert!(
            prev_item.is_empty() || pos > prev_pos,
            "stdout-order: {item:?} appeared before {prev_item:?}\nstdout: {stdout}"
        );
        prev_pos = pos;
        prev_item = item;
    }
}

pub fn assert_exit_code(output: &Output, expected: i32) {
    let stdout = stdout_of(output);
    assert_eq!(
        output.status.code(),
        Some(expected),
        "expected exit code {expected}\nstdout: {stdout}\nstderr: {}",
        stderr_of(output)
    );
}
