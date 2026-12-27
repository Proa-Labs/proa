# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.3.0](https://github.com/Proa-Labs/proa/compare/proa_ir-v0.2.1...proa_ir-v0.3.0) - 2026-12-25

### Breaking changes

- Add `StringLimit { limit }` and `ValueLimit { limit }` to exhaustive matches
  on `EvalError`. Evaluation now limits individual strings to 1 MiB and
  charges up to 16 MiB for values across the evaluation, including inputs.
- The iteration budget now includes split parts, joined items and
  concatenation steps. Recheck custom `EvalBudget` settings.

### Other

- Escape JavaScript expression data and bound evaluator work ([#195](https://github.com/Proa-Labs/proa/pull/195))

## [0.2.1](https://github.com/Proa-Labs/proa/compare/proa_ir-v0.2.0...proa_ir-v0.2.1) - 2026-11-27

### Other

- Clear Proa CLI and workspace manifest lint warnings ([#120](https://github.com/Proa-Labs/proa/pull/120))

## [0.2.0](https://github.com/Proa-Labs/proa/releases/tag/proa_ir-v0.2.0) - 2026-11-24

### Other

- Upgrade Rust dependencies and retire React interop ([#107](https://github.com/Proa-Labs/proa/pull/107))
- Retire unused framework features and redundant tests ([#77](https://github.com/Proa-Labs/proa/pull/77))
- Remove obsolete code and repair standalone site scaffolds ([#67](https://github.com/Proa-Labs/proa/pull/67))
- Reduce workspace compile times and isolate tooling engines ([#33](https://github.com/Proa-Labs/proa/pull/33))
