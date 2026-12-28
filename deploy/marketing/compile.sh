#!/usr/bin/env bash
# Copyright Proa Labs, Inc.
# SPDX-License-Identifier: Apache-2.0

# Inside the pinned compiler, all paths stay stable across GitHub-hosted runners.
set -euo pipefail
unset RUSTC_WRAPPER RUSTC_WORKSPACE_WRAPPER RUSTFLAGS CARGO_ENCODED_RUSTFLAGS
export CARGO_TARGET_DIR=/cache/target CARGO_HOME=/cache/cargo CARGO_TERM_COLOR=never
export TAILWIND_BIN=/usr/local/bin/tailwindcss PROA_MARKETING_BUILD_CSS_ONLY=1
bash scripts/watch-marketing.sh
bash deploy/marketing/minify.sh
python3 scripts/sync_build_context.py /workspace /cache/source
mkdir -p /release/artifacts /release/report /cache/target
touch /cache/.compile-start
cd /cache/source
fingerprints=/tmp/marketing-cargo-fingerprints
: > "$fingerprints"
record_cargo_units() {
  awk -v fingerprints="$fingerprints" -f /workspace/deploy/marketing/cargo-fingerprints.awk
}
export CARGO_LOG=cargo::compiler::fingerprint=debug,cargo::core::compiler::fingerprint=debug
cargo build --profile release-fast --locked -p proa-cli --bin proa 2>&1 | record_cargo_units
export CARGO_PROFILE_RELEASE_OPT_LEVEL=3 CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16
export CARGO_PROFILE_RELEASE_LTO=thin
/cache/target/release-fast/proa build --root /cache/source/proa_marketing \
  --package proa_marketing --bin proa_marketing --locked \
  --artifact-out /release/artifacts/proa_marketing -- cargo build --profile release --timings \
  2>&1 | record_cargo_units | tee /release/report/build.log
find /cache/target -name cargo-timing.html -exec cp --parents {} /release/report/ \;
sha256sum /release/artifacts/proa_marketing > /release/report/binary.sha256
rm -f /release/cache-ready
if python3 /workspace/deploy/marketing/prune_cache.py /cache/target \
  --max-bytes 6442450944 --since-file /cache/.compile-start \
  --cargo-fingerprints "$fingerprints" --wrapper /cache/target/release-fast/proa; then
  touch /release/cache-ready
else
  status=$?
  # An oversized cache (exit 3) can skip publication after a successful compile.
  [[ "$status" -eq 3 ]] || exit "$status"
fi
rm -f /cache/.compile-start
du -sh /cache/source /cache/target /cache/cargo || true
df -h /cache /tmp || true
