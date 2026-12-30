# Compiler-error gallery

Each entry: **the error you'll see** → **what triggered it** → **how to fix**.
Compiled from the rsjs analyser, html_sync! parser, and patterns we hit
authoring real islands and components.

Start with the original diagnostic and its source location. Some constraints
depend on cross-component linking and are reported after Rust compilation;
those diagnostics name the unsupported construct and print its `file:line:col`
when the build knows it. If the fix is unclear, keep the full error and reduce
the failing component to a small reproduction. Do not repeatedly restructure
working server code to guess at a linker constraint.

---

## `#[rsjs(component)]` (rsjs_macros)

### `unsupported_shapes` at link time

This is a linked browser-code generation compatibility error. Rust type
checking can succeed before the compiler has the complete cross-component
graph. The message names the Rust-resolved component when identity is
available. Each `error[rsjs/unsupported-shape]` has its own `help:` line.
Follow `--> file:line:col` to the expression. A single caret marks its start
when the source still matches the build. A `line L, column C` note gives the
position if the linker cannot identify a unique file. Use the component path
when the diagnostic has no position.

Run `proa lint <component-source.rs>` while editing, then run a whole-project
`proa check` to exercise linking. Source lint cannot prove every linked
constraint. Keep a small failing component and the full diagnostic if the
linker still rejects it. Give ambiguous state an explicit type, such as
`let enabled: rsjs::Signal<bool> = rsjs::signal(self.enabled);`, so inference
problems can be distinguished from unsupported dependency shapes.

### Mutation arguments and server values

`save.run(draft.get())` passes a value read from a signal. It does not pass
the signal object. Supported literals and client expressions can also be
arguments; a signal is not a universal requirement of `run`.

A handler runs in the browser, so it cannot implicitly capture arbitrary
server-only locals or call server-only Rust functions. Seed client state from
the server value before declaring the handler, then read that state in the
handler. Use a named handler and a typed signal when reducing a failing
mutation. Do not put opaque server expressions inside a signal update to
force them across the boundary.

### Dynamic page titles

`html_sync! { <title>{page_title}</title> }` supports normal escaped dynamic
text. It needs no custom `Title` component or lint suppression. Rust `#[allow]`
attributes do not suppress Proa's own source diagnostics; use the documented
suppression for a specific diagnostic only when it is intentional.

### Ambiguous `.render(cx)` calls

`WebRenderSync` and `WebRender` both expose `render`. Import the trait needed
by the component. If a module needs both traits, use a qualified call such as
`WebRenderSync::render(child, cx)` or `WebRender::render(child, cx)`. An import
alias still brings the trait methods into scope and does not resolve the
ambiguity. Lift a sync child into an async tree with `proa::to_async(...)`.

Built-in values implement both traits so they compose in `html_sync!` and
`html!` alike: strings, every integer and float type, `bool`, and `char`. A
direct `count.render(cx)` or `'x'.render(cx)` is therefore ambiguous in a
module that imports both traits, exactly like a string. Inside a template
slot (`{count}`) there is nothing to qualify. The qualified form is also
accepted as the tail of an `#[rsjs(component)]` render body:
`WebRenderSync::render(html_sync! { ... }, cx)` or
`WebRender::render(html! { ... }, cx).resolve().await`.

---

### "X is not a recognised IR primitive or linked `#[rsjs::client]` helper"

**Triggered by:** a browser-reachable value flows through a function or
construction the analyzer cannot lower or link. An opaque server expression is
allowed when it has no live dependency; it becomes an error when accepting it
would silently snapshot reactive state.

```rust
// ✗ wrong
{ format_label(count.get()) }
```

**Fix options:**
1. If the value is server-only, compute it before the analyzed template and
   render the local:
   ```rust
   let label = format_label(self.initial_count);
   html_sync! { <span>{label}</span> }.render(cx)
   ```
2. If it is portable, origin-free client computation, annotate the helper
   definition once:
   ```rust
   #[rsjs::client]
   pub fn subtotal(price: i64, quantity: i64) -> i64 {
       price * quantity
   }
   ```
