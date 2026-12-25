# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.4.0](https://github.com/Proa-Labs/proa/compare/rsjs_ir-v0.3.3...rsjs_ir-v0.4.0) - 2026-12-25

### Breaking changes

- Add `sse: None` to `QueryDecl` literals for queries without an event stream.
- Account for `MutationAccessor::IsCancelled` and `MutationAccessor::Progress`.
  Later variants have different numeric discriminants. Use the named variants.

### Other

- Guard client navigation and DOM attributes and validate JSON seeds ([#194](https://github.com/Proa-Labs/proa/pull/194))
- Add live RSJS queries and streaming mutations with Axum ([#185](https://github.com/Proa-Labs/proa/pull/185))

## [0.3.3](https://github.com/Proa-Labs/proa/compare/rsjs_ir-v0.3.2...rsjs_ir-v0.3.3) - 2026-11-29

### Other

- Land the 0.4.2 batch: #130, #133 to #144, and origin offline fonts ([#145](https://github.com/Proa-Labs/proa/pull/145))

## [0.3.2](https://github.com/Proa-Labs/proa/compare/rsjs_ir-v0.3.0...rsjs_ir-v0.3.2) - 2026-11-27

### Other

- Clear Proa CLI and workspace manifest lint warnings ([#120](https://github.com/Proa-Labs/proa/pull/120))

## [0.3.0](https://github.com/Proa-Labs/proa/releases/tag/rsjs_ir-v0.3.0) - 2026-11-24

### Other

- Secure registry credentials, client responses, and renderer output ([#106](https://github.com/Proa-Labs/proa/pull/106))
- Retire unused framework features and redundant tests ([#77](https://github.com/Proa-Labs/proa/pull/77))
- Remove obsolete code and repair standalone site scaffolds ([#67](https://github.com/Proa-Labs/proa/pull/67))
- Reduce workspace compile times and isolate tooling engines ([#33](https://github.com/Proa-Labs/proa/pull/33))
- Reduce warm rebuild latency with incremental descriptors and per-unit plan reuse ([#13](https://github.com/Proa-Labs/proa/pull/13))
