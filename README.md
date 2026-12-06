# compose

- Process orchestrator for shell commands and docker containers
- Colored, prefixed output per process
- Dependency ordering and health checks
- Dependency failure stops the entire workflow
- Exit code of the last process is forwarded

<img src="examples/vhs/hero.gif" width="600">

## Install from releases

Download the binary for your platform from [the latest release](https://github.com/jruz/compose/releases/latest):

| Platform            | Download                                                                                                |
| ------------------- | ------------------------------------------------------------------------------------------------------- |
| Linux x86_64        | [Download](https://github.com/jruz/compose/releases/latest/download/compose-unknown-linux-musl-x86_64)  |
| Linux ARM64         | [Download](https://github.com/jruz/compose/releases/latest/download/compose-unknown-linux-musl-aarch64) |
| macOS Intel         | [Download](https://github.com/jruz/compose/releases/latest/download/compose-apple-darwin-x86_64)        |
| macOS Apple Silicon | [Download](https://github.com/jruz/compose/releases/latest/download/compose-apple-darwin-aarch64)       |

For example, on Linux x86_64:

```sh
curl --fail --location --output compose \
  https://github.com/jruz/compose/releases/latest/download/compose-unknown-linux-musl-x86_64
chmod +x compose
./compose --version
```

Move the binary into a directory on your `PATH` to run it from anywhere.

## Install with Nix

Requires Nix with flakes enabled.

```sh
nix profile add github:jruz/compose
```

This installs a published binary without compiling Rust.

```sh
compose --version
nix profile upgrade compose
nix run github:jruz/compose -- --help
```

Build from source instead:

```sh
nix build github:jruz/compose#source
```

## Usage

`compose version`, `compose --version`, and `compose -V` show the version, revision, and build time without loading a config.

### `run` — run a task with its dependent services

- Starts all processes and stops the others when the last declared process exits.
- Last process exit code is returned.
- If a support process crashes first, all are killed and exit code 1 is returned.
- Oneshot processes run to completion during startup before dependents start.

```
compose run --config compose.yaml
```

Example config — run a migration with a database:

```yaml
services:
  db:
    command: "postgres -D /tmp/pgdata"
    healthcheck:
      test: [sh, -c, "pg_isready"]
      interval_secs: 1
      timeout_secs: 10

  migrate:
    command: "dbmate up"
    depends_on: [db]
```

### `up` — keep all processes running

- Starts all processes and keeps them running.
- If any process exits, all others are killed and exit code 1 is returned.

```
compose up --config compose.yaml
```

Example config — run a web app with a background worker:

```yaml
services:
  redis:
    command: "redis-server"
    healthcheck:
      test: [sh, -c, "redis-cli ping"]
      interval_secs: 1
      timeout_secs: 5

  web:
    command: "node server.js"
    depends_on: [redis]
    environment:
      PORT: "3000"

  worker:
    command: "node worker.js"
    depends_on: [redis]
```

### Containers

Run services with Docker or Podman:

```yaml
services:
  redis:
    docker:
      image: redis:7-alpine
      run:
        publish: ["6379:6379"]
```

Set `runtime: podman` to use Podman. Use `compose ls` to list labeled runs.

### Environment files

Set `env_file` for shared `KEY=VALUE` defaults and `sops_file` for encrypted runtime values. Set either under a service to scope it to that service. `sops_file` requires `sops` on `PATH`.

```yaml
env_file: .env
sops_file: .env.secrets.yaml
services:
  app:
    command: [node, server.js]
```

Use `--env-file` to override shared defaults for one invocation. Run `compose --help` for environment precedence and more configuration details.

## Config schema

Use `services` for host processes, containers, and one-shot tasks.

```yaml
env_file: <path> # optional shared KEY=VALUE defaults
sops_file: <path> # optional shared encrypted runtime env
runtime: <docker|podman> # container runtime (default: docker)
services:
  <name>:
    type: <service|oneshot> # process type (default: service)
    command: <string|list> # host Bash command or container CMD override; lists pass arguments directly
    docker: # presence of this section makes it a docker process
      image: <string> # docker image (required if no build)
      build: # required if no image
        context: <string> # build context path
        dockerfile: <string> # optional Dockerfile path passed to --file
        <flag>: <value> # Docker or Podman build flag
      run:
        <flag>: <value> # Docker or Podman run flag
      stop_timeout_secs: <int> # seconds before force kill (default: 10)
    depends_on: [<string>, ...] # processes that must be healthy first
    environment:
      KEY: "VALUE"
    env_file: <path> # KEY=VALUE format, applied to this process
    sops_file: <path> # encrypted runtime env for this process
    healthcheck: # startup probe (exit 0 = ready)
      test: [<executable>, ...] # runs directly; use [sh, -c, <script>] for shell syntax
      interval_secs: <int> # seconds between retries
      timeout_secs: <int> # seconds before giving up
```

## Output

Run

<img src="examples/vhs/run.gif" width="600">

Up

<img src="examples/vhs/up.gif" width="600">

Failure

<img src="examples/vhs/fail.gif" width="600">

## License

Licensed under the [EUPL](LICENSE).
