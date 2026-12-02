set -eu
binary="$1"
dir=$(mktemp -d /tmp/compose-snapshot-phase3-XXXXXXXX)
trap 'rm -rf "$dir"' EXIT
printf '#!/bin/sh\nif [ -f "$COUNT_FILE" ]; then printf "LABEL=compose.run=changed\\n"; else printf "LABEL=user.label=first\\n"; fi\nprintf x >> "$COUNT_FILE"\n' > "$dir/sops"
chmod +x "$dir/sops"
printf 'services:\n  app:\n    sops_file: %s/encrypted.env\n    docker:\n      image: alpine:3.21\n      run:\n        label: ${LABEL}\n    command: [printenv, LABEL]\n' "$dir" > "$dir/compose.yaml"
PATH="$dir:$PATH" COUNT_FILE="$dir/count" "$binary" run --config "$dir/compose.yaml" > "$dir/output"
[ "$(wc -c < "$dir/count")" -eq 1 ]
rg -q '\[app\] user.label=first' "$dir/output"
