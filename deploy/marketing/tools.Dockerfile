# Copyright Proa Labs, Inc.
# SPDX-License-Identifier: Apache-2.0

FROM rust:1.100.0-slim-bookworm@sha256:7c7d4eb4d05b7781187a327809466cfddf29753f6defdc3d19a0e291951b7a37
COPY deploy/marketing/install-tools.sh deploy/marketing/install-esbuild.sh /tmp/
# rust-toolchain.toml requests both components even for a plain cargo build.
RUN rustup component add clippy rustfmt && bash /tmp/install-tools.sh \
    && bash /tmp/install-esbuild.sh && rm /tmp/install-tools.sh /tmp/install-esbuild.sh && rm -rf /var/lib/apt/lists/*
