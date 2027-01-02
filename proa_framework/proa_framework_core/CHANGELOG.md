# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.4.9](https://github.com/Proa-Labs/proa/compare/proa_framework_core-v0.4.8...proa_framework_core-v0.4.9) - 2027-01-02

### Layout responses

When a shared layout stays mounted, independent Suspense sections can
start together once page metadata is ready. Proa collects their output in
document order and returns a single update, including the managed head.
The sections use the request's existing data loader.

## [0.4.8](https://github.com/Proa-Labs/proa/compare/proa_framework_core-v0.4.7...proa_framework_core-v0.4.8) - 2027-01-01

### Document delivery

Adapters can use `PageAgent::from_headers` to distinguish browsers,
known crawlers and assistants fetching a page for a person. An absent
or unknown user agent keeps browser behavior. Treat this as a display
preference only. Run the same access checks for every client.

In-order HTML can load independent Suspense sections concurrently while
keeping their output in document order.

## [0.4.7](https://github.com/Proa-Labs/proa/compare/proa_framework_core-v0.4.6...proa_framework_core-v0.4.7) - 2026-12-31

### Compatibility

This release tracks the Proa 0.4.7 renderer and streaming crates.
The framework core has no new public APIs in this patch.

## [0.4.6](https://github.com/Proa-Labs/proa/compare/proa_framework_core-v0.4.5...proa_framework_core-v0.4.6) - 2026-12-28

### Other

- Skip verified public layout bytes when rendering a different article
- Reuse verified public layout responses and prepare likely visits
- Share the layout navigation contract across server adapters
- Keep shared layouts mounted between Pages and update the routing guides ([#222](https://github.com/Proa-Labs/proa/pull/222))

## [0.4.5](https://github.com/Proa-Labs/proa/compare/proa_framework_core-v0.4.4...proa_framework_core-v0.4.5) - 2026-12-25

### Other

- Defer client navigation and separate HTML and JSON cache variants ([#191](https://github.com/Proa-Labs/proa/pull/191))

## [0.4.4](https://github.com/Proa-Labs/proa/compare/proa_framework_core-v0.4.3...proa_framework_core-v0.4.4) - 2026-12-15

### Other

- Stream async pages by default with RouteResponse::ssr ([#151](https://github.com/Proa-Labs/proa/pull/151))

## [0.4.2](https://github.com/Proa-Labs/proa/compare/proa_framework_core-v0.4.1...proa_framework_core-v0.4.2) - 2026-11-27

### Fixed

- *(framework)* default uncached documents to no-store, stream page-cached documents in order ([#127](https://github.com/Proa-Labs/proa/pull/127))
- *(framework)* let handlers await buffered renders and stop panicking on current-thread runtimes ([#125](https://github.com/Proa-Labs/proa/pull/125))

### Other

- Clear Proa CLI and workspace manifest lint warnings ([#120](https://github.com/Proa-Labs/proa/pull/120))

## [0.4.1](https://github.com/Proa-Labs/proa/compare/proa_framework_core-v0.4.0...proa_framework_core-v0.4.1) - 2026-11-26

### Other

- Defer render context work on Axum HTTP routes ([#111](https://github.com/Proa-Labs/proa/pull/111))

## [0.4.0](https://github.com/Proa-Labs/proa/releases/tag/proa_framework_core-v0.4.0) - 2026-11-24

### Added

- *(framework)* default the island manifest and add RouteResponse::render_to_bytes ([#76](https://github.com/Proa-Labs/proa/pull/76))

### Other

- Secure registry credentials, client responses, and renderer output ([#106](https://github.com/Proa-Labs/proa/pull/106))
- Upgrade Rust dependencies and retire React interop ([#107](https://github.com/Proa-Labs/proa/pull/107))
- Make the build output a complete, host-servable mirror of every asset URL ([#101](https://github.com/Proa-Labs/proa/pull/101))
- Add Rust project config and fingerprinted public assets ([#90](https://github.com/Proa-Labs/proa/pull/90))
- Validate UTF-8 at the write and stop zero-filling render pages ([#83](https://github.com/Proa-Labs/proa/pull/83))
- Retire unused framework features and redundant tests ([#77](https://github.com/Proa-Labs/proa/pull/77))
- Remove obsolete code and repair standalone site scaffolds ([#67](https://github.com/Proa-Labs/proa/pull/67))
- Markdown templates: automatic block spacing, one string body, no heading offsets ([#63](https://github.com/Proa-Labs/proa/pull/63))
- Make Markdown template slots Rust at every depth ([#61](https://github.com/Proa-Labs/proa/pull/61))
- Brand New Metadata API Design ([#60](https://github.com/Proa-Labs/proa/pull/60))
- Add builder-managed sitemaps and robots.txt endpoints ([#50](https://github.com/Proa-Labs/proa/pull/50))
- Reduce workspace compile times and isolate tooling engines ([#33](https://github.com/Proa-Labs/proa/pull/33))
- Support runtime base paths for application and island URLs ([#38](https://github.com/Proa-Labs/proa/pull/38))
