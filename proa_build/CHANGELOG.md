# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.3.5](https://github.com/Proa-Labs/proa/compare/proa_build-v0.3.4...proa_build-v0.3.5) - 2027-01-02

### Compatibility

Uses the RSJS compiler data structures and transport crates from 0.4.4.

## [0.3.4](https://github.com/Proa-Labs/proa/compare/proa_build-v0.3.3...proa_build-v0.3.4) - 2026-12-31

### Other

- Show Proa diagnostics at the offending source and preserve multiple template errors

## [0.3.3](https://github.com/Proa-Labs/proa/compare/proa_build-v0.3.2...proa_build-v0.3.3) - 2026-12-28

### Other

- Accept owned RSJS signals and point missing helper types to their declarations
- Keep layouts mounted after streaming and fix RSJS memo and query updates ([#227](https://github.com/Proa-Labs/proa/pull/227))
- Explain RSJS components from the last successful linked build ([#217](https://github.com/Proa-Labs/proa/pull/217))
- Link RSJS intervals and debounced event handlers ([#213](https://github.com/Proa-Labs/proa/pull/213))
- Wait for derived values before rebinding RSJS query keys ([#211](https://github.com/Proa-Labs/proa/pull/211))
- Compile the RSJS quick start and run the full runtime suite in CI ([#215](https://github.com/Proa-Labs/proa/pull/215))

## [0.3.2](https://github.com/Proa-Labs/proa/compare/proa_build-v0.3.1...proa_build-v0.3.2) - 2026-12-25

### Breaking changes

If you use the linked build API from Rust, upgrade direct dependencies
on `rsjs_ir` and `rsjs_transport` to 0.4.0. The public pipeline types now
use these versions, including `LinkedCargoRequest::invocation`.

### Other

- Let proa check and dev snapshot ELF binaries on NixOS ([#203](https://github.com/Proa-Labs/proa/pull/203))
- Validate snapshot loader paths and share portable descriptor checks ([#193](https://github.com/Proa-Labs/proa/pull/193))
- Add live RSJS queries and streaming mutations with Axum ([#185](https://github.com/Proa-Labs/proa/pull/185))
- Reuse matching native Rust libraries and verify environment reads across RSJS passes ([#180](https://github.com/Proa-Labs/proa/pull/180))
- Keep macOS debug bundles in the Cargo target when snapshotting linked builds ([#179](https://github.com/Proa-Labs/proa/pull/179))
- Reuse ordinary Rust libraries across RSJS compiler passes ([#178](https://github.com/Proa-Labs/proa/pull/178))

## [0.3.1](https://github.com/Proa-Labs/proa/compare/proa_build-v0.3.0...proa_build-v0.3.1) - 2026-12-15

### Other

- Reuse the Rust config runtime across independent Proa projects ([#162](https://github.com/Proa-Labs/proa/pull/162))

## [0.3.0](https://github.com/Proa-Labs/proa/compare/proa_build-v0.2.1...proa_build-v0.3.0) - 2026-11-29

### Other

- Land the 0.4.2 batch: #130, #133 to #144, and origin offline fonts ([#145](https://github.com/Proa-Labs/proa/pull/145))

## [0.2.1](https://github.com/Proa-Labs/proa/compare/proa_build-v0.2.0...proa_build-v0.2.1) - 2026-11-27

### Other

- Clear Proa CLI and workspace manifest lint warnings ([#120](https://github.com/Proa-Labs/proa/pull/120))

## [0.2.0](https://github.com/Proa-Labs/proa/compare/proa_build-v0.1.0...proa_build-v0.2.0) - 2026-11-26

### Other

- Speed up proa dev HMR (3.5s -> 1.7s) and cut proa-rsjs disk usage by 69% ([#114](https://github.com/Proa-Labs/proa/pull/114))

## [0.1.0](https://github.com/Proa-Labs/proa/releases/tag/proa_build-v0.1.0) - 2026-11-24

### Fixed

- *(deploy)* prune marketing Cloud Build cache to prevent ENOSPC ([#105](https://github.com/Proa-Labs/proa/pull/105))

### Other

- Upgrade Rust dependencies and retire React interop ([#107](https://github.com/Proa-Labs/proa/pull/107))
- Improve P1 onboarding DX: persistent config cache, fast public/CSS dev reload, Markdown alt coverage, and scaffold cleanup ([#94](https://github.com/Proa-Labs/proa/pull/94))
- Fix P0 onboarding DX: shared Cargo targets, zero-flag build->start, md URL slots, and clean scaffold ([#92](https://github.com/Proa-Labs/proa/pull/92))
- Add Rust project config and fingerprinted public assets ([#90](https://github.com/Proa-Labs/proa/pull/90))
- Remove obsolete code and repair standalone site scaffolds ([#67](https://github.com/Proa-Labs/proa/pull/67))
- Fix Windows linked builds and add portability coverage ([#46](https://github.com/Proa-Labs/proa/pull/46))
- Reduce workspace compile times and isolate tooling engines ([#33](https://github.com/Proa-Labs/proa/pull/33))
