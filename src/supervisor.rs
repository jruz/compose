use std::collections::BTreeMap;
use std::path::PathBuf;

use tokio::sync::mpsc;

use crate::cli;
use crate::config;
use crate::docker_flags;
use crate::docker_infra;
use crate::env;
use crate::formatter;
use crate::lifecycle;
use crate::message;
use crate::shutdown;
use crate::startup;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("actor shutdown failed: {failures}")]
    ActorShutdown { failures: String },

    #[error(transparent)]
    Config(#[from] config::Error),

    #[error(transparent)]
    DockerFlags(#[from] docker_flags::Error),

    #[error(transparent)]
    DockerInfra(#[from] docker_infra::Error),

    #[error(transparent)]
    Env(#[from] env::Error),

    #[error(transparent)]
    Formatter(#[from] formatter::Error),

    #[error(transparent)]
    Lifecycle(#[from] lifecycle::Error),

    #[error("process {name} not found")]
    ProcessNotFound { name: String },

    #[error("workflow failed: {operation}; actor shutdown failed: {shutdown}")]
    RunAndShutdown {
        operation: Box<Self>,
        shutdown: Box<Self>,
    },

    #[error(transparent)]
    Startup(#[from] startup::Error),
}

struct RunContext<'cfg, 'run> {
    channels: &'run startup::Channels<'cfg>,
    config: &'cfg config::Config,
    config_path: &'run std::path::Path,
    display_tx: &'run mpsc::UnboundedSender<message::DisplayMsg>,
    global_env: &'run env::Global,
    network: Option<&'run str>,
    start_order: &'run [String],
}

struct RunState<'run> {
    actors: &'run mut Vec<message::ActorHandle>,
    event_rx: &'run mut mpsc::UnboundedReceiver<message::ActorExited>,
    signals: &'run mut lifecycle::Signals,
}

pub async fn run(
    config: config::Config,
    mode: cli::ProcessCommand,
    global_env_file: Option<PathBuf>,
    identity: crate::run_identity::RunIdentity,
    log_tx: mpsc::UnboundedSender<String>,
) -> Result<message::ExitResult, Error> {
    let has_docker = config.services.values().any(|proc| proc.docker.is_some());
    let binary = config::runtime_binary(&config.runtime);
    let names = display_names(&config, has_docker, binary);

    let (event_tx, mut event_rx) = mpsc::unbounded_channel();
    let (display_tx, display_rx) = mpsc::unbounded_channel();
    let formatter_handle = formatter::spawn_task(&names, display_rx, log_tx)?;

    let start_order = startup::resolve_start_order(&config);
    let shutdown = resolve_shutdown(&mode, &start_order)?;
    check_main_not_oneshot(&shutdown, &config)?;
    let cli_path = global_env_file.as_deref();
    let global_env = env::load_global(&config, cli_path).await?;
    let mut container_env = BTreeMap::new();
    for (name, service) in &config.services {
        if let Some(docker) = &service.docker {
            let empty_env = BTreeMap::new();
            docker_flags::validate_run_labels(&docker.run, &empty_env)?;
            if docker_flags::label_key_needs_env(&docker.run) {
                let runtime = env::resolve_runtime(&global_env, service).await?;
                docker_flags::validate_run_labels(&docker.run, &runtime.vars)?;
                let service_name = name.clone();
                container_env.insert(service_name, runtime);
            }
        }
    }
    let mut signals = lifecycle::register_signals()?;
    let network_name = has_docker.then_some(identity.name);

    let channels = startup::Channels {
        binary,
        config_path: &identity.config,
        container_env: &container_env,
        display: display_tx.clone(),
        events: event_tx.clone(),
    };
    let network_ref = network_name.as_deref();
    let mut actors = Vec::new();
    let context = RunContext {
        channels: &channels,
        config: &config,
        display_tx: &display_tx,
        global_env: &global_env,
        network: network_ref,
        start_order: &start_order,
        config_path: &identity.config,
    };
    let state = RunState {
        actors: &mut actors,
        event_rx: &mut event_rx,
        signals: &mut signals,
    };
    let result = run_until_shutdown(context, state, event_tx, shutdown).await;

    shutdown::kill_all(&actors);
    let shutdown_result = await_actor_shutdown(actors).await;
    if let Some(net) = &network_name {
        docker_infra::cleanup(binary, &config, &start_order, net, &display_tx).await;
    }
    drop(channels);
    drop(display_tx);
    let formatter_result = formatter_handle.await;
    drop(formatter_result);
    match (result, shutdown_result) {
        (Ok(result), Ok(())) => Ok(result),
        (Err(error), Ok(())) | (Ok(_), Err(error)) => Err(error),
        (Err(operation), Err(shutdown_error)) => Err(Error::RunAndShutdown {
            operation: Box::new(operation),
            shutdown: Box::new(shutdown_error),
        }),
    }
}

async fn run_until_shutdown(
    context: RunContext<'_, '_>,
    state: RunState<'_>,
    event_tx: mpsc::UnboundedSender<message::ActorExited>,
    shutdown: lifecycle::ShutdownStrategy,
) -> Result<message::ExitResult, Error> {
    if let Some(network) = context.network {
        tokio::select! {
            setup = docker_infra::setup(
                context.channels.binary,
                context.config,
                context.start_order,
                network,
                context.config_path,
                &context.global_env.build,
                context.display_tx,
            ) => {
                setup?;
            }
            () = lifecycle::wait_for_signal(state.signals) => {
                let result = lifecycle::handle_signal(state.actors, context.display_tx)?;
                return Ok(result);
            }
        }
    }

    let startup_result = tokio::select! {
        startup = startup::start_all(
            context.config,
            context.start_order,
            context.global_env,
            context.channels,
            state.event_rx,
            context.network,
            state.actors,
        ) => startup?,
        () = lifecycle::wait_for_signal(state.signals) => {
            let result = lifecycle::handle_signal(state.actors, context.display_tx)?;
            return Ok(result);
        }
    };

    run_lifecycle(
        startup_result,
        event_tx,
        shutdown,
        context.display_tx,
        state.event_rx,
        state.actors,
        state.signals,
    )
    .await
}

fn display_names(config: &config::Config, has_docker: bool, runtime_label: &str) -> Vec<String> {
    let mut names: Vec<String> = config.services.keys().cloned().collect();
    if has_docker {
        let label = runtime_label.to_string();
        names.push(label);
    }
    names
}

async fn run_lifecycle(
    startup_result: startup::StartupResult,
    event_tx: mpsc::UnboundedSender<message::ActorExited>,
    shutdown: lifecycle::ShutdownStrategy,
    display_tx: &mpsc::UnboundedSender<message::DisplayMsg>,
    event_rx: &mut mpsc::UnboundedReceiver<message::ActorExited>,
    actors: &[message::ActorHandle],
    signals: &mut lifecycle::Signals,
) -> Result<message::ExitResult, Error> {
    match startup_result {
        startup::StartupResult::CrashedDuringStartup { code, failed_name } => {
            Ok(message::ExitResult {
                code,
                failed_name: Some(failed_name),
            })
        }
        startup::StartupResult::Ready => {
            drop(event_tx);
            lifecycle::manage(actors, shutdown, display_tx, event_rx, signals)
                .await
                .map_err(Error::from)
        }
    }
}

async fn await_actor_shutdown(actors: Vec<message::ActorHandle>) -> Result<(), Error> {
    let mut failures = Vec::new();
    for actor in actors {
        match actor.join.await {
            Ok(Ok(())) => {}
            Ok(Err(error)) => failures.push(format!("{}: {error}", actor.name)),
            Err(error) => failures.push(format!("{}: {error}", actor.name)),
        }
    }
    if failures.is_empty() {
        Ok(())
    } else {
        Err(Error::ActorShutdown {
            failures: failures.join("; "),
        })
    }
}

fn check_main_not_oneshot(
    shutdown: &lifecycle::ShutdownStrategy,
    config: &config::Config,
) -> Result<(), Error> {
    let is_oneshot = matches!(shutdown, lifecycle::ShutdownStrategy::MainProcess(name)
        if config.services.get(name).is_some_and(|proc| proc.process_type == config::ProcessType::Oneshot)
    );
    if let (true, lifecycle::ShutdownStrategy::MainProcess(name)) = (is_oneshot, shutdown) {
        let err: Error = config::Error::LastProcessOneshot { name: name.clone() }.into();
        Err(err)
    } else {
        Ok(())
    }
}

fn resolve_shutdown(
    mode: &cli::ProcessCommand,
    start_order: &[String],
) -> Result<lifecycle::ShutdownStrategy, Error> {
    match mode {
        cli::ProcessCommand::Run(_) => {
            let main = start_order
                .last()
                .ok_or_else(|| Error::ProcessNotFound {
                    name: "main".to_string(),
                })?
                .clone();
            let strategy = lifecycle::ShutdownStrategy::MainProcess(main);
            Ok(strategy)
        }
        cli::ProcessCommand::Up(_) => Ok(lifecycle::ShutdownStrategy::AnyExit),
    }
}
