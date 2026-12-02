# compose

- Process orchestrator for shell commands and docker containers
- Colored, prefixed output per process
- Dependency ordering and health checks
- Dependency failure stops the entire workflow
- Exit code of the last process is forwarded

<img src="examples/vhs/hero.gif" width="600">

## Install

Nix flake input:

```nix
inputs.composeSrc.url = "git+https://github.com/jruz/compose.git?ref=main";
```

Then add to your devshell:

```nix
let
  compose = composeSrc.packages.${system}.default;
in
pkgs.mkShell {
  buildInputs = [ compose ];
}
```

From source:

```
cargo install --path .
```

## Usage

`compose version`, `compose --version`, and `compose -V` show the version, revision, and build time without loading a config.

### `run` — run a task with its depending services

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

### `ls` — list labeled runs

```
compose ls
compose ls --runtime podman
```

Lists running and stopped containers and networks grouped by the full `compose.run` label. The config path comes from `compose.config`; legacy resources show `unknown`. Lock status describes only the local `/tmp` lock and can be unknown.

Listing does not load a config or change resources.

Inspect labeled resources with `docker ps --all --filter label=compose.run` and `docker network ls --filter label=compose.run`. Replace `docker` with `podman` for Podman resources.

Compose automatically adds `compose.run` and `compose.config` labels to containers and networks. Inline overrides of these labels are rejected. Compose labels take precedence over entries in `docker.run.label-file`.

### Commands

A host `command` string requires Bash on `PATH` and runs with `bash -c`. A container `command` string is split on whitespace and passed as a CMD override without a shell.

Use a list to pass exact arguments on either runtime:

```yaml
services:
  greet:
    command: [printf, '%s\n', "${GREETING}"]
    environment:
      GREETING: hello world
```

Compose expands `${VAR}` in each list item without splitting it or interpreting shell syntax. Containers without a `command` use the image's default command.

### Container mode

Instead of running shell commands, processes can run as containers via docker or podman.

- Set `runtime: podman` at the top level to use podman (default: `docker`)
- Each config gets a stable run name `<repo>-<hash>` from its Git repository name, or its directory outside Git, and a hash of its full path.
- The network, containers, and built images use the run name, so each worktree gets its own.
- Services are reachable by their process name (e.g. process `db` is reachable as `db`)
- Health checks run inside the container.
- Containers and the network are removed on exit.
- Leftovers from a killed run are removed and reported on the next start of the same config.
- Only one run per config at a time: a second run fails while `/tmp/compose-<run>.lock` is held.
- Set `docker.run.init: true` to add `--init` for file watchers that need signal forwarding and child reaping.

```
compose up --config compose.yaml
```

Older versions named resources `<directory>-<pid>`, and compose does not remove those. Review them and remove each one by exact name with the runtime that created it:

```
docker ps --all --format '{{.Names}} {{.Status}}'
docker network ls --format '{{.Name}}'
docker rm --force <container>
docker network rm <network>
docker image rm <network>-<service>
```

Example config — postgres, redis, and nginx with `${VAR}` interpolation:

```yaml
services:
  postgres:
    docker:
      image: postgres:16-alpine
      run:
        publish:
          - "${PG_PORT}:5432"
    environment:
      POSTGRES_PASSWORD: "${PG_PASSWORD}"
      POSTGRES_DB: "${PG_DB}"
    healthcheck:
      test: [sh, -c, "pg_isready -U postgres"]
      interval_secs: 1
      timeout_secs: 10

  redis:
    docker:
      image: redis:7-alpine
      run:
        publish:
          - "${REDIS_PORT}:6379"
    healthcheck:
      test: [sh, -c, "redis-cli ping"]
      interval_secs: 1
      timeout_secs: 5

  api:
    docker:
      image: nginx:alpine
      run:
        publish:
          - "${API_PORT}:80"
    depends_on: [postgres, redis]
```

With a sops-encrypted env file:

```
compose up --config compose.yaml --env-file <(sops --decrypt secrets.env)
```

Build from a Dockerfile instead of pulling an image:

```yaml
services:
  app:
    docker:
      build:
        context: ./app
        dockerfile: Dockerfile.dev
      run:
        init: true
        publish:
          - "3000:3000"
        volume:
          - "/absolute/path/to/src:/app/src"
```

