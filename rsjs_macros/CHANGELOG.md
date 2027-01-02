# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.4.4](https://github.com/Proa-Labs/proa/compare/rsjs_macros-v0.4.3...rsjs_macros-v0.4.4) - 2027-01-02

### Component checks

The server-side check for an annotated memo now uses `Memo<T>`. Integer
comparisons can retain the type of a client helper's result across memo
reads. Rust still checks the helper signature. Assignments to read-only
memos and comparisons across incompatible integer types remain errors.

## [0.4.3](https://github.com/Proa-Labs/proa/compare/rsjs_macros-v0.4.2...rsjs_macros-v0.4.3) - 2027-01-01

### Compatibility

The macro tests use `proa_core` and `proa_macros` 0.4.8. The syntax for
declaring an island or a client helper is unchanged.

## [0.4.2](https://github.com/Proa-Labs/proa/compare/rsjs_macros-v0.4.1...rsjs_macros-v0.4.2) - 2026-12-31

### Other

- Share focus checks for hidden controls, editors and listbox options
- Show Proa diagnostics at the offending source and preserve multiple template errors
- Respect delegated keyboard controls and let readers skip repeated navigation
- Catch unnamed controls and keyboard gaps in Proa templates
- Clear workspace and starter Clippy warnings and enforce both feature sets in CI

## [0.4.1](https://github.com/Proa-Labs/proa/compare/rsjs_macros-v0.4.0...rsjs_macros-v0.4.1) - 2026-12-28

### Other

- Keep layouts mounted after streaming and fix RSJS memo and query updates ([#227](https://github.com/Proa-Labs/proa/pull/227))
- Explain RSJS components from the last successful linked build ([#217](https://github.com/Proa-Labs/proa/pull/217))
- Link RSJS intervals and debounced event handlers ([#213](https://github.com/Proa-Labs/proa/pull/213))
- Wait for derived values before rebinding RSJS query keys ([#211](https://github.com/Proa-Labs/proa/pull/211))
- Keep RSJS integer inputs, radio groups and form resets in sync ([#210](https://github.com/Proa-Labs/proa/pull/210))
- Keep RSJS integer IDs exact across signals, queries and mutations ([#206](https://github.com/Proa-Labs/proa/pull/206))
- Preserve Rust float precision across RSJS hydration and updates ([#62](https://github.com/Proa-Labs/proa/pull/62))

## [0.4.0](https://github.com/Proa-Labs/proa/compare/rsjs_macros-v0.3.4...rsjs_macros-v0.4.0) - 2026-12-25

### Other

- Guard client navigation and DOM attributes and validate JSON seeds ([#194](https://github.com/Proa-Labs/proa/pull/194))
- Add live RSJS queries and streaming mutations with Axum ([#185](https://github.com/Proa-Labs/proa/pull/185))

## [0.3.4](https://github.com/Proa-Labs/proa/compare/rsjs_macros-v0.3.3...rsjs_macros-v0.3.4) - 2026-12-15

### Other

- updated the following local packages: proa_core, proa_macros

## [0.3.3](https://github.com/Proa-Labs/proa/compare/rsjs_macros-v0.3.2...rsjs_macros-v0.3.3) - 2026-11-29

### Other

- Land the 0.4.2 batch: #130, #133 to #144, and origin offline fonts ([#145](https://github.com/Proa-Labs/proa/pull/145))

## [0.3.2](https://github.com/Proa-Labs/proa/compare/rsjs_macros-v0.3.1...rsjs_macros-v0.3.2) - 2026-11-27

### Fixed

- *(lint)* let documented RSJS islands pass the proa build check ([#124](https://github.com/Proa-Labs/proa/pull/124))

### Other

- Clear Proa CLI and workspace manifest lint warnings ([#120](https://github.com/Proa-Labs/proa/pull/120))

## [0.3.1](https://github.com/Proa-Labs/proa/compare/rsjs_macros-v0.3.0...rsjs_macros-v0.3.1) - 2026-11-26

### Other

- updated the following local packages: proa_core, proa_macros

## [0.3.0](https://github.com/Proa-Labs/proa/releases/tag/rsjs_macros-v0.3.0) - 2026-11-24

### Added

- expose RSJS through Proa and expand default features

### Fixed

- *(rsjs)* resolve browser-read placeholders through the facade and keep rewritten path spans
- *(rsjs)* compile linked lookups for unused components ([#41](https://github.com/Proa-Labs/proa/pull/41))

### Other

- Secure registry credentials, client responses, and renderer output ([#106](https://github.com/Proa-Labs/proa/pull/106))
- Upgrade Rust dependencies and retire React interop ([#107](https://github.com/Proa-Labs/proa/pull/107))
- DX improvements: metadata cx.url helpers, env PORT/HOST, live public assets, primitive renders, and docs search ([#97](https://github.com/Proa-Labs/proa/pull/97))
- Add Rust project config and fingerprinted public assets ([#90](https://github.com/Proa-Labs/proa/pull/90))
- Add the proa facade and migrate application entrypoints ([#79](https://github.com/Proa-Labs/proa/pull/79))
- Retire unused framework features and redundant tests ([#77](https://github.com/Proa-Labs/proa/pull/77))
- Clarify RSJS URL opt-in and request diagnostics ([#70](https://github.com/Proa-Labs/proa/pull/70))
- Make RSJS URL mounting explicit and support cx.url() ([#69](https://github.com/Proa-Labs/proa/pull/69))
- Remove obsolete code and repair standalone site scaffolds ([#67](https://github.com/Proa-Labs/proa/pull/67))
- Brand New Metadata API Design ([#60](https://github.com/Proa-Labs/proa/pull/60))
- Add builder-managed sitemaps and robots.txt endpoints ([#50](https://github.com/Proa-Labs/proa/pull/50))
- Reduce workspace compile times and isolate tooling engines ([#33](https://github.com/Proa-Labs/proa/pull/33))
- Reduce warm rebuild latency with incremental descriptors and per-unit plan reuse ([#13](https://github.com/Proa-Labs/proa/pull/13))
- Support runtime base paths for application and island URLs ([#38](https://github.com/Proa-Labs/proa/pull/38))
- Publish Proa libraries and CLI to crates.io ([#24](https://github.com/Proa-Labs/proa/pull/24))
