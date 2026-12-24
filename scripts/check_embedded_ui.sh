#!/usr/bin/env bash
# Copyright Proa Labs, Inc.
# SPDX-License-Identifier: Apache-2.0

# Run from the workspace root with the linked acceptance CLI and Chromium.
set -euo pipefail

demo=$(mktemp -d)
host_pid=
trap '
  if [[ -n "$host_pid" ]]; then
    kill "$host_pid" 2>/dev/null || true
    wait "$host_pid" 2>/dev/null || true
  fi
  rm -rf "$demo"
' EXIT

cp -R examples/embedded-ui/host "$demo/host"
cp rust-toolchain.toml "$demo/host/"
"${PROA_ACCEPTANCE_CLI:-target/debug/proa}" run --locked --root examples/embedded-ui \
  -p proa_embedded_ui --bin proa_embedded_ui -- "$demo/host/ui"
(
  cd "$demo/host"
  cargo build --locked --release --target-dir "$demo/target"
  mv ui ../export
)
# The port belongs to this process, even during concurrent smoke tests.
COUNTER_PORT=0 "$demo/target/release/counter-host" >"$demo/startup" &
host_pid=$!
for _ in {1..100}; do
  if grep -q '^Open http://' "$demo/startup"; then
    origin=$(sed -n 's/^Open //p' "$demo/startup")
    node scripts/embedded-ui-smoke.mjs "$origin"
    exit 0
  fi
  kill -0 "$host_pid" || exit 1
  sleep 0.1
done
echo "Embedded UI host did not start" >&2
exit 1
