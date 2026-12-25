# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.4.5](https://github.com/Proa-Labs/proa/compare/proa_framework_axum-v0.4.4...proa_framework_axum-v0.4.5) - 2026-12-25

### Other

- Bound HTTP connection handling and enforce CSP and origin checks ([#189](https://github.com/Proa-Labs/proa/pull/189))
- Defer client navigation and separate HTML and JSON cache variants ([#191](https://github.com/Proa-Labs/proa/pull/191))
- Add live RSJS queries and streaming mutations with Axum ([#185](https://github.com/Proa-Labs/proa/pull/185))

## [0.4.4](https://github.com/Proa-Labs/proa/compare/proa_framework_axum-v0.4.3...proa_framework_axum-v0.4.4) - 2026-12-15

### Other

- Compare warm Rust CI runs with Cargo and nextest ([#159](https://github.com/Proa-Labs/proa/pull/159))
- Wait for every asset reader before publishing test generations ([#167](https://github.com/Proa-Labs/proa/pull/167))
- Stream async pages by default with RouteResponse::ssr ([#151](https://github.com/Proa-Labs/proa/pull/151))

## [0.4.3](https://github.com/Proa-Labs/proa/compare/proa_framework_axum-v0.4.2...proa_framework_axum-v0.4.3) - 2026-11-29

### Other

- Land the 0.4.2 batch: #130, #133 to #144, and origin offline fonts ([#145](https://github.com/Proa-Labs/proa/pull/145))

## [0.4.2](https://github.com/Proa-Labs/proa/compare/proa_framework_axum-v0.4.1...proa_framework_axum-v0.4.2) - 2026-11-27

### Fixed

- *(framework)* default uncached documents to no-store, stream page-cached documents in order ([#127](https://github.com/Proa-Labs/proa/pull/127))
- *(framework)* let handlers await buffered renders and stop panicking on current-thread runtimes ([#125](https://github.com/Proa-Labs/proa/pull/125))

### Other

- Clear Proa CLI and workspace manifest lint warnings ([#120](https://github.com/Proa-Labs/proa/pull/120))

## [0.4.1](https://github.com/Proa-Labs/proa/compare/proa_framework_axum-v0.4.0...proa_framework_axum-v0.4.1) - 2026-11-26

### Other

- Drop reqwest and rustls from proa_framework_axum runtime dependencies ([#113](https://github.com/Proa-Labs/proa/pull/113))
- Defer render context work on Axum HTTP routes ([#111](https://github.com/Proa-Labs/proa/pull/111))

## [0.4.0](https://github.com/Proa-Labs/proa/releases/tag/proa_framework_axum-v0.4.0) - 2026-11-24

### Added

- *(framework)* serve linked RSJS assets by default in FrameworkBuilder ([#104](https://github.com/Proa-Labs/proa/pull/104))
- *(framework)* default the island manifest and add RouteResponse::render_to_bytes ([#76](https://github.com/Proa-Labs/proa/pull/76))

### Fixed

- *(axum)* follow up on the Axum 0.8 upgrade ([#108](https://github.com/Proa-Labs/proa/pull/108))

### Other

- Secure registry credentials, client responses, and renderer output ([#106](https://github.com/Proa-Labs/proa/pull/106))
- Upgrade Rust dependencies and retire React interop ([#107](https://github.com/Proa-Labs/proa/pull/107))
- Make the build output a complete, host-servable mirror of every asset URL ([#101](https://github.com/Proa-Labs/proa/pull/101))
- Bundle the public asset catalog beside the exported executable ([#100](https://github.com/Proa-Labs/proa/pull/100))
- DX improvements: metadata cx.url helpers, env PORT/HOST, live public assets, primitive renders, and docs search ([#97](https://github.com/Proa-Labs/proa/pull/97))
- Add Rust project config and fingerprinted public assets ([#90](https://github.com/Proa-Labs/proa/pull/90))
- Validate UTF-8 at the write and stop zero-filling render pages ([#83](https://github.com/Proa-Labs/proa/pull/83))
- Retire unused framework features and redundant tests ([#77](https://github.com/Proa-Labs/proa/pull/77))
- Remove obsolete code and repair standalone site scaffolds ([#67](https://github.com/Proa-Labs/proa/pull/67))
- Markdown templates: automatic block spacing, one string body, no heading offsets ([#63](https://github.com/Proa-Labs/proa/pull/63))
- Brand New Metadata API Design ([#60](https://github.com/Proa-Labs/proa/pull/60))
- Add builder-managed sitemaps and robots.txt endpoints ([#50](https://github.com/Proa-Labs/proa/pull/50))
- Reduce workspace compile times and isolate tooling engines ([#33](https://github.com/Proa-Labs/proa/pull/33))
- Support runtime base paths for application and island URLs ([#38](https://github.com/Proa-Labs/proa/pull/38))
