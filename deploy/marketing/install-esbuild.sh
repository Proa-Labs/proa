#!/usr/bin/env bash
# Copyright Proa Labs, Inc.
# SPDX-License-Identifier: Apache-2.0

# Standalone binary from the same npm tarball and SHA-512 as pnpm-lock.yaml.
# The Rust build image needs neither Node nor npm lifecycle scripts.
set -euo pipefail
version=0.28.2
case "$(dpkg --print-architecture)" in
  amd64)
    cpu=x64
    digest='e314d9af5154992a105b85c85a68addedcd0ad44d933e3773f45d5f3144e298179d177c8ef178ef74fb56d9bcdc3122e7d0f610d0551247e588603d517c03f1d'
    ;;
  arm64)
    cpu=arm64
    digest='a56e000b43f78adf1cedda3d315338a79d45cc7cdd33f4d9adeaeeae045c1c9d964dad55435088ab5f319dc7e9049c38a23922659aca5b6c8805604ff768fa52'
    ;;
  *) echo 'Unsupported esbuild architecture' >&2; exit 1 ;;
esac
archive=$(mktemp)
trap 'rm -f "$archive"' EXIT
curl --fail --location --silent --show-error --retry 3 --proto '=https' --proto-redir '=https' \
  "https://registry.npmjs.org/@esbuild/linux-$cpu/-/linux-$cpu-$version.tgz" -o "$archive"
printf '%s  %s\n' "$digest" "$archive" \
  | sha512sum --check --strict
tar -xOzf "$archive" package/bin/esbuild > /usr/local/bin/esbuild
chmod 0755 /usr/local/bin/esbuild
test "$(esbuild --version)" = "$version"
