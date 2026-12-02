mod actor;
mod build_actor;
mod cli;
mod commands;
mod config;
mod docker;
mod docker_actor;
mod docker_flags;
mod docker_infra;
mod env;
mod exec_shutdown;
mod formatter;
mod health;
mod lifecycle;
mod list_runs;
mod message;
mod parent_death;
mod process;
mod run_identity;
mod run_lock;
mod shutdown;
mod startup;
mod supervisor;
mod utils;

use std::io::Write as _;
use std::process::ExitCode;

use clap::Parser as _;
use tokio::sync::mpsc;

use crate::cli::Cli;

#[tokio::main]
async fn main() -> ExitCode {
    if let Err(err) = color_eyre::install() {
        eprintln!("failed to install color_eyre: {err}");
        return ExitCode::from(1);
    }

    let cli = Cli::parse();

    let command = match cli.command {
        #[cfg(target_os = "linux")]
        cli::Command::ParentDeath(args) => {
            let err = parent_death::exec(args.parent, &args.command);
            eprintln!("{err}");
            return ExitCode::from(1);
        }
        cli::Command::Ls(args) => {
            match list_runs::run(&args.runtime).await {
                Ok(output) => print!("{output}"),
                Err(error) => {
                    eprintln!("{error}");
                    return ExitCode::FAILURE;
                }
            }
            return ExitCode::SUCCESS;
        }
        cli::Command::Version => {
            let output = commands::version::run();
            print!("{}", output.text);
            if output.success {
                return ExitCode::SUCCESS;
            }
            return ExitCode::FAILURE;
        }
        cli::Command::Process(command) => command,
    };

    let config_path = cli::config_path(&command);
    let config = match config::load(config_path) {
        Ok(config) => config,
        Err(err) => {
            println!("{}", formatter::render_error_msg(&err.to_string()));
            return ExitCode::from(1);
        }
    };

    let (log_tx, mut log_rx) = mpsc::unbounded_channel();

    let global_env_file = cli::env_file_path(&command).cloned();
    let identity = match run_identity::resolve(config_path) {
        Ok(identity) => identity,
        Err(err) => {
            println!("{}", formatter::render_error_msg(&err.to_string()));
            return ExitCode::from(1);
        }
    };
    let lock = match run_lock::acquire(&identity) {
        Ok(lock) => lock,
        Err(err) => {
            println!("{}", formatter::render_error_msg(&err.to_string()));
            return ExitCode::from(1);
        }
    };
    let supervisor_future = supervisor::run(config, command, global_env_file, identity, log_tx);
    let supervisor = tokio::spawn(supervisor_future);

    let forwarded = forward_logs(&mut log_rx).await;
    let outcome = supervisor.await;
    drop(lock);
    let (code, summary) = summarize(outcome);
    let summary_line = summary.as_deref();
    let written = forwarded.and_then(|()| write_summary(summary_line));
    match written {
        Ok(()) => code,
        Err(err) => report_output_failure(&err),
    }
}

async fn forward_logs(log_rx: &mut mpsc::UnboundedReceiver<String>) -> std::io::Result<()> {
    let mut written = Ok(());
    while let Some(line) = log_rx.recv().await {
        written = written.and_then(|()| write_line(&line));
    }
    written
}

fn summarize(
    outcome: Result<Result<message::ExitResult, supervisor::Error>, tokio::task::JoinError>,
) -> (ExitCode, Option<String>) {
    match outcome {
        Ok(Ok(result)) => {
            let summary = render_result(&result);
            (ExitCode::from(result.code), summary)
        }
        Ok(Err(err)) => {
            let reason = err.to_string();
            let summary = formatter::render_error_msg(&reason);
            (ExitCode::from(1), Some(summary))
        }
        Err(join_err) => {
            let reason = format!("supervisor panicked: {join_err}");
            let summary = formatter::render_error_msg(&reason);
            (ExitCode::from(1), Some(summary))
        }
    }
}

fn render_result(result: &message::ExitResult) -> Option<String> {
    match (result.code, &result.failed_name) {
        (0, _) => {
            let ok = formatter::render_ok();
            Some(ok)
        }
        (_, Some(name)) => {
            let error = formatter::render_error(name);
            Some(error)
        }
        (_, None) => None,
    }
}

fn write_summary(summary: Option<&str>) -> std::io::Result<()> {
    match summary {
        Some(line) => write_line(line),
        None => Ok(()),
    }
}

fn write_line(line: &str) -> std::io::Result<()> {
    writeln!(std::io::stdout(), "{line}")
}

fn report_output_failure(err: &std::io::Error) -> ExitCode {
    if let Err(_stderr_err) = writeln!(std::io::stderr(), "failed to write output: {err}") {}
    ExitCode::from(1)
}
