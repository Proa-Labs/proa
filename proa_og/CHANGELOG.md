# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.2.1](https://github.com/Proa-Labs/proa/compare/proa_og-v0.2.0...proa_og-v0.2.1) - 2026-12-31

### Other

- Clear workspace and starter Clippy warnings and enforce both feature sets in CI

## [0.2.0](https://github.com/Proa-Labs/proa/compare/proa_og-v0.1.4...proa_og-v0.2.0) - 2026-12-25

### Breaking changes

- Create GTK and WPE renderers on the process main thread and handle
  `OgImageError::WrongThread` in exhaustive matches. Native constructors
  must stay on the same thread even after an earlier renderer is dropped.
- Use `WpeRenderer::new()` instead of a struct literal. `WpeRenderer` no longer
  implements `Send` or `Sync`, including on stub builds.

### Other

- Keep GTK and WPE renderer construction on one thread ([#200](https://github.com/Proa-Labs/proa/pull/200))

## [0.1.4](https://github.com/Proa-Labs/proa/compare/proa_og-v0.1.3...proa_og-v0.1.4) - 2026-11-27

### Other

- Clear Proa CLI and workspace manifest lint warnings ([#120](https://github.com/Proa-Labs/proa/pull/120))

## [0.1.3](https://github.com/Proa-Labs/proa/releases/tag/proa_og-v0.1.3) - 2026-11-24

### Other

- Secure registry credentials, client responses, and renderer output ([#106](https://github.com/Proa-Labs/proa/pull/106))
- Upgrade Rust dependencies and retire React interop ([#107](https://github.com/Proa-Labs/proa/pull/107))
- Reduce workspace compile times and isolate tooling engines ([#33](https://github.com/Proa-Labs/proa/pull/33))
