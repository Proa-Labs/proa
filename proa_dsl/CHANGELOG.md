# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.2.4](https://github.com/Proa-Labs/proa/compare/proa_dsl-v0.2.3...proa_dsl-v0.2.4) - 2026-12-31

### Other

- Refine accessibility checks for shared IDs, image names and disabled controls
- Recognize native listbox options and check hover actions on media players
- Respect inline CSS and native option tab stops in keyboard checks
- Merge branch 'main' into fix/wcag-keyboard-interactions
- Match wrapping labels to their actual controls and catch unnamed icons
- Merge branch 'main' into fix/wcag-image-alternatives
- Catch competing table header IDs and report cycles independently of scope
- Merge branch 'main' into fix/wcag-table-headers
- Merge branch 'main' into fix/wcag-document-language
- Merge branch 'main' into fix/wcag-aria-roles
- Preserve keyboard handling through grouped option labels
- Recognize generated options and share keyboard checks on option labels
- Require a visible focus target when a list handles keys for its options
- Share focus checks for hidden controls, editors and listbox options
- Distinguish combobox values and decorative icons from accessible names
- Catch nested Tab stops and flag mouse-only actions and unreachable keys
- Check image button alternatives and flag empty label references
- Keep glyphs and alignment marks in MathML when detecting page titles
- Respect ordered role fallbacks when checking tables and header cells
- Keep text-only fallback content out of page title inference
- Check table header references, scope and simple column associations
- Check page and passage language tags offline and flag missing page titles
- Clarify published and draft ARIA guidance for explicit form and table roles
- Check ARIA roles, names and states and label the showcase panels
- Flag zoom restrictions, reading deadlines and media without usable controls
- Show Proa diagnostics at the offending source and preserve multiple template errors
- Respect delegated keyboard controls and let readers skip repeated navigation
- Check editor and fieldset focus correctly and link the accessibility standards
- Catch unnamed controls and keyboard gaps in Proa templates
- Clear workspace and starter Clippy warnings and enforce both feature sets in CI

## [0.2.3](https://github.com/Proa-Labs/proa/compare/proa_dsl-v0.2.2...proa_dsl-v0.2.3) - 2026-12-25

### Breaking changes

The `dev_hot` module now uses `StaticManifest` and `StaticTemplate` from
`proa_ir` 0.3.0. Upgrade direct dependencies on `proa_ir` and use `proa`
0.4.5 when passing these values between crates. Older versions of the
same types are incompatible.

### Other

- update Cargo.toml dependencies

## [0.2.2](https://github.com/Proa-Labs/proa/compare/proa_dsl-v0.2.1...proa_dsl-v0.2.2) - 2026-11-29

### Other

- Land the 0.4.2 batch: #130, #133 to #144, and origin offline fonts ([#145](https://github.com/Proa-Labs/proa/pull/145))

## [0.2.1](https://github.com/Proa-Labs/proa/compare/proa_dsl-v0.2.0...proa_dsl-v0.2.1) - 2026-11-27

### Other

- Clear Proa CLI and workspace manifest lint warnings ([#120](https://github.com/Proa-Labs/proa/pull/120))

## [0.2.0](https://github.com/Proa-Labs/proa/releases/tag/proa_dsl-v0.2.0) - 2026-11-24

### Added

- expose RSJS through Proa and expand default features

### Other

- Upgrade Rust dependencies and retire React interop ([#107](https://github.com/Proa-Labs/proa/pull/107))
- Polish P2 DX: expression-anchored macro hints, idiomatic home Markdown, single asset mount, and no rust-toolchain pin ([#96](https://github.com/Proa-Labs/proa/pull/96))
- Generalize asset-URL linter across structs, constructors, Markdown, render_head, and public/ catalog ([#93](https://github.com/Proa-Labs/proa/pull/93))
- Fix P0 onboarding DX: shared Cargo targets, zero-flag build->start, md URL slots, and clean scaffold ([#92](https://github.com/Proa-Labs/proa/pull/92))
- Add the proa facade and migrate application entrypoints ([#79](https://github.com/Proa-Labs/proa/pull/79))
- Remove content_part and infer content coverage from inputs ([#66](https://github.com/Proa-Labs/proa/pull/66))
- Remove obsolete code and repair standalone site scaffolds ([#67](https://github.com/Proa-Labs/proa/pull/67))
- Markdown templates: automatic block spacing, one string body, no heading offsets ([#63](https://github.com/Proa-Labs/proa/pull/63))
- Make Markdown template slots Rust at every depth ([#61](https://github.com/Proa-Labs/proa/pull/61))
- Fix Markdown control-flow indentation and nested block formatting
- Add builder-managed sitemaps and robots.txt endpoints ([#50](https://github.com/Proa-Labs/proa/pull/50))
- Fix Windows linked builds and add portability coverage ([#46](https://github.com/Proa-Labs/proa/pull/46))
- Fix Open Graph meta property validation ([#44](https://github.com/Proa-Labs/proa/pull/44))
- Reduce workspace compile times and isolate tooling engines ([#33](https://github.com/Proa-Labs/proa/pull/33))
- Reduce warm rebuild latency with incremental descriptors and per-unit plan reuse ([#13](https://github.com/Proa-Labs/proa/pull/13))
