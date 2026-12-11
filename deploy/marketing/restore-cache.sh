#!/usr/bin/env bash
# Copyright Proa Labs, Inc.
# SPDX-License-Identifier: Apache-2.0

set -euo pipefail

archive=$1  # Includes the GCS generation selected by the restore step.
cache_dir=$2
staging=$(mktemp -d "$cache_dir/.restore.XXXXXXXX")
trap 'rm -rf -- "$staging"' EXIT

for attempt in 1 2 3; do
    unpack_dir="$staging/$attempt"
    mkdir "$unpack_dir"
    if gcloud storage cat "$archive" | zstd -dc | tar -xf - -C "$unpack_dir"; then
        shopt -s dotglob nullglob
        for entry in "$unpack_dir"/*; do
            mv -- "$entry" "$cache_dir/"
        done
        exit 0
    else
        download_status=${PIPESTATUS[0]}
    fi

    # A complete download that fails to unpack won't improve on another read.
    if (( download_status == 0 || attempt == 3 )); then
        exit 1
    fi
    rm -rf -- "$unpack_dir"
    printf 'Cache download interrupted on attempt %s of 3. Retrying.\n' "$attempt" >&2
    sleep "$attempt"
done
