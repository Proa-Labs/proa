#!/usr/bin/env bash
# Copyright Proa Labs, Inc.
# SPDX-License-Identifier: Apache-2.0

set -euo pipefail
: "${RUNNER_TEMP:?}" "${GITHUB_SHA:?}" "${GITHUB_OUTPUT:?}"
input="$RUNNER_TEMP/marketing-source"
tools="$RUNNER_TEMP/marketing-browser"
mkdir "$tools"
mv "$RUNNER_TEMP/marketing-output/artifacts" "$input/release-artifacts"
tag="proa-marketing:$GITHUB_SHA"
docker buildx build --load --platform linux/amd64 --provenance=false --sbom=false \
  --build-arg BUILD_ARTIFACTS=prebuilt --build-arg "PROA_BUILD_REVISION=$GITHUB_SHA" \
  --file "$input/proa_marketing/Dockerfile" --tag "$tag" "$input"
image=$(docker image inspect --format '{{.Id}}' "$tag")
[[ "$image" =~ ^sha256:[0-9a-f]{64}$ ]]

network=$(docker network create "proa-release-$GITHUB_SHA")
cleanup() {
  result=$?
  if [[ -n "${container:-}" ]]; then
    if (( result != 0 )); then docker logs "$container" || true; fi
    docker rm --force "$container" || true
  fi
  docker network rm "$network" || true
}
trap cleanup EXIT
container=$(docker run --detach --network "$network" --network-alias proa-release \
  --env PORT=5000 "$image")
smoke=(--rm --network "$network" --volume "$input/deploy/marketing:/work:ro")
docker run "${smoke[@]}" --volume "$tools:/tools" \
  node:22.23.4-bookworm-slim@sha256:de170b39439eb0e5a3444ad7d60b015614a381e10fecae2e30ec9e735122f38d \
  bash -ceu '
    node /work/smoke.mjs http://proa-release:5000 "$1"
    npm install --prefix /tools --ignore-scripts --no-audit --no-fund playwright@1.61.1 axe-core@4.14.1
  ' smoke "$GITHUB_SHA"
docker run "${smoke[@]}" --volume "$tools:/tools:ro" --shm-size=1g \
  --env NODE_PATH=/tools/node_modules \
  --env PLAYWRIGHT_MODULE=file:///tools/node_modules/playwright/index.mjs \
  mcr.microsoft.com/playwright:v1.61.1-noble@sha256:5b8f294aff9041b7191c34a4bab3ac270157a28774d4b0660e9743297b697e48 \
  node /work/browser-smoke.mjs http://proa-release:5000 "$GITHUB_SHA"
echo "image-id=$image" >> "$GITHUB_OUTPUT"
