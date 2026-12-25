# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
with exceptions to [Semantic Versioning](https://semver.org/spec/v2.0.0.html) called out below.

## [Unreleased]

## [0.4.5](https://github.com/Proa-Labs/proa/compare/proa-v0.4.4...proa-v0.4.5) - 2026-12-25

### Breaking changes

Cargo can select this patch for an existing `0.4` requirement. Two re-exported
enums have new variants. Update exhaustive matches before upgrading.

- Handle `StreamText` and `EventStream` in `proa::rsjs::ResponseKind` for streamed
  text and server-sent events.
- Handle `StringLimit { limit }` and `ValueLimit { limit }` in
  `proa::ir::EvalError` as evaluation budget errors. See the
  [evaluator limits](https://github.com/Proa-Labs/proa/blob/proa-v0.4.5/proa_ir/CHANGELOG.md).

Prefer the re-exports when possible. If you also depend directly on these
crates, align `rsjs` and its companion crates to 0.4.0, `proa_ir` to 0.3.0, and
the Proa rendering crates to 0.4.5. Check `cargo tree -d` for mixed versions
if two types with the same name fail to match. To defer the upgrade, keep
your previous lockfile and build with `--locked`. An exact pin on `proa` alone
can still allow updates to its dependencies.

## [0.4.3](https://github.com/Proa-Labs/proa/compare/proa-v0.4.2...proa-v0.4.3) - 2026-11-29

### Other

- Land the 0.4.2 batch: #130, #133 to #144, and origin offline fonts ([#145](https://github.com/Proa-Labs/proa/pull/145))

## [0.4.0](https://github.com/Proa-Labs/proa/releases/tag/proa-v0.4.0) - 2026-11-24

### Added

- expose RSJS through Proa and expand default features

### Other

- Upgrade Rust dependencies and retire React interop ([#107](https://github.com/Proa-Labs/proa/pull/107))
- Add the proa facade and migrate application entrypoints ([#79](https://github.com/Proa-Labs/proa/pull/79))
