use super::helpers::*;

#[test]
fn unknown_dependency() {
    let output = run_fixture("unknown_dependency.yaml", "run");
    assert_ne!(output.status.code(), Some(0_i32));
    assert_stdout_contains(&output, "unknown");
}

#[test]
fn circular_dependency() {
    let output = run_fixture("circular_dependency.yaml", "run");
    assert_ne!(output.status.code(), Some(0_i32));
    assert_stdout_contains(&output, "circular");
}

#[test]
fn no_processes() {
    let output = run_fixture("no_processes.yaml", "run");
    assert_ne!(output.status.code(), Some(0_i32));
    assert_stdout_contains(&output, "no processes");
}

#[test]
fn health_empty() {
    let output = run_fixture("validation_health_empty.yaml", "run");
    assert_ne!(output.status.code(), Some(0_i32));
    assert_stdout_contains(&output, "missing field `test`");
}

#[test]
fn legacy_health_key_rejected() {
    let output = run_fixture("validation_legacy_health.yaml", "run");
    assert_exit_code(&output, 1);
    assert_stdout_contains(&output, "unknown field `health`");
    assert_stdout_contains(&output, "`healthcheck`");
}

#[test]
fn legacy_healthcheck_probe_keys_rejected() {
    for (fixture, field) in [
        ("validation_legacy_health_command.yaml", "command"),
        ("validation_legacy_health_exec.yaml", "exec"),
    ] {
        let output = run_fixture(fixture, "run");
        let message = format!("unknown field `{field}`");
        assert_exit_code(&output, 1);
        assert_stdout_contains(&output, &message);
        assert_stdout_contains(&output, "`test`");
    }
}

#[test]
fn unknown_type() {
    let output = run_fixture("validation_unknown_type.yaml", "run");
    assert_ne!(output.status.code(), Some(0_i32));
    assert_stdout_contains(&output, "unknown variant");
}

#[test]
fn docker_no_image() {
    let output = run_fixture("validation_docker_no_image.yaml", "run");
    assert_ne!(output.status.code(), Some(0_i32));
    assert_stdout_contains(&output, "requires image or build");
}

#[test]
fn docker_reserved_flag() {
    let output = run_fixture("validation_docker_reserved_flag.yaml", "run");
    assert_exit_code(&output, 1);
    assert_stdout_contains(
        &output,
        "web: docker.run.detach: flag is managed by Compose",
    );
}

#[test]
fn legacy_exec_key_rejected() {
    let output = run_fixture("validation_legacy_exec.yaml", "run");
    assert_exit_code(&output, 1);
    assert_stdout_contains(&output, "unknown field `exec`");
    assert_stdout_contains(&output, "`command`");
    assert!(!String::from_utf8_lossy(&output.stdout).contains("legacy-manifest-started"));
}

#[test]
fn exec_no_command() {
    let output = run_fixture("validation_exec_no_command.yaml", "run");
    assert_ne!(output.status.code(), Some(0_i32));
    assert_stdout_contains(&output, "exec driver requires command");
}

#[test]
fn oneshot_health() {
    let output = run_fixture("validation_oneshot_health.yaml", "run");
    assert_ne!(output.status.code(), Some(0_i32));
    assert_stdout_contains(&output, "oneshot processes cannot have health checks");
}

#[test]
fn missing_file() {
    let bin = binary_path();
    let output = match std::process::Command::new(bin)
        .arg("run")
        .arg("--config")
        .arg("/tmp/nonexistent_compose_file_12345.yaml")
        .output()
    {
        Ok(output) => output,
        Err(err) => panic!("failed to execute binary: {err}"),
    };
    assert_ne!(output.status.code(), Some(0_i32));
    assert_stdout_contains(&output, "ERROR");
}

#[test]
fn health_empty_executable() {
    let output = run_fixture("validation_health_empty_command.yaml", "run");
    assert_exit_code(&output, 1);
    assert_stdout_contains(
        &output,
        "healthcheck.test must start with a non-empty executable name",
    );
}

#[test]
fn health_empty_test_list() {
    let output = run_fixture("validation_health_empty_exec.yaml", "run");
    assert_exit_code(&output, 1);
    assert_stdout_contains(
        &output,
        "healthcheck.test must start with a non-empty executable name",
    );
}

#[test]
fn health_zero_intervals_accepted() {
    let output = run_fixture("validation_health_zero_intervals.yaml", "run");
    assert_exit_code(&output, 0);
    assert_stdout_contains(&output, "healthy");
}

#[test]
fn env_file_line_without_equals() {
    let output = run_fixture("validation_env_file_no_equals.yaml", "run");
    assert_ne!(output.status.code(), Some(0_i32));
    assert_stdout_contains(&output, "malformed env file");
}

#[test]
fn env_file_nonexistent_path() {
    let output = run_fixture("validation_env_file_nonexistent.yaml", "run");
    assert_ne!(output.status.code(), Some(0_i32));
    assert_stdout_contains(&output, "failed to read");
}