Reachable calls are linked automatically, including through normal Rust
imports and aliases. `#[rsjs::client_module]` is optional grouping; the
consuming component does not declare an allowlist. Source lint accepts a
statically spelled helper path provisionally because it cannot resolve imports;
the semantic linker rejects the edge if the resolved function lacks
`#[rsjs::client]`.

Using removed component-level `clients(...)` syntax produces
`rsjs/removed-clients-allowlist` in `cargo proa lint` and a matching compiler
migration diagnostic.

---

### "event current-target marker `Any` does not match binding target `Document`"

**Triggered by:** leaving the event target generic at its `dom::Any` default
on an `on_document_*` or `on_window_*` binding. It can also appear when an
element marker, such as `dom::HtmlDivElement`, is used for a global handler.
The event generic describes the actual `current_target()`, not the template
element that owns the global registration.

```rust
// Wrong: MouseEvent defaults to the element-only dom::Any marker.
on_document_click={|event: rsjs::MouseEvent| {
    let _ = event.current_target_attr("data-menu-id");
}}
```

**Fix:** parameterize the event with the exact global target:

```rust
use proa::rsjs::{self, web::dom};

on_document_click={|event: rsjs::MouseEvent<dom::Document>| {
    if event.closest_attr("data-menu-id") == "main" {
        // Read the bubbling target through event accessors.
    }
}}
on_window_resize={|_: rsjs::Event<dom::Window>| {
    width.set(rsjs::window::inner_width());
}}
```

`CurrentTarget<dom::Document>` and `CurrentTarget<dom::Window>` intentionally
do not expose element attributes, ids, values, or geometry. Use bubbling-target
event accessors or a typed `NodeRef<E>` when element access is required.

---

### "`rsjs::server_only(...)` cannot capture reactive signal `name`"

**Triggered by:** referencing a `signal(...)` local from inside a `server_only`
slot.

```rust
let count = signal(0);
{ server_only(format!("count is {}", count.get())) }   // ✗ captures count
```

**Fix:** `server_only` is a compatibility boundary for opaque SSR content that
runs once on the server and stays untouched on the client. If the value needs
to update, render the reactive read normally:

```rust
<span>{count.get()}</span>            // ✓ regular reactive read
```

Current source lint may report this as `rsjs/unsupported-capture`. In v2,
the same compatibility code also covers hidden client primitives or browser
helpers inside opaque SSR boundaries. The canonical code should be
`rsjs/template-reactive-capture-in-server-only`.

---

### "`rsjs/template-client-state-in-opaque-server-statement`"

**Triggered by:** ordinary server control flow or an opaque statement reads a
compiler-owned client local:

```rust
let count = rsjs::signal(0_i64);
if count.get() > 0 {
    println!("client state");
}
```

Ordinary server statements themselves are supported and remain in source
order, including `?`, early returns, and statements around `await`. The failure
is the hidden client-state read: RSJS cannot make arbitrary server control flow
reactive in the browser.

**Fix:** move the read into the analyzed template, a handler, an effect, or
another supported client expression. Keep the surrounding ordinary server
work in the prelude.

The parallel
`rsjs/template-browser-operation-in-opaque-server-statement` diagnostic means
a visibly named browser helper was called from ordinary server code; move that
call into a supported client position.

---

### "rsjs only supports unary `!` in reactive expressions"

**Triggered by:** any other unary operator (`-`, `*`, etc.) in a reactive
predicate.

**Fix:** rewrite using `BinOp` operators (which the IR does support):
arithmetic comparisons, `==`, `!=`, `<`, `>`, etc.

---

### "`#[rsjs]` requires an explicit `component` marker"

**Triggered by:** writing bare `#[rsjs]` or an option-only attribute such as
`#[rsjs(strategy = "visible")]`.

**Fix:** mark the real render-trait impl as an analyzed component. Add
`client` if it originates browser behavior:

```rust
#[rsjs(component, client, strategy = "visible")]
impl<L: DataLoader> WebRenderSync<L> for Counter {
    fn render(self, cx: &mut WebContext<L>) -> Result<(), WriteError> {
        let count = rsjs::signal(0_i64);
        html_sync! {
            <button on_click={|_| count.update(|n| n + 1)}>{count.get()}</button>
        }
        .render(cx)
    }
}
```

### "`#[rsjs(component)]` requires a real `WebRenderSync` or `WebRender` trait impl"

