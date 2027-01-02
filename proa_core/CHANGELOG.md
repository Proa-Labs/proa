# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.4.9](https://github.com/Proa-Labs/proa/compare/proa_core-v0.4.8...proa_core-v0.4.9) - 2027-01-02

### Error recovery during layout visits

When an error boundary is active in a buffered layout response, manual
flushes and nested Suspense sections keep output inside the boundary.
That lets a failed section be replaced without leaking partial markup.

## [0.4.8](https://github.com/Proa-Labs/proa/compare/proa_core-v0.4.7...proa_core-v0.4.8) - 2027-01-01

### Streaming

The renderer can give each Suspense section its own position in an
ordered stream. Later sections can start work while an earlier one is
waiting. Existing render components need no changes.

## [0.4.7](https://github.com/Proa-Labs/proa/compare/proa_core-v0.4.6...proa_core-v0.4.7) - 2026-12-31

### HTML rendering

Both `html!` and `html_sync!` preserve false and true values for ARIA
attributes such as `aria-expanded` and `aria-invalid`. When styling an
expanded control, change `[aria-expanded]` to `[aria-expanded="true"]`.
Native flags such as `disabled` still disappear when false. See the
[upgrade example](https://proa.so/docs/guides/accessibility#boolean-states-in-html-templates).

### Other

- Reduce per-request allocations in FrameworkBuilder and the Axum adapter
- Clear workspace and starter Clippy warnings and enforce both feature sets in CI

## [0.4.6](https://github.com/Proa-Labs/proa/compare/proa_core-v0.4.5...proa_core-v0.4.6) - 2026-12-28

### Other

- Build mounted record links from individual path segments
- Keep layouts mounted after streaming and fix RSJS memo and query updates ([#227](https://github.com/Proa-Labs/proa/pull/227))
- Let the router assign page and layout roles automatically ([#223](https://github.com/Proa-Labs/proa/pull/223))
- Register Pages and layouts on Axum routers and migrate the Proa website ([#221](https://github.com/Proa-Labs/proa/pull/221))

## [0.4.5](https://github.com/Proa-Labs/proa/compare/proa_core-v0.4.4...proa_core-v0.4.5) - 2026-12-25

### Breaking changes

The `dev_hot` module now uses `StaticManifest` and `StaticTemplate` from
`proa_ir` 0.3.0. Upgrade direct dependencies on `proa_ir` and use `proa`
0.4.5 when passing these values between crates. Older versions of the
same types are incompatible.

### Other

- Preserve inert Markdown labels and bound the standard loader cache ([#192](https://github.com/Proa-Labs/proa/pull/192))
- Apply one URL policy across rendered attributes, bindings and docs ([#188](https://github.com/Proa-Labs/proa/pull/188))
- Keep the reusable render buffer valid across suspended renders ([#187](https://github.com/Proa-Labs/proa/pull/187))

## [0.4.3](https://github.com/Proa-Labs/proa/compare/proa_core-v0.4.2...proa_core-v0.4.3) - 2026-11-29

### Other

- Land the 0.4.2 batch: #130, #133 to #144, and origin offline fonts ([#145](https://github.com/Proa-Labs/proa/pull/145))

## [0.4.2](https://github.com/Proa-Labs/proa/compare/proa_core-v0.4.1...proa_core-v0.4.2) - 2026-11-27

### Added

- *(core)* catch managed-head structure mistakes at build and lint time ([#123](https://github.com/Proa-Labs/proa/pull/123))

### Fixed

- *(framework)* default uncached documents to no-store, stream page-cached documents in order ([#127](https://github.com/Proa-Labs/proa/pull/127))

### Other

- Clear Proa CLI and workspace manifest lint warnings ([#120](https://github.com/Proa-Labs/proa/pull/120))

## [0.4.1](https://github.com/Proa-Labs/proa/compare/proa_core-v0.4.0...proa_core-v0.4.1) - 2026-11-26

### Other

- Defer render context work on Axum HTTP routes ([#111](https://github.com/Proa-Labs/proa/pull/111))

## [0.4.0](https://github.com/Proa-Labs/proa/releases/tag/proa_core-v0.4.0) - 2026-11-24

### Other

- Secure registry credentials, client responses, and renderer output ([#106](https://github.com/Proa-Labs/proa/pull/106))
- Upgrade Rust dependencies and retire React interop ([#107](https://github.com/Proa-Labs/proa/pull/107))
- Make the build output a complete, host-servable mirror of every asset URL ([#101](https://github.com/Proa-Labs/proa/pull/101))
- DX improvements: metadata cx.url helpers, env PORT/HOST, live public assets, primitive renders, and docs search ([#97](https://github.com/Proa-Labs/proa/pull/97))
- Fix P0 onboarding DX: shared Cargo targets, zero-flag build->start, md URL slots, and clean scaffold ([#92](https://github.com/Proa-Labs/proa/pull/92))
- Add Rust project config and fingerprinted public assets ([#90](https://github.com/Proa-Labs/proa/pull/90))
- Keep string conversion unchecked and check every write window
- Document write window limit and test UTF-8 rejection
- Harden render buffer UTF-8 conversion and write bounds
- Escape dynamic values in one pass ([#88](https://github.com/Proa-Labs/proa/pull/88))
- Check short escaped values a byte at a time before scanning with memchr ([#86](https://github.com/Proa-Labs/proa/pull/86))
- Copy short runtime-length text inline instead of calling memcpy ([#84](https://github.com/Proa-Labs/proa/pull/84))
- Validate UTF-8 at the write and stop zero-filling render pages ([#83](https://github.com/Proa-Labs/proa/pull/83))
- Retire unused framework features and redundant tests ([#77](https://github.com/Proa-Labs/proa/pull/77))
- Remove obsolete code and repair standalone site scaffolds ([#67](https://github.com/Proa-Labs/proa/pull/67))
- Markdown templates: automatic block spacing, one string body, no heading offsets ([#63](https://github.com/Proa-Labs/proa/pull/63))
- Make Markdown template slots Rust at every depth ([#61](https://github.com/Proa-Labs/proa/pull/61))
- Brand New Metadata API Design ([#60](https://github.com/Proa-Labs/proa/pull/60))
- record why components render directly into buffers ([#57](https://github.com/Proa-Labs/proa/pull/57))
- Reduce workspace compile times and isolate tooling engines ([#33](https://github.com/Proa-Labs/proa/pull/33))
- Reduce warm rebuild latency with incremental descriptors and per-unit plan reuse ([#13](https://github.com/Proa-Labs/proa/pull/13))
- Support runtime base paths for application and island URLs ([#38](https://github.com/Proa-Labs/proa/pull/38))
- Publish Proa libraries and CLI to crates.io ([#24](https://github.com/Proa-Labs/proa/pull/24))
