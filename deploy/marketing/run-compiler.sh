#!/usr/bin/env bash
# Copyright Proa Labs, Inc.
# SPDX-License-Identifier: Apache-2.0

# Run the release build or a benchmark in the same Debian environment as the
# shipped executable. The container sees just the commit, scratch space and
# outputs. In particular it gets neither .git nor the runner's credentials.
set -euo pipefail
: "${RUNNER_TEMP:?}" "${GITHUB_SHA:?}"
input="$RUNNER_TEMP/marketing-source"
cache="$RUNNER_TEMP/marketing-cache"
output="$RUNNER_TEMP/marketing-output"
mkdir "$input" "$output"
git archive "$GITHUB_SHA" | tar -x -C "$input"
# A failed Actions cache extraction may leave a partially restored target.
if [[ -z "${RESTORED_CACHE_KEY:-}" ]]; then
  rm -rf -- "$cache"
fi
mkdir -p "$cache"
docker build --tag proa-compiler --file deploy/marketing/tools.Dockerfile "$input"
docker run --rm --user "$(id -u):$(id -g)" --env HOME=/tmp \
  --volume "$input:/workspace" --volume "$cache:/cache" --volume "$output:/release" \
  --workdir /workspace proa-compiler "$@"