**Triggered by:** placing the attribute on an inherent impl:

```rust
#[rsjs(component, client)]
impl Counter {
    fn render(self) { /* ... */ }
}
```

**Fix:** author the complete trait impl, context parameter, return type, and
final `.render(cx)` chain (or its qualified form,
`WebRenderSync::render(html_sync! { ... }, cx)`). RSJS analyzes that Rust implementation; it does not
generate the trait plumbing.

### "`client` is only valid with `component`"

**Triggered by:** writing `#[rsjs(client)]`.

**Fix:** write `#[rsjs(component, client)]` on a real render-trait impl. Use
participant-only `#[rsjs(component)]` only when the component does not declare
local signals, handlers, timers, queries, mutations, shared-state acquisition,
node refs, or browser work.

### "`async fn render` is not supported"

**Triggered by:** using the removed async-function sugar on `WebRender`.

**Fix:** author the trait's real signature and return one pending render:

```rust
#[rsjs(component, client)]
impl<L: DataLoader> WebRender<L> for AsyncIsland {
    fn render(
        self,
        cx: &mut WebContext<L>,
    ) -> RenderOutcome<impl Future<Output = Result<(), WriteError>>> {
        RenderOutcome::pending(async move {
            let data = cx.load_json::<Data>(self.key).await?;
            html! { <output>{data}</output> }.render(cx).resolve().await
        })
    }
}
```

---

### "`mutation(...)` requires an async `WebRender` island"

**Triggered by:** `rsjs::mutation(...)` inside a `WebRenderSync` impl.

**Fix:** change `impl WebRenderSync<...>` to `impl WebRender<...>`, use
`html!`, and author the canonical `RenderOutcome::pending(async move { ... })`
body shown above. The macro picks sync versus async from the real trait method
shape; nothing is auto-switched.

`query_with_initial(...)` is different: it may stay in `WebRenderSync` when the
initial value is already available. Switch to `WebRender` only when computing
that initial value actually needs `.await`.

---

### "expected identifier, found keyword `use`" (or `for`, `type`, `match`, etc.)

**Should not occur.** The proa_dsl parser uses `Ident::parse_any`, which
accepts keyword-shaped tag names (`<use>`, `<for>`, `<type>`).

If you see this, your local `proa_dsl` is stale. Run `cargo clean -p proa_dsl
&& cargo build` to pick up the keyword-tag fix.

---

## `html_sync!` (proa_macros)

### "expected element name, found ..."

**Triggered by:** trying to use a tag name with characters other than
`[A-Za-z0-9_-]`. Tag names with hyphens are spelled with `-` directly
(`<my-button>`); underscores in source map to hyphens in output.

---

### "void element cannot have children"

**Triggered by:** giving a child to a self-closing element like `<input>`,
`<br>`, `<img>`, `<meta>`, etc.

**Fix:** use `<input ... />` (self-closing) or remove the children. The list
of void elements is the standard HTML spec list; `is_void_element` in
[`proa_dsl/src/parse.rs`](../../proa_dsl/src/parse.rs) is canonical.

---

## Component / `WebRenderSync` traits (proa_core)

### "the trait bound `MyComponent: WebRenderSync<L>` is not satisfied"

**Most common cause:** a rendered generic child lacks a matching loader bound,
or the component implemented `WebRender` when the caller expected
`WebRenderSync`.

```rust
impl<L, C> WebRenderSync<L> for MyComponent<C>
where
    L: DataLoader,
    C: WebRenderSync<L>,
{
    fn render(self, cx: &mut WebContext<L>) -> Result<(), WriteError> {
        html_sync! {
            <div data-component="my-component">{self.children}</div>
        }
        .render(cx)
    }
}
```

For a declarative single-element component,
`#[derive(ProaComponent)]` can generate the trait and generic-child bounds.
Custom, multi-root, or prelude-heavy components implement the render trait
directly. Constrain only types that flow into child positions; ordinary state
generics do not need render bounds. `WebContext<L>` uses the default owned
`RenderBuffer`; only a deliberately custom-writer component needs a second
`B: WriteBuf` parameter.

---

### "cannot find `to_async` in module `proa_core`"

