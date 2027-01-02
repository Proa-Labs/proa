# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.4.9](https://github.com/Proa-Labs/proa/compare/proa_framework_axum-v0.4.8...proa_framework_axum-v0.4.9) - 2027-01-02

### Layout navigation

For requests with `X-Proa-Client: layout`, independent Suspense sections
can now load together. The response remains one complete layout update.
Existing router registrations and `PageRoutes` implementations keep working.

## [0.4.8](https://github.com/Proa-Labs/proa/compare/proa_framework_axum-v0.4.7...proa_framework_axum-v0.4.8) - 2027-01-01

### Choose how a Page reaches the reader

A browser can show a loading message and replace it when the result
arrives. Under `Accept: */*`, `curl` and recognized crawlers such as
`Googlebot` now see the result in place. On `.page()`, `ChatGPT-User` and
`Claude-User` can get the authored Markdown when the request allows it.
Use `.page_html()` for HTML alone.

```rust
let routes = Router::new()
    .page("/", CatalogPage)
    .page("/products/{id}", ProductPage)
    .layout(Shop);

let app = FrameworkBuilder::new().with_routes(routes).try_build()?;
```

For a section that must also work with browser JavaScript off, call
`.stream_in_order()` after registering the Pages. This applies to HTML
document requests for those Pages. It leaves Markdown, shared-layout
visits and ordinary Axum handlers alone.

Use `.with_routes()` for a router containing Pages, ordinary handlers or
both. The existing `.with_dynamic_routes()` spelling still works. Custom
`PageRoutes` implementations do not need to add `stream_in_order`. The
option is available to Axum routers and types that can convert to and
from them.

## [0.4.7](https://github.com/Proa-Labs/proa/compare/proa_framework_axum-v0.4.6...proa_framework_axum-v0.4.7) - 2026-12-31

### Other

- Reduce per-request allocations in FrameworkBuilder and the Axum adapter
- Clear workspace and starter Clippy warnings and enforce both feature sets in CI

## [0.4.6](https://github.com/Proa-Labs/proa/compare/proa_framework_axum-v0.4.5...proa_framework_axum-v0.4.6) - 2026-12-28

### Other

- Build mounted record links from individual path segments
- Skip verified public layout bytes when rendering a different article
- Reuse verified public layout responses and prepare likely visits
- Share the layout navigation contract across server adapters
- Skip redundant route probes for known Pages and bound layout link scans
- Serve fingerprinted RSJS on marketing pages and trim first-load scripts
- Keep layouts mounted after streaming and fix RSJS memo and query updates ([#227](https://github.com/Proa-Labs/proa/pull/227))
- Keep the docs sidebar in place when a CDN appends a script ([#226](https://github.com/Proa-Labs/proa/pull/226))
- Let the router assign page and layout roles automatically ([#223](https://github.com/Proa-Labs/proa/pull/223))
- Keep shared layouts mounted between Pages and update the routing guides ([#222](https://github.com/Proa-Labs/proa/pull/222))
- Register Pages and layouts on Axum routers and migrate the Proa website ([#221](https://github.com/Proa-Labs/proa/pull/221))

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
