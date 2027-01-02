# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.4.4](https://github.com/Proa-Labs/proa/compare/rsjs-v0.4.3...rsjs-v0.4.4) - 2027-01-02

### Typed memos and integer comparisons

A memo holds a derived value. Adding the correct type to a counter could
produce an error saying the compiler found a `Signal<i64>`. The component
checker now accepts this annotation.

```rust
let count = rsjs::signal(0_i64);
let doubled: rsjs::Memo<i64> = rsjs::memo(|| count.get() * 2_i64);
```

If a client helper returns a `u32` through a memo, a comparison such as
`total.get() != 0_u32` can now provide the type. The compiler still
rejects mismatched types and writes to the memo. When an integer type
is ambiguous, annotate the memo where the value is computed or give
the literal a matching suffix.

## [0.4.3](https://github.com/Proa-Labs/proa/compare/rsjs-v0.4.2...rsjs-v0.4.3) - 2027-01-01

### Compatibility

Uses `proa_core` 0.4.8 and `rsjs_macros` 0.4.3. Existing islands need no
changes. Apps using the default Proa features can keep importing
`proa::rsjs`.

## [0.4.2](https://github.com/Proa-Labs/proa/compare/rsjs-v0.4.1...rsjs-v0.4.2) - 2026-12-31

### Other

- Render explicit true and false tokens for ARIA states in HTML

## [0.4.1](https://github.com/Proa-Labs/proa/compare/rsjs-v0.4.0...rsjs-v0.4.1) - 2026-12-28

### Other

- Keep layouts mounted after streaming and fix RSJS memo and query updates ([#227](https://github.com/Proa-Labs/proa/pull/227))
- Reuse compiled text layouts across RSJS updates ([#214](https://github.com/Proa-Labs/proa/pull/214))
- Link RSJS intervals and debounced event handlers ([#213](https://github.com/Proa-Labs/proa/pull/213))
- Reuse RSJS query seed lookups while the document is unchanged ([#216](https://github.com/Proa-Labs/proa/pull/216))
- Wait for derived values before rebinding RSJS query keys ([#211](https://github.com/Proa-Labs/proa/pull/211))
- Protect RSJS query writes from late responses and release inactive observers ([#209](https://github.com/Proa-Labs/proa/pull/209))
- Preserve focus and minimize DOM moves for keyed RSJS lists ([#212](https://github.com/Proa-Labs/proa/pull/212))
- Keep RSJS integer inputs, radio groups and form resets in sync ([#210](https://github.com/Proa-Labs/proa/pull/210))
- Compile the RSJS quick start and run the full runtime suite in CI ([#215](https://github.com/Proa-Labs/proa/pull/215))
- Route RSJS events by type and respect island boundaries ([#208](https://github.com/Proa-Labs/proa/pull/208))
- Keep RSJS islands responsive when a scheduled calculation fails ([#207](https://github.com/Proa-Labs/proa/pull/207))
- Keep RSJS integer IDs exact across signals, queries and mutations ([#206](https://github.com/Proa-Labs/proa/pull/206))
- Preserve Rust float precision across RSJS hydration and updates ([#62](https://github.com/Proa-Labs/proa/pull/62))

## [0.4.0](https://github.com/Proa-Labs/proa/compare/rsjs-v0.3.4...rsjs-v0.4.0) - 2026-12-25

### Other

- Guard client navigation and DOM attributes and validate JSON seeds ([#194](https://github.com/Proa-Labs/proa/pull/194))
- Apply one URL policy across rendered attributes, bindings and docs ([#188](https://github.com/Proa-Labs/proa/pull/188))
- Add live RSJS queries and streaming mutations with Axum ([#185](https://github.com/Proa-Labs/proa/pull/185))

### Added

- Subscribe to live query updates with `QueryOptions::refetch_on_sse` and stream mutation responses with progress and cancellation.

### Breaking changes

- Exhaustive matches on `ResponseKind` now need arms for `StreamText` and `EventStream`.

## [0.3.4](https://github.com/Proa-Labs/proa/compare/rsjs-v0.3.3...rsjs-v0.3.4) - 2026-12-15

### Other

- updated the following local packages: proa_core, proa_macros, rsjs_macros

## [0.3.3](https://github.com/Proa-Labs/proa/compare/rsjs-v0.3.2...rsjs-v0.3.3) - 2026-11-29

### Other

- Land the 0.4.2 batch: #130, #133 to #144, and origin offline fonts ([#145](https://github.com/Proa-Labs/proa/pull/145))

## [0.3.1](https://github.com/Proa-Labs/proa/compare/rsjs-v0.3.0...rsjs-v0.3.1) - 2026-11-26

### Other

- updated the following local packages: proa_core, proa_macros, rsjs_macros

## [0.3.0](https://github.com/Proa-Labs/proa/releases/tag/rsjs-v0.3.0) - 2026-11-24

### Added

- *(framework)* serve linked RSJS assets by default in FrameworkBuilder ([#104](https://github.com/Proa-Labs/proa/pull/104))

### Other

- Secure registry credentials, client responses, and renderer output ([#106](https://github.com/Proa-Labs/proa/pull/106))
- Make the build output a complete, host-servable mirror of every asset URL ([#101](https://github.com/Proa-Labs/proa/pull/101))
- DX improvements: metadata cx.url helpers, env PORT/HOST, live public assets, primitive renders, and docs search ([#97](https://github.com/Proa-Labs/proa/pull/97))
- Add Rust project config and fingerprinted public assets ([#90](https://github.com/Proa-Labs/proa/pull/90))
- Validate UTF-8 at the write and stop zero-filling render pages ([#83](https://github.com/Proa-Labs/proa/pull/83))
- Retire unused framework features and redundant tests ([#77](https://github.com/Proa-Labs/proa/pull/77))
- Clarify RSJS URL opt-in and request diagnostics ([#70](https://github.com/Proa-Labs/proa/pull/70))
- Make RSJS URL mounting explicit and support cx.url() ([#69](https://github.com/Proa-Labs/proa/pull/69))
- Remove obsolete code and repair standalone site scaffolds ([#67](https://github.com/Proa-Labs/proa/pull/67))
- Reduce workspace compile times and isolate tooling engines ([#33](https://github.com/Proa-Labs/proa/pull/33))
- Reduce warm rebuild latency with incremental descriptors and per-unit plan reuse ([#13](https://github.com/Proa-Labs/proa/pull/13))
- Support runtime base paths for application and island URLs ([#38](https://github.com/Proa-Labs/proa/pull/38))