Pass explicit build args to `docker build`:

```yaml
services:
  app:
    docker:
      build:
        context: ./app
        args:
          NODE_VERSION: "${NODE_VERSION}"
          ENV: "development"
```

Use Docker or Podman long flag names without `--`. Scalars become `--flag=value`, and lists repeat the flag.

`docker.build.args` uses `--build-arg`. Maps for `args` and `label` produce `--flag=KEY=value`. Quote version numbers to preserve their text.

Compose reserves build `tag`, `progress`, and `help`, and run `attach`, `detach`, `help`, `log-driver`, `name`, `net`, `network`, `network-alias`, `restart`, `rm`, and `stop-timeout`. Use `docker.stop_timeout_secs` for shutdown timing.

`docker.build.dockerfile` passes the Dockerfile path to `--file`. `docker.run` contains extra CLI flags; `image` and `stop_timeout_secs` stay directly under `docker`.

### Environment variables

Inline per-process:

```yaml
services:
  app:
    command: "node server.js"
    environment:
      PORT: "3000"
      NODE_ENV: "development"
```

Set top-level `env_file` to share `KEY=VALUE` defaults across all services. Like service `env_file`, relative paths resolve from the working directory.

Use `sops_file` at the top level to share encrypted runtime values or under a service to scope them to that service. Paths resolve from the working directory. Compose requires `sops` on `PATH` and parses its decrypted dotenv output in memory.

```yaml
sops_file: .env.dev.yaml
services:
  app:
    command: [node, server.js]
    sops_file: .env.app.yaml
```

Use `--env-file` to override shared defaults for one invocation:

```sh
compose run --config compose.yaml --env-file .env
```

When launching from Bash, `--env-file` also accepts process substitution without any manifest setting:

```bash
compose run --config compose.yaml --env-file <(printf 'PORT=3000\n')
```

Variable interpolation with `${VAR}` uses resolved env vars and host environment:

```yaml
services:
  app:
    docker:
      build:
        context: .
      run:
        publish:
          - "${APP_PORT}:${APP_PORT}"
    command: "node server.js --port ${APP_PORT}"
    environment:
      APP_PORT: "3000"
      DATABASE_URL: "postgres://user:${DB_PASSWORD}@localhost:5432/${DB_NAME}"
    healthcheck:
      test: ["curl", "--fail", "http://localhost:${APP_PORT}/health"]
      interval_secs: 1
      timeout_secs: 10
```

Applies to: `command` strings and list items, `docker.image`, `docker.build.context`, `docker.build.dockerfile`, build and run flag values, arguments in `healthcheck.test`, and `environment` values.
Undefined variables stay literal: `${UNKNOWN}` remains `${UNKNOWN}`.

Runtime precedence, highest first: service `environment` > service `sops_file` > service `env_file` > CLI `--env-file` > top-level `sops_file` > top-level `env_file` > launching environment.

Use `env_file` and `sops_file` together to combine values. At the same scope, `sops_file` overrides duplicate keys. Build settings and `docker.image` skip both `sops_file` layers, even when a variable is referenced indirectly.

A whole list-form `command` item of the form `"...${VAR}"` is a Compose extension. The resolved variable must contain a JSON array of strings:

```yaml
services:
  tests:
    command: [pnpm, exec, playwright, test, "...${PLAYWRIGHT_ARGS}"]
    environment:
      PLAYWRIGHT_ARGS: '["--grep", "can save"]'
```

This passes `--grep` and `can save` as separate arguments on the host or in a container, without a shell. `[]` adds no arguments. Missing or invalid values fail without printing their contents.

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

### Process types

- **service** (default) — expected to stay running until shutdown.
- **oneshot** — must exit successfully before dependents start.

One-shot tasks cannot have health checks.

Example config — database with migrations and seeding before server:

```yaml
services:
  db:
    command: "postgres -D /tmp/pgdata"
    healthcheck:
      test: [sh, -c, "pg_isready"]
      interval_secs: 1
      timeout_secs: 10

  migrate:
    type: oneshot
    command: "dbmate up"
    depends_on: [db]

  seed:
    type: oneshot
    command: "psql -f seed.sql"
    depends_on: [migrate]

  server:
    command: "node server.js"
    depends_on: [seed]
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