**Triggered by:** placing a `WebRenderSync` value as a slot child inside an
`html!` (async) tree without the `to_async` adapter.

**Fix:**
```rust
html! {
    <div>{ proa::to_async(my_sync_component) }</div>
}
```

If `my_sync_component` uses `#[derive(ProaComponent)]`, the
`#[component(..., async_render)]` opt-in generates its zero-cost async bridge
and removes the call-site adapter. Explicit custom components use
`proa::to_async(...)`.

---

### "E0080: evaluation panicked: render_head requires an explicit role"

This error comes from dispatching a component directly with a head hook and
no provider role. It appears during `cargo build`. The `evaluation of ...` note
names the component.

The Page router supplies roles. If the component is already registered, look
for a second use in a template or a manually assembled response. If the handler
can use the router's document, call `shell.render(page)`. To keep a hand-built
managed document, declare the role on its render implementation.

```rust
impl<L: DataLoader> WebRender<L> for ProductPage {
    const ROLE: proa::ComponentRole = proa::ComponentRole::PAGE; // or LAYOUT
    async fn render_head(&self, cx: &mut WebContext<L>) -> Result<(), WriteError> {
        cx.head_mut().title("Product")
    }
    // fn render(...)
}
```
A forwarding wrapper (`const ROLE = T::ROLE`) must return the inner hook's
future directly, `fn render_head(&self, cx) -> impl Future<..> {
self.0.render_head(cx) }`; wrapping it in `async { .. }` reads as an override
when `T` is an ordinary component. `cargo proa lint` reports
`render/head-role-required` for direct uses it can resolve. Build the app to
check generic or forwarded roles.

---

### Managed-head lint errors: `render/head-mutation-in-body`, `render/head-role-in-suspense`, `render/head-role-in-page`

These come from `cargo proa lint`, not rustc. Each marks code that compiles but
always fails at render time; in a streamed document the failure can arrive
after the `200` status is sent and abort the body.

- `render/head-mutation-in-body`: a checked setter such as
  `cx.head_mut().title(..)` inside `render`. Move it into `render_head` on the
  owning layout or Page.
- `render/head-role-in-suspense`: a `LAYOUT` or `PAGE` component inside
  `Suspense::new(..)`. Render the Page outside the boundary and put `Suspense`
  inside the Page body around the slow content.
- `render/head-role-in-page`: a `LAYOUT` or `PAGE` component rendered from a
  Page body. Layouts wrap the selected Page; a nested Page should become an
  ordinary `COMPONENT`.

---

## Routing (proa::axum)

### "Path segments must not start with `:`" at startup, or `route/express-path-syntax`

**Triggered by:** an Express-style capture or wildcard in the path of an
`axum::Router` call: `.route("/issues/:id", ..)`,
`.route_service("/media/*file", ..)`, `.nest("/api/:version", ..)` or
`.nest_service("/static/*path", ..)`. The code compiles, and Axum 0.8 panics
while the router is built, so the server exits at startup instead of serving
requests.

**Fix:** write captures as `{id}` and wildcards as `{*path}`. A nest prefix
cannot contain a wildcard; `nest` already matches every path under it.

```rust
Router::new()
    .route("/issues/{id}", get(issue))
    .route_service("/media/{*file}", media())
    .nest_service("/static", static_assets::service())
```

`cargo proa lint` reports the literal as `route/express-path-syntax` and prints
the corrected path. It checks string literals passed directly to those four
`Router` methods in a file that names Axum, when that file goes through
`proa::axum` or its package depends on `proa`. A package that requires an
older Axum, such as `axum = "0.7"` or `axum.workspace = true` in a workspace
that pins 0.7, is not checked for the routers it builds itself: they accept
`:id`. The router returned by `proa::axum::router_from_spec` is Proa's Axum 0.8
router and stays checked in that package. Paths held in constants or built at
runtime are not followed, and a file that calls `without_v07_checks` is not
checked.
`proa::axum::Route::endpoint` and the other `Route` constructors accept both
spellings: the route spec rewrites them to braces before the path reaches Axum.

---

## Markdown render traits (proa_core)

### "`AsyncMdFn<...>: MdRenderSync<L>` is not satisfied"

