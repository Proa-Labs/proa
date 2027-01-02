# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.2.9](https://github.com/Proa-Labs/proa/compare/proa-cli-v0.2.8...proa-cli-v0.2.9) - 2027-01-02

### Keep a shared project header between generated pages

Previously, generating the list and detail pages below added two separate
layout registrations. Opening an issue could reset a menu in the project header.
For a site with Markdown enabled, run these commands. Omit `--markdown` on
an HTML-only site.

```sh
proa generate layout workspace --section
proa generate page issues --layout workspace --markdown
proa generate page 'issues/{id}' --layout workspace --markdown
```

The generator now extends one matching section in the managed page list.
Each page keeps its own Markdown choice. Older versions could create two
groups for the same layout. If the generator finds multiple matching groups
or custom middleware around the target, it stops before writing and explains
how to place the page manually. Check the paths and access rules before
combining existing groups.

New sites use Proa 0.4.9. The [Testing guide](https://proa.so/docs/guides/testing)
shows how to exercise the router generated under `src/app/`.

## [0.2.8](https://github.com/Proa-Labs/proa/compare/proa-cli-v0.2.7...proa-cli-v0.2.8) - 2027-01-01

### Start a site with the new router

All five starters target Proa 0.4.8. The generated `src/app/mod.rs` passes
the router to `FrameworkBuilder` with `.with_routes(router)`. Apps that
already use `.with_dynamic_routes(router)` can keep it.

```sh
proa new site storefront --template minimal
```

### Use the ORIGIN starter with a keyboard

The Markdown dialog has an accessible name. Its controls stay reachable
at high zoom, with one scroll area at 400%. Copying Markdown or a command
reports success or explains how to copy it manually.

## [0.2.7](https://github.com/Proa-Labs/proa/compare/proa-cli-v0.2.6...proa-cli-v0.2.7) - 2026-12-31

### Inspect a finding in context

Run `proa lint --min-severity info src` to include informational checks.
For example, an empty alternative marks a decorative image, but a separate
ARIA name may still get announced. The CLI points to the conflicting name.

```console
info[a11y/decorative-image-name]: this image combines an empty alt with an ARIA name
 --> src/lib.rs:3:51
  |
3 |         <img src="/divider.svg" alt="" aria-label="Divider" />
  |                                                   ^^^^^^^^^
  |
  = help: Check the rendered name. For decoration, remove the naming attribute. For meaningful images, describe their purpose in alt (WCAG 1.1.1).
```

An informational finding does not fail lint. Review the
[accessibility checks and their limits](https://proa.so/docs/guides/accessibility).

### Other

- Show Proa diagnostics at the offending source and preserve multiple template errors
- Underline each Proa lint finding at its source location
- Catch unnamed controls and keyboard gaps in Proa templates
- Use Proa's default RSJS exports in the guides and ORIGIN starter
- Clear workspace and starter Clippy warnings and enforce both feature sets in CI

## [0.2.6](https://github.com/Proa-Labs/proa/compare/proa-cli-v0.2.5...proa-cli-v0.2.6) - 2026-12-28

### Other

- Start exported binaries from directories without a Proa project
- Keep generated modules together and make the async starter ready for Suspense
- Accept owned RSJS signals and point missing helper types to their declarations
- Keep layouts mounted after streaming and fix RSJS memo and query updates ([#227](https://github.com/Proa-Labs/proa/pull/227))
- Use the app/ page router in every new Proa site ([#224](https://github.com/Proa-Labs/proa/pull/224))
- Register Pages and layouts on Axum routers and migrate the Proa website ([#221](https://github.com/Proa-Labs/proa/pull/221))
- Report RSJS module requests and response sizes by route from a local HAR ([#219](https://github.com/Proa-Labs/proa/pull/219))
- Explain RSJS components from the last successful linked build ([#217](https://github.com/Proa-Labs/proa/pull/217))
- Link RSJS intervals and debounced event handlers ([#213](https://github.com/Proa-Labs/proa/pull/213))
- Isolate linked Cargo artifacts across workspaces sharing a target directory ([#218](https://github.com/Proa-Labs/proa/pull/218))
- Preserve Rust float precision across RSJS hydration and updates ([#62](https://github.com/Proa-Labs/proa/pull/62))

### Added

- `proa rsjs bytes <capture.har>` reports recorded RSJS response sizes per
  document path, with `--route` and `--json` options.

### Changed

- `proa site inspect / --json` now returns `"unmeasured"` for `clientJavaScript`.
  Scripts matching `"none"` should handle the new value. The route registry
  alone cannot determine which JavaScript a browser loads.

## [0.2.5](https://github.com/Proa-Labs/proa/compare/proa-cli-v0.2.4...proa-cli-v0.2.5) - 2026-12-25

### Breaking changes

If you use the linked build API from Rust, upgrade direct dependencies
on `rsjs_ir` and `rsjs_transport` to 0.4.0. The public pipeline types now
use these versions, including `LinkedCargoRequest::invocation`.

### Other

- Constrain CLI update origins and destructive database operations ([#197](https://github.com/Proa-Labs/proa/pull/197))
- Reuse matching native Rust libraries and verify environment reads across RSJS passes ([#180](https://github.com/Proa-Labs/proa/pull/180))
- Keep macOS debug bundles in the Cargo target when snapshotting linked builds ([#179](https://github.com/Proa-Labs/proa/pull/179))
- Reuse ordinary Rust libraries across RSJS compiler passes ([#178](https://github.com/Proa-Labs/proa/pull/178))

## [0.2.4](https://github.com/Proa-Labs/proa/compare/proa-cli-v0.2.3...proa-cli-v0.2.4) - 2026-12-15

### Other

- Reuse the Rust config runtime across independent Proa projects ([#162](https://github.com/Proa-Labs/proa/pull/162))
- Apply the Calm reading design to the docs and blog ([#153](https://github.com/Proa-Labs/proa/pull/153))
- Stream async pages by default with RouteResponse::ssr ([#151](https://github.com/Proa-Labs/proa/pull/151))
- Support the free Apache-2.0 UI catalog in the Proa CLI ([#149](https://github.com/Proa-Labs/proa/pull/149))

## [0.2.3](https://github.com/Proa-Labs/proa/compare/proa-cli-v0.2.2...proa-cli-v0.2.3) - 2026-11-29

### Other

- *(cli)* read the full error chain in the linked diagnostic assertions ([#147](https://github.com/Proa-Labs/proa/pull/147))
- Land the 0.4.2 batch: #130, #133 to #144, and origin offline fonts ([#145](https://github.com/Proa-Labs/proa/pull/145))

## [0.2.2](https://github.com/Proa-Labs/proa/compare/proa-cli-v0.2.1...proa-cli-v0.2.2) - 2026-11-27

### Fixed

- *(framework)* default uncached documents to no-store, stream page-cached documents in order ([#127](https://github.com/Proa-Labs/proa/pull/127))
- *(cli)* make fresh sites deployable and opt them into managed head ([#126](https://github.com/Proa-Labs/proa/pull/126))

### Other

- Clear Proa CLI and workspace manifest lint warnings ([#120](https://github.com/Proa-Labs/proa/pull/120))

## [0.2.1](https://github.com/Proa-Labs/proa/compare/proa-cli-v0.2.0...proa-cli-v0.2.1) - 2026-11-26

### Fixed

- *(cli)* ship Intel macOS release archives ([#117](https://github.com/Proa-Labs/proa/pull/117))

### Other

- Add Linux arm64 & Windows CLI releases, honor --to on source fallback, and speed up proa ui add ([#116](https://github.com/Proa-Labs/proa/pull/116))
- Speed up proa dev HMR (3.5s -> 1.7s) and cut proa-rsjs disk usage by 69% ([#114](https://github.com/Proa-Labs/proa/pull/114))
- Polish 0.4.1 onboarding: macOS arm64 CLI release, quieter installer/UI DX, and code-first docs fixes ([#112](https://github.com/Proa-Labs/proa/pull/112))

## [0.2.0](https://github.com/Proa-Labs/proa/compare/proa-cli-v0.1.3...proa-cli-v0.2.0) - 2026-11-24

### Added

- *(framework)* serve linked RSJS assets by default in FrameworkBuilder ([#104](https://github.com/Proa-Labs/proa/pull/104))
- *(framework)* default the island manifest and add RouteResponse::render_to_bytes ([#76](https://github.com/Proa-Labs/proa/pull/76))

### Fixed

- Generated pages, components, and layouts pass the formatting check during `proa build`, including Markdown components with children.
- *(axum)* follow up on the Axum 0.8 upgrade ([#108](https://github.com/Proa-Labs/proa/pull/108))
- generate application modules through the Proa facade ([#82](https://github.com/Proa-Labs/proa/pull/82))
- *(cli)* wait for dev readiness before opening browser ([#28](https://github.com/Proa-Labs/proa/pull/28))

### Other

- Secure registry credentials, client responses, and renderer output ([#106](https://github.com/Proa-Labs/proa/pull/106))
- Upgrade Rust dependencies and retire React interop ([#107](https://github.com/Proa-Labs/proa/pull/107))
- Make the build output a complete, host-servable mirror of every asset URL ([#101](https://github.com/Proa-Labs/proa/pull/101))
- Bundle the public asset catalog beside the exported executable ([#100](https://github.com/Proa-Labs/proa/pull/100))
- Improve proa ui CLI DX and extend asset-URL / missing-public-file lints ([#98](https://github.com/Proa-Labs/proa/pull/98))
- Polish P2 DX: expression-anchored macro hints, idiomatic home Markdown, single asset mount, and no rust-toolchain pin ([#96](https://github.com/Proa-Labs/proa/pull/96))
- DX improvements: metadata cx.url helpers, env PORT/HOST, live public assets, primitive renders, and docs search ([#97](https://github.com/Proa-Labs/proa/pull/97))
- Improve P1 onboarding DX: persistent config cache, fast public/CSS dev reload, Markdown alt coverage, and scaffold cleanup ([#94](https://github.com/Proa-Labs/proa/pull/94))
- Fix P0 onboarding DX: shared Cargo targets, zero-flag build->start, md URL slots, and clean scaffold ([#92](https://github.com/Proa-Labs/proa/pull/92))
- Add Rust project config and fingerprinted public assets ([#90](https://github.com/Proa-Labs/proa/pull/90))
- Validate UTF-8 at the write and stop zero-filling render pages ([#83](https://github.com/Proa-Labs/proa/pull/83))
- Add the proa facade and migrate application entrypoints ([#79](https://github.com/Proa-Labs/proa/pull/79))
- Retire unused framework features and redundant tests ([#77](https://github.com/Proa-Labs/proa/pull/77))
- Cache Rust validation and standardize crates.io releases ([#68](https://github.com/Proa-Labs/proa/pull/68))
- Make RSJS URL mounting explicit and support cx.url() ([#69](https://github.com/Proa-Labs/proa/pull/69))
- Remove content_part and infer content coverage from inputs ([#66](https://github.com/Proa-Labs/proa/pull/66))
- Remove obsolete code and repair standalone site scaffolds ([#67](https://github.com/Proa-Labs/proa/pull/67))
- Add team page and footer navigation ([#65](https://github.com/Proa-Labs/proa/pull/65))
- Markdown templates: automatic block spacing, one string body, no heading offsets ([#63](https://github.com/Proa-Labs/proa/pull/63))
- Make Markdown template slots Rust at every depth ([#61](https://github.com/Proa-Labs/proa/pull/61))
- Brand New Metadata API Design ([#60](https://github.com/Proa-Labs/proa/pull/60))
- Add installation-aware proa update with versioned standalone bundles ([#49](https://github.com/Proa-Labs/proa/pull/49))
- Add builder-managed sitemaps and robots.txt endpoints ([#50](https://github.com/Proa-Labs/proa/pull/50))
- Fix Windows linked builds and add portability coverage ([#46](https://github.com/Proa-Labs/proa/pull/46))
- Show live Proa lint diagnostics in VS Code and LSP editors ([#45](https://github.com/Proa-Labs/proa/pull/45))
- Reduce workspace compile times and isolate tooling engines ([#33](https://github.com/Proa-Labs/proa/pull/33))
- Reduce warm rebuild latency with incremental descriptors and per-unit plan reuse ([#13](https://github.com/Proa-Labs/proa/pull/13))
- Support runtime base paths for application and island URLs ([#38](https://github.com/Proa-Labs/proa/pull/38))
- Align website and docs with Proa's multi-target interface positioning ([#31](https://github.com/Proa-Labs/proa/pull/31))
