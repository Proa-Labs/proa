#!/usr/bin/env bash
# Copyright Proa Labs, Inc.
# SPDX-License-Identifier: Apache-2.0

# Validation commands from the pinned ci.yml and its local composite actions.
# Tool setup runs in the workflow. The full plan must select all optional Rust steps.
set -euo pipefail
case "$SUITE" in
  pr-1a|pr-1b|pr-2|pr-3|main-[1-5])
    export RUST_TEST_THREADS=2 ACCEPTANCE_MODE="$SUITE"
    echo 'STEP Run linked acceptance suite'
    scripts/run_proa_cli_acceptance.sh "$ACCEPTANCE_MODE"
    ;;
  marketing)
    echo 'STEP Test RSJS query and mutation runtime'
    node --test rsjs/runtime/rsjs-runtime-query*.test.mjs rsjs/runtime/rsjs-runtime-query.smoke.mjs
    echo 'STEP Test marketing with its linked island manifest'
    cargo run --locked -p proa-cli --bin proa -- \
      test --root proa_marketing --locked -p proa_marketing --bin proa_marketing
    echo 'STEP Compile framework documentation and link RSJS examples'
    python3 scripts/check_docs_examples.py --cli "${CARGO_TARGET_DIR:-target}/debug/proa"
    echo 'STEP Test browser documentation tools'
    node --test proa_marketing/tests-js/*.test.mjs
    echo 'STEP Compile the four service guide examples'
    python3 scripts/check_service_guide_examples.py
    echo 'STEP Test search-engine notification boundaries'
    python3 -m unittest discover -s deploy/marketing -p 'test_indexnow.py'
    echo 'STEP Test JavaScript documentation SDK and CLI'
    node --test sdk/javascript/test/*.test.mjs
    echo 'STEP Check Go documentation SDK'
    (
      cd sdk/go
      test -z "$(gofmt -l .)"
      go vet ./...
      go test -race ./...
    )
    echo 'STEP Check Python documentation SDK and CLI'
    (
      cd sdk/python
      uv run --locked pytest
      uv run --locked ruff check
      uv run --locked ruff format --check
      uv run --locked ty check src
      uv build --out-dir "$RUNNER_TEMP/proa-docs-dist"
    )
    ;;
  rust)
    export SCCACHE_IDLE_TIMEOUT=0
    export GITHUB_OUTPUT="$RUNNER_TEMP/plan-outputs"
    echo 'STEP Select affected Rust packages'
    python3 scripts/rust_ci.py plan --plan "$RUNNER_TEMP/rust-ci-plan.json"
    for flag in cli cli-tests bindings rsjs; do grep -Fxq "$flag=true" "$GITHUB_OUTPUT"; done
    python3 -c 'import json,sys; assert json.load(open(sys.argv[1]))["full"]' "$RUNNER_TEMP/rust-ci-plan.json"
    echo 'STEP lint (rustfmt)'
    cargo fmt --all -- --check
    echo 'STEP clippy'
    python3 scripts/rust_ci.py clippy --plan "$RUNNER_TEMP/rust-ci-plan.json"
    echo 'STEP Check independent library feature sets'
    python3 scripts/rust_ci.py features --plan "$RUNNER_TEMP/rust-ci-plan.json"
    echo 'STEP Check quickstart examples against the workspace CLI'
    cargo build --locked --timings -p proa-cli --bin proa
    python3 scripts/check_quickstart.py \
      --cli "${CARGO_TARGET_DIR:-target}/debug/proa" \
      --source-only --work-dir "$RUNNER_TEMP/quickstart-workspace"
    echo 'STEP Lint workspace sources with the proa source linter'
    "${CARGO_TARGET_DIR:-target}/debug/proa" lint \
      proa_core/src \
      proa_stream/src \
      proa_framework/proa_framework_core/src \
      proa_framework/proa_framework_axum/src \
      proa_marketing/src \
      proa_cli/src/site_scaffold/templates \
      examples/webmcp-pizza
    echo 'STEP Check generated RSJS web bindings'
    cargo run --locked -p rsjs_web --bin rsjs-web-codegen -- --check
    echo 'STEP Test mounted RSJS query and mutation requests'
    node rsjs/runtime/rsjs-runtime.base-path.test.mjs
    echo 'STEP Test Proa editor adapters and LSP transport'
    corepack enable
    pnpm -C editors/lsp install --frozen-lockfile --ignore-scripts
    pnpm -C editors/vscode install --frozen-lockfile --ignore-scripts
    pnpm run editor:test
    PROA_TEST_LINT="$(realpath "${CARGO_TARGET_DIR:-target}/debug/proa")" pnpm -C editors/lsp test:lint
    echo 'STEP test (libraries)'
    python3 scripts/rust_ci.py libraries --plan "$RUNNER_TEMP/rust-ci-plan.json"
    echo 'STEP test (integration)'
    python3 scripts/rust_ci.py integration --plan "$RUNNER_TEMP/rust-ci-plan.json"
    echo 'STEP Check the reviewed HTML and Markdown content pair'
    cargo test --locked -p proa-cli --test content_coverage
    cargo run --locked -p proa-cli --bin proa -- lint proa_macros/tests/content_coverage.rs --include-tests \
      --deny render/content-coverage --deny render/content-coverage-unchecked \
      --deny render/content-omit-stale --deny render/content-omit-redundant \
      --deny render/content-omit-ambiguous --deny render/content-omit-unresolved --deny render/content-policy-invalid
    echo 'STEP Check RSJS conformance manifest and snapshots'
    node rsjs_conformance/report.mjs --check
    echo 'STEP Check package publication policy'
    python3 scripts/check_publish_policy.py
    ;;
  windows-cross-check)
    unset CARGO_PROFILE_TEST_DEBUG
    echo 'STEP Check Windows build-engine compilation'
    rustup target add x86_64-pc-windows-msvc
    cargo check --locked -p proa_build --lib --target x86_64-pc-windows-msvc
    ;;
  workflow-lint)
    export GITHUB_ENV="$RUNNER_TEMP/workflow-env"
    echo 'STEP Check first-party copyright headers'
    python3 scripts/test_copyright_headers.py
    python3 scripts/copyright_headers.py --check
    echo 'STEP Check the public repository boundary'
    python3 scripts/test_repository_boundary.py
    python3 scripts/check_repository_boundary.py
    echo 'STEP Install pinned actionlint'
    set -euo pipefail
    version=1.7.7
    checksum=023070a287cd8cccd71515fedc843f1985bf96c436b7effaecce67290e7e0757
    directory="$(mktemp -d)"
    archive="$directory/actionlint.tar.gz"
    # Release-asset downloads occasionally answer 504 from the runners;
    # retry the fetch, the checksum below still gates what runs.
    curl --fail --silent --show-error --location \
      --proto '=https' --tlsv1.2 \
      --retry 5 --retry-delay 5 --retry-all-errors \
      --output "$archive" \
      "https://github.com/rhysd/actionlint/releases/download/v${version}/actionlint_${version}_linux_amd64.tar.gz"
    printf '%s  %s\n' "$checksum" "$archive" | sha256sum --check --status
    tar -xzf "$archive" -C "$directory" actionlint
    echo "ACTIONLINT=$directory/actionlint" >> "$GITHUB_ENV"
    ACTIONLINT="$directory/actionlint"
    echo 'STEP Lint workflows and embedded shell'
    "$ACTIONLINT" -ignore SC2029
    echo 'STEP Test CLI binary distribution contract'
    python3 scripts/test_cli_binary_distribution.py
    python3 scripts/test_release_plz.py
    echo 'STEP Test the linked-acceptance path classifier'
    python3 scripts/test_linked_acceptance_paths.py
    python3 scripts/test_rust_ci.py
    echo 'STEP Test linked-acceptance shard isolation'
    python3 scripts/test_cli_acceptance_runner.py
    ;;
  deployment-tests)
    echo 'STEP Test deployment tooling'
    python3 scripts/test_build_workspace.py
    python3 scripts/test_origin_scaffold.py
    python3 scripts/test_registry_install.py
    TMPDIR="$RUNNER_TEMP" PYTHONPATH=deploy \
      python3 scripts/run_unittest_shards.py \
      --start-directory deploy \
      --pattern 'test_*.py' \
      --jobs 4
    ;;
  changes)
    export GITHUB_OUTPUT="$RUNNER_TEMP/classification"
    echo 'STEP Decide whether the linked acceptance suite applies'
    python3 scripts/linked_acceptance_paths.py
    ;;
  *) exit 2 ;;
esac