**Triggered by:** using async-capable `md!` inside an `MdRenderSync` component
or passing its dynamic output to a synchronous Markdown renderer.

**Fix:** use `md_sync!` for a synchronous component:

```rust
md_sync! { r###"
# {title}
"###
}
.render_md(cx)
```

If the component really needs async children, implement `MdRender` and drive
the `md!` output with `render_md_child(...).await` or `.resolve().await`.

### "`MyChild: MdRender<L>` is not satisfied" inside `md!`

**Triggered by:** interpolating a custom sync-only `MdRenderSync` child into
the async-capable macro.

**Fix:**

```rust
md! { r###"
Result: {proa::to_md_async(my_sync_child)}
"###
}
```

The inverse is impossible: an async `MdRender` child cannot be placed inside
`md_sync!`.

---

## Component conventions

### "Component renders without `data-component` attribute"

Not a compile error, a convention violation. Add `data-component` to your
component's root element so DOM-level testing tools can locate it.

```rust
html_sync! {
    <div data-component="my-component" class={classes}>
        ...
    </div>
}
```

If your component has variants, also add `data-variant={variant.as_str()}`.
See [`api-reference/conventions.md`](api-reference/conventions.md).

---

## Shared-state runtime errors (not compiler errors)

Nothing in this section is a compile-time diagnostic: `cargo check` and
`cargo build` pass clean. The first three errors are `WriteError`s raised by
`WebContext` while the server renders the page, so they surface on the first
request that renders the offending region (typically as a 500 from the
handler), not at build time. The last group is thrown by the browser runtime
during hydration.

### Compile time: "rsjs/shared-state-division-width"

Fixed-width integer division needs the complete Rust domain, not merely the
browser representation. `i32`, `u32`, `i64`, and `u64` differ in range and
signed `MIN / -1` is an overflow. A shared field's domain is not available from
its accessor tokens, so direct shared operands require an explicit turbofish:

```rust,ignore
let per_item = rsjs::div_int::<u64>(total.get(), count.get()); // checked u64
```

For a fractional result, `rsjs::div_f64` converts each operand to `f64` before
division. Both must implement `Into<f64>`. For example, with a `Signal<f32>`
and a `Signal<u32>` you can write

```rust,ignore
let average = rsjs::div_f64(weight.get(), samples.get());
```

Rust excludes `i64` and `u64` from this conversion because some values lose
precision.

Without the turbofish, `div_int` is accepted only when both operands
independently prove the same supported domain. A typed literal beside a `Dyn`
shared read is not enough; write `rsjs::div_int::<i32>(value.get(), 2_i32)`.
Shared reads require the explicit primitive width at every `div_int` call;
earlier specialization does not make a later bare helper call valid. Use the
primitive type itself (or `core::primitive::*`/`std::primitive::*`), not a
reference, wrapper, alias, or lookalike path.
The generated server type witness also rejects an explicit width that disagrees
with the actual shared-state field.

Declaration order is never the cause of a shared-state compile error: the state
struct may be defined anywhere, in any crate, reached by any spelling.

### SSR render-time: "rsjs/shared-state-missing-provider"

**Raised when:** the server renders an island that calls
`rsjs::shared::<T>()`, but no matching
`SharedStateProvider { state: T { ... }, children: ... }` is active around
that render region. A missing provider cannot always be proven at macro
expansion, so the build succeeds and the first request fails.

The diagnostic names the island, Rust type, protocol `type_key`, and provider
syntax. Put one provider at the page/region owner; do not thread the generated
handle through every component prop.

### SSR render-time: "rsjs/shared-state-schema-mismatch" or "type-key-conflict"

**Raised when:** at request time, the provider and consumer on the rendered
page were compiled against different schemas for the same
`#[rsjs(type_key = "...")]`, or two Rust structs claim one key. Rebuild all
consumers together after changing a field, and give unrelated schemas distinct
namespaced keys. `TypeId`, source paths, and module paths are not protocol
identities.

### SSR render-time: "rsjs/shared-state-late-stream-provider"

**Raised when:** while streaming a response, a provider is created inside a
deferred boundary after the shell's shared-state seed table was emitted. Move
the provider above the boundary. A deferred island may consume an outer
provider because its render context captures the active provider stack; it
cannot introduce a new page scope after publication.

