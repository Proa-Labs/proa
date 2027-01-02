# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.4.9](https://github.com/Proa-Labs/proa/compare/proa_stream-v0.4.8...proa_stream-v0.4.9) - 2027-01-02

### Suspense scheduling

Independent sibling sections can use ordered slots in a buffered layout
response once page metadata is ready. They share the request loader and
retain their original render mode. This applies to both local and `Send`
render paths.

## [0.4.8](https://github.com/Proa-Labs/proa/compare/proa_stream-v0.4.7...proa_stream-v0.4.8) - 2027-01-01

### Run independent Suspense sections together

If a page asks for the price first and stock second, both requests can
start before the price is ready. In-order HTML still puts the price
before stock. Both delivery modes use the same scheduler. Within a
request, the data resolver shares a pending or completed load for the
same key. Ordered delivery limits how much work can run ahead of a
slow section.

## [0.4.7](https://github.com/Proa-Labs/proa/compare/proa_stream-v0.4.6...proa_stream-v0.4.7) - 2026-12-31

### Compatibility

This release uses `proa_core` 0.4.7. The streaming and Suspense APIs are
unchanged.

## [0.4.5](https://github.com/Proa-Labs/proa/compare/proa_stream-v0.4.4...proa_stream-v0.4.5) - 2026-12-25

### Other

- Validate streaming boundary markers and select the latest transport ([#190](https://github.com/Proa-Labs/proa/pull/190))

## [0.4.2](https://github.com/Proa-Labs/proa/compare/proa_stream-v0.4.1...proa_stream-v0.4.2) - 2026-11-27

### Other

- Clear Proa CLI and workspace manifest lint warnings ([#120](https://github.com/Proa-Labs/proa/pull/120))

## [0.4.0](https://github.com/Proa-Labs/proa/releases/tag/proa_stream-v0.4.0) - 2026-11-24

### Other

- Secure registry credentials, client responses, and renderer output ([#106](https://github.com/Proa-Labs/proa/pull/106))
- Upgrade Rust dependencies and retire React interop ([#107](https://github.com/Proa-Labs/proa/pull/107))
- Validate UTF-8 at the write and stop zero-filling render pages ([#83](https://github.com/Proa-Labs/proa/pull/83))
- Retire unused framework features and redundant tests ([#77](https://github.com/Proa-Labs/proa/pull/77))
- Cache Rust validation and standardize crates.io releases ([#68](https://github.com/Proa-Labs/proa/pull/68))
- Remove obsolete code and repair standalone site scaffolds ([#67](https://github.com/Proa-Labs/proa/pull/67))
- Markdown templates: automatic block spacing, one string body, no heading offsets ([#63](https://github.com/Proa-Labs/proa/pull/63))
- Brand New Metadata API Design ([#60](https://github.com/Proa-Labs/proa/pull/60))
- Reduce workspace compile times and isolate tooling engines ([#33](https://github.com/Proa-Labs/proa/pull/33))
