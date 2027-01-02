# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
with exceptions to [Semantic Versioning](https://semver.org/spec/v2.0.0.html) called out below.

## [Unreleased]

## [0.4.9](https://github.com/Proa-Labs/proa/compare/proa-v0.4.8...proa-v0.4.9) - 2027-01-02

### Load independent sections together during layout navigation

When someone opens a product from a list, the shared header stays on screen.
Previously, the stock lookup could wait for the price lookup to finish. With
this patch the two can start together, just as on a direct visit.

```rust
html! {
    {Suspense::new(Detail { product, kind: "price" }, "Checking price…")}
    {Suspense::new(Detail { product, kind: "stock" }, "Checking stock…")}
}
```

The browser still gets one complete layout update in page order. Sections
inside an `ErrorBoundary` stay inline so a failed render can be discarded.
Existing streamed `WebRender` pages get the change without any preload keys.

### Keep the same section and check typed memos

- CLI 0.2.9 groups generated pages that use the same section layout.
  For an existing site with separate registrations, check the paths and access
  rules before combining the groups. See the [generator guide](https://proa.so/docs/cli/generators).
- RSJS 0.4.4 accepts an explicit read-only memo type and keeps integer types
  through supported helper calls and comparisons.

```rust
let count = rsjs::signal(0_i64);
let doubled: rsjs::Memo<i64> = rsjs::memo(|| count.get() * 2_i64);
```

Update `count` to change the result. The memo remains read-only.

## [0.4.8](https://github.com/Proa-Labs/proa/compare/proa-v0.4.7...proa-v0.4.8) - 2027-01-01

### Read streamed pages without running JavaScript

A product page might show `Loading price` while it waits for a database.
A browser can replace that message when the price arrives. A reader like
`curl` cannot run the replacement script. It now gets the actual price
where the placeholder would have been.

```rust
let routes = Router::new()
    .page("/", CatalogPage)
    .page("/products/{id}", ProductPage)
    .layout(Shop);

let app = FrameworkBuilder::new().with_routes(routes).try_build()?;
```

Existing Page routes pick the delivery mode automatically. With
`Accept: */*`, browsers can show sections as they finish, while `curl` and
recognized crawlers such as `GPTBot` get HTML in document order. Independent
Suspense sections can load concurrently in either mode. A request for
`text/markdown` still gets the Markdown you wrote for `.page()`.

To deliver HTML in document order even to browsers with JavaScript off,
add `.stream_in_order()` after `.layout(Shop)` for those routes. This does
not change Markdown or shared-layout visits. Existing `.with_dynamic_routes()`
calls and custom `PageRoutes` implementations continue to work.

## [0.4.7](https://github.com/Proa-Labs/proa/compare/proa-v0.4.6...proa-v0.4.7) - 2026-12-31

### A collapsed button now announces its state

A disclosure button used to lose its `aria-expanded` attribute when the
Rust value was false. A screen reader could miss that the button controls
a section. Both `html!` and `html_sync!` now keep the state explicit.

```rust
fn main() {
    let open = false;
    let details = proa::html_sync! {
        <button type="button" aria-expanded={open} aria-controls="more">"Details"</button>
        <div id="more" hidden={!open}>"Order details"</div>
    };
    println!("{}", proa::render_to_string(details));
}
```

The button now has `aria-expanded="false"`. The native `hidden` flag still
works by presence. Your event handler still needs to update both states.

**Check your CSS and scripts when upgrading.** A presence selector now
matches both states. Match the value when you want only the open state.

```diff
- button[aria-expanded] { font-weight: bold; }
+ button[aria-expanded="true"] { font-weight: bold; }
```

Similarly, `aria-pressed="false"` means a toggle is off. For an ordinary
button, omit `aria-pressed` or pass `None::<&str>` if the state is optional.
See the [HTML state examples](https://proa.so/docs/guides/accessibility#boolean-states-in-html-templates).

### Checking an existing site

Use Proa 0.4.7 with CLI 0.2.7. Cargo manages the project dependencies
separately from the installed CLI. Default features include RSJS 0.4.2
through `proa::rsjs`.

Run `proa lint --min-severity info src` to see new accessibility hints.
The CLI underlines the relevant code for each finding. Check keyboard
behavior, focus and the rendered page with assistive technology as well.

## [0.4.6](https://github.com/Proa-Labs/proa/compare/proa-v0.4.5...proa-v0.4.6) - 2026-12-28

### Routing and upgrades

Use CLI 0.2.6 with Proa 0.4.6. All five starters put the router
in `src/app/mod.rs`. With the `axum` feature enabled, import
`proa::axum::PageRoutes` to register a page and its shared layout.

```rust
let router = Router::new()
    .page("/", home::HomePage)
    .layout(layout::SiteLayout)
    .document(document::SiteDocument);
```

The router assigns roles for these registrations. If you build a document
by hand, keep the explicit roles on components that provide head metadata.
Sites using `src/routes.rs` can keep generating pages in `src/pages/` and
[migrate one section at a time](https://proa.so/docs/framework/page-router#migrate-one-section-at-a-time).

Use `cx.url("/issues").segment(item.id)?` for a link to a record. It keeps
the site's base path and encodes slashes in the ID as part of the value.

### Existing sites

- Cargo updates project dependencies separately from the installed CLI. If
  your site uses RSJS, including through Proa's default features, install
  CLI 0.2.6 and rebuild with `proa build`. Align direct RSJS dependencies
  with 0.4.1.
- Update scripts that parse `proa site inspect / --json`. The
  `clientJavaScript` field changed from `"none"` to `"unmeasured"` because
  a route registration alone cannot tell how much JavaScript a browser
  loads. Use `proa rsjs bytes capture.har` to inspect recorded responses.

## [0.4.5](https://github.com/Proa-Labs/proa/compare/proa-v0.4.4...proa-v0.4.5) - 2026-12-25

### Breaking changes

Cargo can select this patch for an existing `0.4` requirement. Two re-exported
enums have new variants. Update exhaustive matches before upgrading.

- Handle `StreamText` and `EventStream` in `proa::rsjs::ResponseKind` for streamed
  text and server-sent events.
- Handle `StringLimit { limit }` and `ValueLimit { limit }` in
  `proa::ir::EvalError` as evaluation budget errors. See the
  [evaluator limits](https://github.com/Proa-Labs/proa/blob/proa-v0.4.5/proa_ir/CHANGELOG.md).

Prefer the re-exports when possible. If you also depend directly on these
crates, align `rsjs` and its companion crates to 0.4.0, `proa_ir` to 0.3.0, and
the Proa rendering crates to 0.4.5. Check `cargo tree -d` for mixed versions
if two types with the same name fail to match. To defer the upgrade, keep
your previous lockfile and build with `--locked`. An exact pin on `proa` alone
can still allow updates to its dependencies.

## [0.4.3](https://github.com/Proa-Labs/proa/compare/proa-v0.4.2...proa-v0.4.3) - 2026-11-29

### Other

- Land the 0.4.2 batch: #130, #133 to #144, and origin offline fonts ([#145](https://github.com/Proa-Labs/proa/pull/145))

## [0.4.0](https://github.com/Proa-Labs/proa/releases/tag/proa-v0.4.0) - 2026-11-24

### Added

- expose RSJS through Proa and expand default features

### Other

- Upgrade Rust dependencies and retire React interop ([#107](https://github.com/Proa-Labs/proa/pull/107))
- Add the proa facade and migrate application entrypoints ([#79](https://github.com/Proa-Labs/proa/pull/79))
