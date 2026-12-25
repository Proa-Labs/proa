# Reproduce a Rust CI failure

For **Build Proa library** in the [Tinian build](../.github/workflows/adze-proa-host.yml),
check out the failing commit and run this command from the repository root.

```sh
CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 cargo build --locked --package proa --lib
```

For **Rust lint and tests** in [regular CI](../.github/actions/rust-ci/action.yml),
find **Select affected Rust packages** and the first failing step. The
[Rust planner](../scripts/rust_ci.py) can repeat that phase.

## Repeat one phase

Check out the failing commit. From the repository root, use the
[pinned Rust toolchain](../rust-toolchain.toml) and Python 3. For example,
to repeat the library tests with the build settings used on Linux, run
the following in a shell outside GitHub Actions.

```sh
(
  set -eu
  export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
  plan=$(mktemp)
  trap 'rm "$plan"' EXIT
  python3 scripts/rust_ci.py plan --plan "$plan"
  python3 scripts/rust_ci.py libraries --plan "$plan"
)
```

Replace `libraries` with the phase that failed. The script prints each
Cargo command before running it.

| Step in the log | Phase |
| --- | --- |
| clippy | `clippy` |
| Check independent library feature sets | `features` |
| test (libraries) | `libraries` |
| test (integration) | `integration` |

A local plan uses the full workspace, as a push to `main` does. If a pull
request selected only affected packages, copy the printed Cargo command
from that run to match its narrower scope. See
[how CI selects packages](../scripts/README.md#rust-validation-in-ci).

## Compare two runs

Match the commit, phase, packages and feature flags first. An integration
phase can include a separate doctest command. Check which command failed
before rerunning a whole suite.

For a slow run, compare the phase duration with Cargo's `Finished` line.
Some tests compile example projects after the test binary starts.
The phase duration includes that work. Local cache contents and toolchains
inside those projects can affect the result.
