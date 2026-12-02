set -eu
binary="$1"
dir=$(mktemp -d /tmp/compose-env-phase3-XXXXXXXX)
trap 'rm -rf "$dir"' EXIT
config="$dir/compose.yaml"
printf 'services:\n  setup:\n    type: oneshot\n    command: [sh, -c, "echo VALUE=ready > %s/generated.env"]\n  app:\n    depends_on: [setup]\n    env_file: %s/generated.env\n    docker:\n      image: alpine:3.21\n      run:\n        label: {user.label: preserved}\n    command: [printenv, VALUE]\n' "$dir" "$dir" > "$config"
"$binary" run --config "$config" > "$dir/output"
rg -q '\[app\] ready' "$dir/output"
