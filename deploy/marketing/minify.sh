#!/usr/bin/env bash
# Copyright Proa Labs, Inc.
# SPDX-License-Identifier: Apache-2.0

# Only run in an unpacked build context, before sync and asset publication.
# The catalog's hashes, validators and byte ranges must describe the final JS.
set -euo pipefail
if [[ -e .git ]]; then
  echo "Refusing to overwrite sources in a checkout" >&2
  exit 1
fi
cd proa_marketing/public
flags=(--minify --keep-names --target=es2022 --legal-comments=inline --allow-overwrite --outdir=.
  --banner:js='/* Copyright Proa Labs, Inc. SPDX-License-Identifier: Apache-2.0 */')
# Confine esbuild helpers to the reader tools’ IIFE. Do not bundle or eagerly
# include the relative dynamic imports for search or WebMCP.
esbuild docs.js "${flags[@]}" --format=iife
esbuild search.mjs search-index.mjs agent-tools.mjs "${flags[@]}" --format=esm --out-extension:.js=.mjs