#[test]
fn global_env_file_nonexistent() {
    let output = run_with_env_file(
        "run_exit_zero.yaml",
        "run",
        "/tmp/nonexistent_global_env_98765.env",
    );
    assert_ne!(output.status.code(), Some(0_i32));
    assert_stdout_contains(&output, "failed to read");
}

#[test]
fn unknown_yaml_field_rejected() {
    let output = run_fixture("validation_unknown_field.yaml", "run");
    assert_ne!(output.status.code(), Some(0_i32));
    assert_stdout_contains(&output, "unknown field");
}

#[test]
fn legacy_build_file_key_rejected() {
    let output = run_fixture("validation_legacy_build_file.yaml", "run");
    assert_exit_code(&output, 1);
    assert_stdout_contains(&output, "docker.build.file: flag is managed by Compose");
}

#[test]
fn legacy_build_arg_key_rejected() {
    let output = run_fixture("validation_legacy_build_arg.yaml", "run");
    assert_exit_code(&output, 1);
    assert_stdout_contains(
        &output,
        "docker.build: unknown field `build-arg`, expected `context`, `dockerfile`, `args`",
    );
    assert!(!String::from_utf8_lossy(&output.stdout).contains("[docker] creating network"));
}

#[test]
fn legacy_env_key_rejected() {
    let output = run_fixture("validation_legacy_env.yaml", "run");
    assert_exit_code(&output, 1);
    assert_stdout_contains(&output, "unknown field `env`");
    assert_stdout_contains(&output, "`environment`");
    assert!(!String::from_utf8_lossy(&output.stdout).contains("legacy-manifest-started"));
}

#[test]
fn legacy_processes_key_rejected() {
    let output = run_fixture("validation_legacy_processes.yaml", "run");
    assert_exit_code(&output, 1);
    assert_stdout_contains(&output, "unknown field `processes`");
    assert_stdout_contains(&output, "`services`");
    assert!(!String::from_utf8_lossy(&output.stdout).contains("legacy-manifest-started"));
}

#[test]
fn last_process_oneshot() {
    let output = run_fixture("validation_last_oneshot.yaml", "run");
    assert_ne!(output.status.code(), Some(0_i32));
    assert_stdout_contains(&output, "oneshot");
    assert_stdout_contains(&output, "run mode requires a service");
}

#[test]
fn reserved_run_labels_fail_before_runtime_calls() {
    use std::os::unix::fs::PermissionsExt as _;

    let dir = std::env::temp_dir().join(format!("compose-label-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("create test directory");
    let runtime = dir.join("docker");
    std::fs::write(&runtime, "#!/bin/sh\necho called > \"$MARKER\"\nexit 1\n")
        .expect("write runtime");
    let permissions = std::fs::Permissions::from_mode(0o755);
    std::fs::set_permissions(&runtime, permissions).expect("make runtime executable");
    let marker = dir.join("called");
    for (index, label) in [
        "label: compose.run=other",
        "label: [user=value, compose.config=other]",
        "label: {compose.run: other}",
        "label: ${LABEL}",
    ]
    .iter()
    .enumerate()
    {
        let config = dir.join(format!("{index}.yaml"));
        let yaml = format!(
            "services:\n  app:\n    environment:\n      LABEL: compose.config=other\n    docker:\n      image: example\n      run:\n        {label}\n"
        );
        std::fs::write(&config, yaml).expect("write config");
        let binary = binary_path();
        let output = std::process::Command::new(binary)
            .args(["up", "--config"])
            .arg(config)
            .env("PATH", &dir)
            .env("MARKER", &marker)
            .output()
            .expect("run compose");
        assert_exit_code(&output, 1);
        assert_stdout_contains(&output, "managed by Compose");
        assert!(!marker.exists(), "runtime was called for {label}");
    }
    let config = dir.join("allowed.yaml");
    std::fs::write(&config, "services:\n  app:\n    docker:\n      image: example\n      run:\n        label: {user: value}\n").expect("write config");
    let binary = binary_path();
    let output = std::process::Command::new(binary)
        .args(["up", "--config"])
        .arg(config)
        .env("PATH", &dir)
        .env("MARKER", &marker)
        .output()
        .expect("run compose");
    assert_exit_code(&output, 1);
    assert!(marker.exists(), "normal labels should reach the runtime");
    std::fs::remove_dir_all(dir).expect("remove test directory");
}

#[test]
fn legacy_shell_key_rejected() {
    let output = run_fixture("validation_legacy_shell.yaml", "run");
    assert_exit_code(&output, 1);
    assert_stdout_contains(&output, "unknown field `shell`");
    assert_stdout_contains(&output, "`services`");
    assert!(!String::from_utf8_lossy(&output.stdout).contains("legacy-manifest-started"));
}