### Browser `rsjs/shared-state-*` hydration errors

These structured runtime errors indicate stale or malformed page metadata, not
ordinary application control flow:

- `abi-mismatch`, `schema-mismatch`, or `scope-collision`: the page and island
  assets were built against incompatible runtimes/schemas. Rebuild and deploy
  them atomically, then reload the page.
- `missing-binding`, `missing-scope`, or `missing-field`: an island's adjacent
  state blob no longer agrees with the page seed table. Check that response
  rewriting/caching did not mix HTML from different builds, and that a
  hand-assembled page actually embedded the seed-table script (framework
  responses embed it automatically; manual embedding must include it, see
  `rsjs/README.md`).
- `invalid-table`, `invalid-seed`, `duplicate-scope`, or
  `seed-decode-failed`: the page seed script was corrupted or emitted twice.
- `mixed-width-arithmetic`: a legacy/schema-less runtime path combined a
  BigInt-backed value with a fractional Number, which has no exact BigInt
  image. New fixed-width integer arithmetic is domain-checked before emission.
  For fractional division, use `rsjs::div_f64(a, b)` when both operands
  implement `Into<f64>`.

Each thrown `RsjsSharedStateError` has a stable `.code` and structured
`.details`; the complete seed table is validated before any store is installed,
so a bad response cannot leave a partially initialized page registry.

---

## When the rendered HTML is wrong

### Expected `<rsjs-island>` markup is missing

If the component has no reachable client roots, v2 classifies it as
`ServerOnly` and intentionally emits no wrapper, seed script, runtime asset, or
page runtime tags. Use `cargo proa rsjs explain ...` or
`cargo proa lint --use-rsjs-strategy-cache` to confirm whether this is the
compiler strategy. If browser behavior is intended, add a reachable client root
such as an `on_*` handler, `bind_*`, signal read/write, query/mutation use,
node ref, browser helper, or reachable `#[rsjs::client]` helper call.

### `<rsjs-island>` and seed `<script>` are present, but click does nothing

**Most likely:** the per-island JS isn't reaching the browser. Check:

1. The page response includes a runtime tag such as
   `<script type="module" src="/_proa/immutable/rsjs/runtime.<16 hex>.js">`
   or a deferred bootstrap script for the island's hydration strategy.
   (A custom adapter that serves the canonical paths emits `/rsjs-runtime.js`.)
   `proa_framework_axum` adds this automatically from the response's
   `RsjsRenderArtifacts`; a custom adapter must use
   `Manifest::page_runtime_plan(...)` at its response boundary.
2. There's a `<script type="module" src="/_proa/immutable/rsjs/island/<asset_id>.<16 hex>.js">` for *your specific island* (asset_id matches the SSR `<rsjs-island data-rsjs-island-root="...">`; `/rsjs/island/<asset_id>.js` on a custom adapter).
3. The browser console isn't reporting a 404 on either of those URLs.
4. If the page is loaded from a `blob:` URL or a different origin than the asset server (including a `PROA_ASSET_PREFIX` host), the asset server needs CORS headers (`Access-Control-Allow-Origin: *` for dev).

### Initial render shows the wrong conditional branch

**Most likely:** the SSR pre-applied `style="display:none"` to the inactive
branch correctly, but `bind_conditional` in the runtime is restoring `none`
instead of `''` on show. This was fixed in `rsjs/runtime/rsjs-runtime.js`
(line 408 region) — make sure your runtime is up to date.

### Multiple handlers in one island fire the wrong action

**Most likely:** you're on a stale `rsjs_macros` from before the
`data-rsjs-handler` NodeId fix (`382d4d0`). Symptom: clicking button A
toggles signal B's state. Update `rsjs_macros`.

---

## CLI quick checks

```bash
# Verify all rsjs unit + integration tests still pass
cargo test -p rsjs_macros -p rsjs --all-targets

# Run the macro on a single test fixture and dump the generated impl
cargo expand -p <your-crate> --lib <module>::<MyIsland>

# Run the playground and inspect a real island's SSR HTML + per-island JS
cargo proa run -p proa_demo --bin proa-playground --features server
# then: open http://localhost:5000/playground/ebay/ebay-srp
```
