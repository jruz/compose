use std::path::PathBuf;

use clap::{Args, Parser, Subcommand};

use crate::commands::version;

#[derive(Debug, Parser)]
#[command(
    version = version::text(),
    about = "Simple process orchestrator",
    long_about = "\
Simple process orchestrator

Reads a YAML compose file and runs processes with colored, prefixed output.
Processes start in dependency order. Health checks gate dependent startup.

Config schema:

  env_file: <string>                  # optional shared KEY=VALUE defaults
  sops_file: <string>                 # optional shared encrypted runtime env
  runtime: <docker|podman>            # container runtime (default: docker)
  services:
    <name>:                           # unique host, container, or oneshot service name
      type: <service|oneshot>         # process type (default: service)
      command: <string|list>          # host strings use bash -c; container strings split on whitespace
                                      # lists pass arguments directly on either runtime
      docker:                         # container driver (alternative to command)
        image: <string>               # docker image (required if no build)
        build:                        # required if no image
          context: <string>           # positional build context
          dockerfile: <string>        # optional Dockerfile path passed to --file
          args: {KEY: \"VALUE\"}        # optional; only declared args are passed
        run:                          # extra docker run or podman run flags
          publish: [<host:container>] # example: repeated --publish
          init: <bool>                # example: --init=true or --init=false
        stop_timeout_secs: <int>      # seconds before force kill (default: 10)
      depends_on: [<string>, ...]     # processes that must be healthy first
      env_file: <string>              # optional path to KEY=VALUE file
      sops_file: <string>             # optional encrypted runtime env for this service
      environment:                    # optional env vars (highest precedence)
        KEY: \"VALUE\"
      healthcheck:                    # optional startup probe (exit 0 = ready)
        test: [<executable>, ...]    # runs directly; use [sh, -c, <script>] for shell syntax
        interval_secs: <int>          # seconds between retries
        timeout_secs: <int>           # seconds before giving up

Variable interpolation:

  Runtime precedence (highest first): service environment, service sops_file,
  service env_file, CLI --env-file, top-level sops_file, top-level env_file,
  then host environment.
  sops_file requires sops on PATH and is decrypted in memory. Builds and docker.image
  interpolation skip both sops_file layers. Keys are not interpolated.
  Compose extension: a whole list-form command item \"...${VAR}\" spreads a JSON
  array of strings into separate arguments. An empty array adds no arguments.

Runs:

  Each config gets a stable run name <repo>-<hash> from its Git repository name,
  or its directory outside Git, and a hash of its full path. Networks, containers,
  and built images use it. Only one run per config at a time: a second run fails
  while /tmp/compose-<run>.lock is held. The next start removes leftovers of a
  killed run. `compose ls --runtime <docker|podman>` lists labeled resources
  without loading a config. The runtime defaults to docker. Lock status is local.
  Filter resources with `docker ps --all --filter label=compose.run` or
  `docker network ls --filter label=compose.run` (also supported by podman).

Docker flags:

  Use long CLI flag names without leading dashes. A scalar becomes --flag=value;
  Lists repeat the flag. Build args use --build-arg; args and label maps
  produce --flag=KEY=value.
  Compose automatically labels containers and networks with compose.run and
  compose.config. Inline overrides are rejected. These labels take precedence
  over docker.run.label-file entries.
  Compose reserves flags that it manages for build output and container lifecycle.
  Undefined variables stay literal: ${UNKNOWN} remains ${UNKNOWN}."
)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Command,
}

#[derive(Debug, Args)]
pub struct ConfigArg {
    #[arg(long, help = "Path to the YAML compose file")]
    pub config: PathBuf,

    #[arg(
        long,
        help = "Path to a shared KEY=VALUE override file; accepts Bash process substitution"
    )]
    pub env_file: Option<PathBuf>,
}

#[derive(Debug, Subcommand)]
pub enum Command {
    #[command(about = "List locally labeled runs")]
    Ls(LsArgs),
    #[cfg(target_os = "linux")]
    #[command(name = crate::parent_death::SUBCOMMAND, hide = true)]
    ParentDeath(ParentDeathArgs),
    #[command(flatten)]
    Process(ProcessCommand),
    #[command(about = "Show version and build metadata")]
    Version,
}

#[derive(Debug, Args)]
pub struct LsArgs {
    #[arg(long, default_value = "docker", value_parser = ["docker", "podman"])]
    pub runtime: String,
}

#[cfg(target_os = "linux")]
#[derive(Debug, Args)]
pub struct ParentDeathArgs {
    #[arg(last = true, required = true)]
    pub command: Vec<std::ffi::OsString>,

    #[arg(long)]
    pub parent: i32,
}

#[derive(Debug, Subcommand)]
pub enum ProcessCommand {
    #[command(about = "Run all processes, exit with the last process's exit code")]
    Run(ConfigArg),
    #[command(about = "Keep all processes running, any exit triggers shutdown")]
    Up(ConfigArg),
}

pub fn config_path(command: &ProcessCommand) -> &PathBuf {
    match command {
        ProcessCommand::Run(args) | ProcessCommand::Up(args) => &args.config,
    }
}

pub fn env_file_path(command: &ProcessCommand) -> Option<&PathBuf> {
    match command {
        ProcessCommand::Run(args) | ProcessCommand::Up(args) => args.env_file.as_ref(),
    }
}
