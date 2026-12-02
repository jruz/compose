use super::helpers::*;

fn version_output(argument: &str) -> std::process::Output {
    let binary = binary_path();
    let directory = std::env::temp_dir();
    let output = match std::process::Command::new(binary)
        .arg(argument)
        .current_dir(directory)
        .output()
    {
        Ok(output) => output,
        Err(err) => panic!("failed to execute binary: {err}"),
    };
    assert_eq!(output.status.code(), Some(0_i32));
    assert_eq!(output.stderr, b"");
    output
}

#[test]
fn dynamic_label_uses_one_sops_snapshot() {
    let script = fixture_path("phase3-snapshot.sh");
    let binary = binary_path();
    let output = std::process::Command::new("sh")
        .arg(script)
        .arg(binary)
        .output()
        .expect("run snapshot fixture");
    assert_exit_code(&output, 0);
}

#[test]
fn container_env_file_can_be_created_by_dependency() {
    let script = fixture_path("phase3-env.sh");
    let binary = binary_path();
    let output = std::process::Command::new("sh")
        .arg(script)
        .arg(binary)
        .output()
        .expect("run environment fixture");
    assert_exit_code(&output, 0);
}

#[test]
fn ls_lists_live_and_stopped_podman_runs() {
    if std::env::var_os("COMPOSE_TEST_PODMAN").is_none() {
        return;
    }
    let script = fixture_path("phase3-list.sh");
    let binary = binary_path();
    let output = std::process::Command::new("sh")
        .arg(script)
        .arg("podman")
        .arg(binary)
        .output()
        .expect("run listing fixture");
    assert_exit_code(&output, 0);
}

#[test]
fn ls_lists_live_and_stopped_docker_runs() {
    let script = fixture_path("phase3-list.sh");
    let binary = binary_path();
    let output = std::process::Command::new("sh")
        .arg(script)
        .arg("docker")
        .arg(binary)
        .output()
        .expect("run listing fixture");
    assert_exit_code(&output, 0);
}

#[test]
fn ls_groups_stopped_containers_and_networks_without_creating_locks() {
    use std::os::unix::fs::PermissionsExt as _;

    let dir = std::env::temp_dir().join(format!("compose-ls-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("create test directory");
    let runtime = dir.join("docker");
    let script = r#"#!/bin/sh
case "$1 $2" in
  "ps --all") printf '%s\n' '["stopped","ls-test-no-lock-98765432","/removed/config.yaml"]' '["malicious","bad\nrun: forged\u001b","/removed\n  lock: locked"]' ;;
  "network ls") printf '%s\n' '["network","ls-legacy-no-lock-98765432",""]' '["malicious-network","bad\nrun: forged\u001b","/removed\n  lock: locked"]' ;;
  *) exit 1 ;;
esac
"#;
    std::fs::write(&runtime, script).expect("write runtime");
    let permissions = std::fs::Permissions::from_mode(0o755);
    std::fs::set_permissions(&runtime, permissions).expect("make runtime executable");
    let lock = std::path::Path::new("/tmp/compose-ls-test-no-lock-98765432.lock");
    assert!(!lock.exists());
    let binary = binary_path();
    let output = std::process::Command::new(binary)
        .arg("ls")
        .env("PATH", &dir)
        .current_dir(&dir)
        .output()
        .expect("run compose");
    assert_exit_code(&output, 0);
    assert_stdout_contains(&output, "run: ls-test-no-lock-98765432");
    assert_stdout_contains(&output, "config: /removed/config.yaml");
    assert_stdout_contains(&output, "container: stopped");
    assert_stdout_contains(&output, "run: ls-legacy-no-lock-98765432");
    assert_stdout_contains(&output, "config: unknown");
    assert_stdout_contains(&output, "network: network");
    assert_stdout_contains(&output, r"run: bad\nrun: forged\u{1b}");
    assert_stdout_contains(&output, r"config: /removed\n  lock: locked");
    let stdout = stdout_of(&output);
    assert_eq!(
        stdout
            .lines()
            .filter(|line| line.starts_with("run: "))
            .count(),
        3
    );
    assert!(!stdout.contains('\u{1b}'));
    assert!(stdout.contains("container: malicious\n  network: malicious-network"));
    assert!(!lock.exists());
    std::fs::remove_dir_all(dir).expect("remove test directory");
}

#[test]
fn version_subcommand_matches_flag_without_config() {
    let flag = version_output("--version");
    let subcommand = version_output("version");
    assert_eq!(subcommand.stdout, flag.stdout);
}

#[test]
fn short_version_flag_matches_long_flag() {
    let long = version_output("--version");
    let short = version_output("-V");
    assert_eq!(short.stdout, long.stdout);
}

#[test]
fn version_flag() {
    let output = version_output("--version");
    let stdout = String::from_utf8_lossy(&output.stdout).to_string();

    let Some(version_line) = stdout.lines().find(|line| line.contains("version: ")) else {
        panic!("missing version line in stdout: {stdout}")
    };
    let Some(version) = version_line.split("version: ").nth(1) else {
        panic!("missing version value in line: {version_line}")
    };
    assert!(!version.trim().is_empty(), "version should not be empty");

    let Some(build_time_line) = stdout.lines().find(|line| line.starts_with("build-time: ")) else {
        panic!("missing build-time line in stdout: {stdout}")
    };
    let Some(build_time) = build_time_line.strip_prefix("build-time: ") else {
        panic!("missing build-time value in line: {build_time_line}")
    };
    assert!(
        build_time.contains("UTC"),
        "build-time should contain UTC, got: {build_time}"
    );

    let Some(revision_line) = stdout.lines().find(|line| line.starts_with("revision: ")) else {
        panic!("missing revision line in stdout: {stdout}")
    };
    let Some(revision) = revision_line.strip_prefix("revision: ") else {
        panic!("missing revision value in line: {revision_line}")
    };
    assert!(!revision.trim().is_empty(), "revision should not be empty");
}
