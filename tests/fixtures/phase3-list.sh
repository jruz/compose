set -eu
runtime="$1"
binary="$2"
dir=$(mktemp -d /tmp/compose-phase3-XXXXXXXX)
config="$dir/compose.yaml"
log="$dir/log"
run=''
pid=''
remove_container() {
    if "$runtime" rm --force "$1" > /dev/null 2> "$dir/remove-error"; then return; fi
    if rg -qi 'no such container' "$dir/remove-error"; then return; fi
    awk '{print}' "$dir/remove-error" >&2
    return 1
}
cleanup() {
    status=$?
    if [ "$status" -ne 0 ] && [ -f "$log" ]; then awk '{print}' "$log" >&2; fi
    if [ -n "$pid" ]; then kill -KILL "$pid" 2>/dev/null || true; wait "$pid" 2>/dev/null || true; fi
    if [ -n "$run" ]; then
        remove_container "$run-leftover" || status=1
        remove_container "$run-app" || status=1
        if ! "$runtime" network rm "$run" > /dev/null 2> "$dir/network-error"; then
            if ! rg -qi 'network .*not found|no such network' "$dir/network-error"; then
                awk '{print}' "$dir/network-error" >&2
                status=1
            fi
        fi
        rm -f "/tmp/compose-$run.lock" || status=1
    fi
    rm -rf "$dir" || status=1
    exit "$status"
}
trap cleanup EXIT
printf 'compose.run=conflicting-run\ncompose.config=/conflicting/config.yaml\nfile.label=preserved-from-file\n' > "$dir/labels"
printf 'runtime: %s\nservices:\n  app:\n    docker:\n      image: alpine:3.21\n      run:\n        label: {user.label: preserved}\n        label-file: %s/labels\n    command: [sleep, "120"]\n' "$runtime" "$dir" > "$config"
"$binary" up --config "$config" > "$log" 2>&1 &
pid=$!
attempt=0
while [ "$attempt" -lt 100 ]; do
    run=$(awk '/creating network / {sub(/^.*creating network /, ""); print; exit}' "$log")
    if [ -n "$run" ] && "$runtime" container inspect "$run-app" --format '{{.State.Running}}' 2>/dev/null | rg -q '^true$'; then break; fi
    kill -0 "$pid"
    sleep 0.1
    attempt=$((attempt + 1))
done
[ -n "$run" ]
[ "$attempt" -lt 100 ]
[ "$("$runtime" container inspect "$run-app" --format '{{index .Config.Labels "compose.run"}}')" = "$run" ]
[ "$("$runtime" container inspect "$run-app" --format '{{index .Config.Labels "compose.config"}}')" = "$config" ]
[ "$("$runtime" container inspect "$run-app" --format '{{index .Config.Labels "user.label"}}')" = preserved ]
[ "$("$runtime" container inspect "$run-app" --format '{{index .Config.Labels "file.label"}}')" = preserved-from-file ]
[ "$("$runtime" network inspect "$run" --format '{{index .Labels "compose.run"}}')" = "$run" ]
[ "$("$runtime" network inspect "$run" --format '{{index .Labels "compose.config"}}')" = "$config" ]
container_id=$("$runtime" container inspect "$run-app" --format '{{.Id}}' | cut -c1-12)
network_id=$("$runtime" network inspect "$run" --format '{{.Id}}' | cut -c1-12)
"$binary" ls --runtime "$runtime" > "$dir/all-live"
awk -v run="$run" '$0 == "run: " run {found=1} found && /^run: / && $0 != "run: " run {exit} found {print}' "$dir/all-live" > "$dir/live"
rg -q "^run: $run$" "$dir/live"
rg -q '^  lock: locked$' "$dir/live"
rg -Fq "  config: $config" "$dir/live"
rg -Fq "  container: $container_id" "$dir/live"
rg -Fq "  network: $network_id" "$dir/live"
[ "$("$runtime" container inspect "$run-app" --format '{{.State.Running}}')" = true ]
kill -KILL "$pid"
wait "$pid" 2>/dev/null || true
pid=''
remove_container "$run-app"
"$runtime" create --pull=never --name "$run-leftover" --network "$run" --label "compose.run=$run" --label "compose.config=$config" alpine:3.21 true > /dev/null
leftover_id=$("$runtime" container inspect "$run-leftover" --format '{{.Id}}' | cut -c1-12)
rm "$config"
"$binary" ls --runtime "$runtime" > "$dir/all-leftover"
awk -v run="$run" '$0 == "run: " run {found=1} found && /^run: / && $0 != "run: " run {exit} found {print}' "$dir/all-leftover" > "$dir/leftover"
rg -q "^run: $run$" "$dir/leftover"
rg -q '^  lock: unlocked$' "$dir/leftover"
rg -Fq "  config: $config" "$dir/leftover"
rg -Fq "  container: $leftover_id" "$dir/leftover"
rg -Fq "  network: $network_id" "$dir/leftover"
[ "$("$runtime" container inspect "$run-leftover" --format '{{.State.Running}}')" = false ]
"$runtime" network inspect "$run" --format '{{.Name}}' > /dev/null
