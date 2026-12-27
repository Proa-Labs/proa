# Render traits: sync, local async, and `Send` async

Proa has a compatibility pair for ordinary component trees and an opt-in
`Send` pair for render graphs that may migrate between executor threads. Pick
the surface explicitly; the choice is not auto-detected.

Both surfaces write into the context's output and return completion. For the
ownership/self-reference and heterogeneous branch-type reasons behind that
contract, see [Why components write directly to the output buffer](direct-buffer-rendering.md).

## The compatibility traits

```rust
// Sync. The fast path. Use this by default.
pub trait WebRenderSync<L: DataLoader = NoLoader, B: WriteBuf = RenderBuffer> {
    // Managed-head role: COMPONENT (default), LAYOUT, or PAGE.
    const ROLE: ComponentRole = ComponentRole::COMPONENT;
    // Optional metadata hook; the default `NoHead` is never invoked.
    fn render_head(&self, _cx: &mut WebContext<L, B>) -> impl SyncHeadOperation {
        NoHead
    }
    fn render(self, cx: &mut WebContext<L, B>) -> Result<(), WriteError>;
}

// Async-capable. The render method returns a `RenderOutcome` that may resolve
// either synchronously (`Done(r)`) or via a future (`Pending(fut)`).
pub trait WebRender<L: DataLoader = NoLoader, B: WriteBuf = RenderBuffer> {
    const ROLE: ComponentRole = ComponentRole::COMPONENT;
    // Override with `async fn render_head(..) -> Result<(), WriteError>`.
    fn render_head(
        &self,
        _cx: &mut WebContext<L, B>,
    ) -> impl Future<Output = Result<(), WriteError>> {
        NoHead
    }
    fn render(
        self,
        cx: &mut WebContext<L, B>,
    ) -> RenderOutcome<impl Future<Output = Result<(), WriteError>>>;
}
```

Ordinary components leave `ROLE` and `render_head` at their defaults; see
[Managed document head](#managed-document-head) for the Page and layout roles.

`B` is the advanced custom-writer parameter. Because it defaults to the owned
`RenderBuffer`, ordinary application components customize only `L` and use
`WebRenderSync<L>` / `WebRender<L>` with `WebContext<L>`.

The future returned by `WebRender` intentionally has no blanket `Send` bound.
That permits local futures without tying the rendering core to a particular
executor. It does not mean every stream must be `!Send`, nor that a server
adapter should bridge a stream that is otherwise `Send`-capable. See
[`Send` policy and runtime portability](../../../proa_framework/proa_framework_core/README.md#send-policy-and-runtime-portability)
for the architectural decision and adapter rule.

## The opt-in `Send` traits

Use the companion surface when the complete render graph is send-safe:

```rust
pub trait WebRenderSendSync<
    L: DataLoader = NoLoader,
    B: WriteBuf + Send = RenderBuffer,
>: Send {
    const ROLE: ComponentRole = ComponentRole::COMPONENT;
    fn render_head_send_sync(
        &self,
        _cx: &mut SendWebContext<L, B>,
    ) -> impl SyncHeadOperation {
        NoHead
    }
    fn render_send_sync(
        self,
        cx: &mut SendWebContext<L, B>,
    ) -> Result<(), WriteError>;
}

pub trait WebRenderSend<
    L: DataLoader = NoLoader,
    B: WriteBuf + Send = RenderBuffer,
>: Send {
    const ROLE: ComponentRole = ComponentRole::COMPONENT;
    fn render_head_send(
        &self,
        _cx: &mut SendWebContext<L, B>,
    ) -> impl Future<Output = Result<(), WriteError>> + Send {
        std::future::ready(Ok(()))
    }
    fn render_send(
        self,
        cx: &mut SendWebContext<L, B>,
    ) -> RenderOutcome<impl Future<Output = Result<(), WriteError>> + Send>;
}
```

`SendWebContext` keeps request state and detached boundary artifacts in
send-safe, request-owned storage. `WebRenderSend` is a real compiler proof: the
component value, every pending continuation, the writer, and every child must
all satisfy the stronger contract. It does not spawn work or promise parallel
execution by itself.

## Decision rule

| Your component | Pick |
|---|---|
| Pure markup, no I/O, no `.await` | `WebRenderSync` |
| Reads `cx.load_typed::<T>(key).await` (dataloader) | `WebRender` |
| Calls `query_with_initial(...)` with an already-available initial value | `WebRenderSync` |
| Must `.await` to produce a query's initial value | `WebRender` |
| Calls `mutation(...)` inside an analyzed component | `WebRender` (mutation declarations remain on the async surface) |
| Composes a child that is async | `WebRender`, OR keep sync and use `proa::to_async(child)` if you can isolate the async leaf |
| Complete async tree is `Send` and should stream directly through a multithreaded adapter | `WebRenderSend` + `html_send!` |
| Send tree contains a send-safe synchronous child | `WebRenderSendSync`, then `proa::to_send(child)` |

## Default: `WebRenderSync`

Almost every static component is sync. Catalog pages, application components,
and the `Card<C>` family normally implement `WebRenderSync`.

```rust
impl<L, C> WebRenderSync<L> for Card<C>
where
    L: DataLoader,
    C: WebRenderSync<L>,
{
    fn render(self, cx: &mut WebContext<L>) -> Result<(), WriteError> {
        html_sync! {
            <div class={card_classes(self.variant)}>{self.children}</div>
        }
        .render(cx)
    }
}
```

The authored bounds make the component's contract visible to rustc and IDEs.
Apply render bounds only to generic template children; ordinary state generics
do not need them.

## When you actually need `WebRender`

The most common reason is a dataloader fetch. A server-only component uses the
authored trait directly, with no RSJS attribute:

```rust
impl<L: DataLoader> WebRender<L> for UserCard {
    fn render(
        self,
        cx: &mut WebContext<L>,
    ) -> RenderOutcome<impl Future<Output = Result<(), WriteError>>> {
        RenderOutcome::pending(async move {
            let user = cx
                .load_typed::<User>(LoadKey::typed("user", self.user_id))
                .await?;
            html! { <div>{user.name.as_str()}</div> }.render(cx).resolve().await
        })
    }
}
```

This is the only supported async authoring shape. `async fn render` sugar is
intentionally rejected. If the same component participates in RSJS analysis,
put `#[rsjs(component)]` on the trait impl; add `client` only if it originates
browser behavior.

## Mixing sync and async children

In an `html!` (async) tree, all children must be `WebRender`. To embed a
`WebRenderSync` child:

```rust
use proa::to_async;

html! {
    <div>
        { to_async(my_sync_component) }
    </div>
}
```

`to_async` is a zero-cost adapter: it implements `WebRender` by delegating to
the inner `WebRenderSync`'s sync render and wrapping the result in
`RenderOutcome::Done`.

For single-element components generated with `#[derive(ProaComponent)]`, add
`async_render` to the component attribute:

```rust
#[derive(proa::ProaComponent)]
#[component(tag = "aside", async_render)]
struct Notice<C = ()> {
    #[component(children)]
    children: Option<C>,
}

impl<C> Notice<C> {
    fn classes(&self) -> ([&'static str; 0], usize) {
        ([], 0)
    }
}
```

The derive can prove that the generated component is synchronous, so it emits
the same immediate `WebRender` bridge for that concrete type. Such components
compose directly in `html!` without a call-site `to_async(...)`. Explicit
hand-written `WebRenderSync` implementations use the adapter.

In an `html_sync!` (sync) tree, all children must be `WebRenderSync`. There is
no inverse adapter (you cannot embed an async child in a sync tree).

## Authoring a compiler-proved `Send` tree

`html_send!` mirrors `html!`, but it composes `WebRenderSend` children through
`SendWebContext` and requires its generated future to be `Send`:

```rust
impl<L: DataLoader> WebRenderSend<L> for SearchPage {
    fn render_send(
        self,
        cx: &mut SendWebContext<L>,
    ) -> RenderOutcome<impl Future<Output = Result<(), WriteError>> + Send> {
        html_send! {
            <main>
                {SearchResults { query: self.query }}
            </main>
        }
        .render_send(cx)
    }
}
```

Use `to_send(...)` for a child that implements `WebRenderSendSync`, and
`await_send_component(...)` for a `Send` future that produces a
`WebRenderSend` child. `to_send_static(...)` is narrower: it adapts an existing
`WebRenderSync` value only when that value is output-only and does not inspect
request state, register artifacts, or install stream callbacks.

At an Axum route boundary, choose `ssr_async_send(...)` for buffered delivery
or `ssr_stream_send(...)` for direct streaming. Their typed-loader variants
end in `_with_loader`. Ordinary `ssr(page)` streams a `WebRender` page on
the local executor. A sync-only root takes the synchronous path. For a root
implementing both traits, choose `ssr_sync` or `ssr_stream`.

Await a buffered response in its handler:

```rust
async fn handler() -> axum::response::Response {
    RouteResponse::ssr(SearchPage { query }).buffered().await
}
```

The render then finishes inside the handler, so every middleware sees the
finished page, and a render error as a 500. A `Send` render runs on the
handler's task; a local one runs on the local executor while the handler
awaits its result. Without `.await`, a multi-thread runtime blocks the
handler's worker until the render finishes, and a current-thread runtime
(`#[tokio::test]`) defers it to `RouteContextLayer`, so middleware inside that
layer sees an empty placeholder.

## Genuinely runtime-selected children

Keep normal component trees generic: that is the static-dispatch,
allocation-free path. When a plugin registry, runtime catalog, or data-driven
branch truly needs to select between unrelated concrete component types, use
the explicitly boxed escape hatches:

```rust
use proa::{boxed_render, boxed_sync_render};

let sync_child = if use_card {
    boxed_sync_render(CardView { /* ... */ })
} else {
    boxed_sync_render(TableView { /* ... */ })
};

html_sync! { <main>{sync_child}</main> }
```

`boxed_sync_render(...)` returns `BoxedWebRenderSync<L, B>` and composes in
either `html_sync!` or `html!`. `boxed_render(...)` returns
`BoxedWebRender<L, B>` for unrelated async-capable children:

```rust
let async_child = if use_local {
    boxed_render(LocalResults { /* ... */ })
} else {
    boxed_render(RemoteResults { /* ... */ })
};

html! { <main>{async_child}</main> }
```

The surrounding render context normally infers `B` and `L`. The selected
component must be `Send + 'static`. Each wrapper stores it in one `Box`
(a non-zero-sized component normally incurs one heap allocation) and renders
through a vtable call. An async erased component also boxes its pending future
at that boundary, and polling that future uses dynamic dispatch; dropping the
pending render drops that future. The future is allowed to be `!Send`, just
like an ordinary `WebRender` future. `boxed_sync_render(...)` takes the
immediate `RenderOutcome::Done` path in an async tree and does not box a
future.

Root helpers grow their output as needed. Advanced adapters choose the writer
that matches their ownership and streaming requirements instead of carrying
per-component allocation hints.

These costs and restrictions are deliberately opt-in and do not change
generic components, `#[derive(ProaComponent)]`, or ordinary `html_sync!`
trees.

## Markdown has the same split

Markdown rendering uses the same `WebContext<L, B>` as HTML. Both Markdown
traits default to `L = NoLoader` and `B = RenderBuffer`; application components
usually customize only `L`. Loaders, response metadata, metering, and streaming
state are shared, while the chosen trait controls representation and escaping.

Markdown rendering deliberately mirrors HTML:

| Markdown component | Template macro | Child trait |
|---|---|---|
| `MdRenderSync<L>` | `md_sync!` | `MdRenderSync<L>` |
| `MdRender<L>` | `md!` | `MdRender<L>` |

Use `md_sync!` by default:

```rust
impl<L: DataLoader> MdRenderSync<L> for Article {
    fn render_md(self, cx: &mut WebContext<L>) -> Result<(), WriteError> {
        md_sync! { r###"
            # {self.title}

            {self.body}
            "###
        }
        .render_md(cx)
    }
}
```

Use `md!` when a child may await:

```rust
impl<L: DataLoader> MdRender<L> for Article {
    fn render_md(
        self,
        cx: &mut WebContext<L>,
    ) -> RenderOutcome<impl Future<Output = Result<(), WriteError>>>
    {
        RenderOutcome::Pending(async move {
            proa::render_md_child(
                cx,
                md! { r###"
                    # {self.title}

                    {self.async_body}
                    "###
                },
            )
            .await
        })
    }
}
```

Primitive strings, numbers, `bool`, and `char` implement both Markdown traits
and both HTML traits. A custom
sync-only child placed inside `md!` must be lifted explicitly:

```rust
md! { r###"
Result: {proa::to_md_async(sync_child)}
"###
}
```

An async child cannot be placed inside `md_sync!`.

The default authoring form is one multiline raw template delimited with three
hashes: `md_sync! { r###"..."### }` or `md! { r###"..."### }`. Its source
newlines are the rendered Markdown newlines, while `{expression}` composes a
typed child. Slots contain ordinary Rust control flow (`if`, `for`, `match`);
branches re-enter Markdown through nested macros. Prefer ordinary strings for
short fragments (`md_sync! { "- {item}\n" }`) and raw templates with fewer
hashes for substantial multiline content.
Plain control words in Markdown remain text at every depth. Common Rust
source indentation is stripped while deeper relative Markdown indentation is
preserved. Braces inside fenced code blocks and inline code spans stay literal;
outside code, double a literal brace as `{{` or `}}`. Increase the hash count
only when the Markdown contains the exact closing sequence `"###`.

The body is always one string literal. Token composition such as
`md_sync! { "# " { title } }` is a compile error that points back to the string
form. To render values in sequence without authoring Markdown, use a tuple:
`(overview, impact).render_md(cx)`.

Single-literal `md_sync!` and `md!` templates also scope their mode: a raw
literal containing a physical source-line break is a block; ordinary strings
and single-line raw literals are inline. Hash count does not select the mode.
Blocks complete paragraph boundaries before their body and after success.
Inline templates preserve explicit whitespace without adding boundaries.
Scopes restore the immediately enclosing mode on errors, unwinding, and async
cancellation, keeping partial output and boundary tracking. Blocks in inline
scopes, link labels, headings, emphasis, and table cells are rejected rather
than flattened. The macro body is one string literal; sequence children
without authored Markdown through a tuple, which adds no boundaries. See
[template modes](../document-rendering.md#template-modes).

### Convert existing HTML components to Markdown

Enable the `html-to-markdown` feature on your existing `proa` dependency.

A synchronous HTML component can delegate its Markdown implementation without
maintaining a second template:

```rust
impl<L: DataLoader> MdRenderSync<L> for Article {
    fn render_md(self, cx: &mut WebContext<L>) -> Result<(), WriteError> {
        proa::to_markdown(self).render_md(cx)
    }
}
```

`to_markdown(value)` is an explicit adapter, not a blanket trait implementation.
It always calls `WebRenderSync<L>` on the wrapped value, so delegation does not
recurse into `render_md`. The source component uses its default owned
`RenderBuffer`; the destination Markdown context can use any `WriteBuf`.

You can also wrap an HTML fragment directly, without defining a component:

```rust
md_sync! { r###"
    # Overview

    {proa::to_markdown(html_sync! {
        <p>"Compiled templates with " <strong>"fast rendering"</strong> "."</p>
    })}

    {custom_markdown_child}
    "###
}
```

The converter uses ATX headings, fenced code, inline links, dash lists, and
GFM tables. Simple and headerless grids retain all cells; tables with spans or
block content use a list of rows and cells. See the [element coverage and edge
cases](html-to-markdown.md) for the full conversion policies and limits.
Containers and CSS are dropped; metadata elements, scripts, noscript,
styles, templates, SVG, and explicitly hidden/aria-hidden elements are omitted.
CSS visibility is not evaluated. The result has no leading or trailing
newline, so put separators in the surrounding template as shown above. Inline
fragments can be interpolated inline.

Capture preserves the live loader and request state, including request-state
mutations made by the HTML renderer. HTML escaping, Markdown formatting state,
and streaming hooks are isolated and restored even on errors or panics.
Capture/conversion errors do not append partial HTML to the Markdown output;
final Markdown writes still obey the destination writer's capacity and metering.

This is a buffered, allocating conversion: it builds temporary HTML, a DOM, and
a Markdown string. It is not the zero-allocation Markdown fast path and does
not support async HTML sources. The synchronous adapter implements `MdRender`
as an immediate completion, so it also composes directly inside async `md!`.

Child components inside the converted subtree use their HTML representations,
even when they implement a Markdown trait. To preserve a custom Markdown child,
compose it beside the converted fragment as shown above. Semantics inferred
from CSS or interactions cannot be recovered; keep handwritten Markdown for
components that need different headings, summaries, or omitted controls.

Runnable example: [`proa_core/examples/html_to_markdown.rs`](../../../proa_core/examples/html_to_markdown.rs).

## Inside an analyzed component

The `#[rsjs(component)]` macro respects whichever trait you wrote. Add
`client` when the component originates browser behavior. A
`query_with_initial(...)` declaration is valid in `WebRenderSync` when its
initial value is already available. If producing that value needs
`cx.load_typed(...).await`, choose `WebRender` and `html!`; the macro never silently
switches traits.

## Performance notes

- `WebRenderSync` is **the** fast path: no future allocation, no `RenderOutcome` wrapper, no async dispatch overhead. Stick with it whenever possible.
- An ordinary component that returns `RenderOutcome::Done` stays on the immediate body path. `to_async(sync_child)` is exactly that shape.
- Dynamic `html!` and `md!` retain concrete async closure and future types in `AsyncRender` and `AsyncMdFn`; ordinary macro expansion does not box either. Explicit erased constructors (`async_html_from_fn`, `async_md_from_fn`) retain their allocation costs. `html_sync!` uses a monomorphized `OptimizedHtml<B, L, F>` and avoids async state entirely.
- Prefer `html_sync!` for every subtree that has no async child, even inside a `WebRender` impl that awaits elsewhere. Wrap the result in `to_async(..)` at the seam if it composes into an async tree.

### Lints that enforce this

`cargo proa lint` reports four related findings:

| Code | Fires on |
|---|---|
| `render/async-unneeded` | a `WebRender` impl whose body and head hook never await |
| `render/md-async-unneeded` | the `MdRender` equivalent |
| `perf/async-html-static-subtree` | an `html!` whose whole subtree is synchronous |
| `perf/async-md-static-subtree` | an `md!` with no async interpolation |

The impl-level rules stay quiet when the answer is not knowable from the source: a generic parameter bound by `WebRender`/`MdRender`, a body that completes through `RenderOutcome::Done`, a body that forwards a foreign `RenderOutcome` (`Pending(<call>)` or a tail `render*(..)` call), or a template holding a bare unit-struct child. Suppress a remaining true positive you intend to keep with `// proa-perf-ok: reason`.

## See also

- [`proa_core/src/render/web_render.rs`](../../../proa_core/src/render/web_render.rs) — actual trait definitions.
- [`proa_core/src/render/outcome.rs`](../../../proa_core/src/render/outcome.rs) — `RenderOutcome` and `.resolve()`.
- [`rsjs_macros/src/parse.rs`](../../../rsjs_macros/src/parse.rs) — accepted analyzed-component signatures.

## Managed document head

HTML components may provide an optional native async hook on `WebRender`. The
trait declares `fn render_head(&self, cx) -> impl Future<Output = Result<(),
WriteError>>`; implement it with `async fn`:

```rust
async fn render_head(&self, cx: &mut WebContext<L>) -> Result<(), WriteError> {
    let product = cx.load_typed::<Product>(product_key(self.id)).await?;
    cx.head_mut().title(product.name.clone())?;
    Ok(())
}
```

Keep `render(self, cx)` for the body. No attribute, separate head trait, or
handwritten async block is needed. Ordinary components inherit `ROLE = COMPONENT`
and skip head invocation entirely. The Page router supplies `PAGE` to
`.page()`, `.page_html()` and `shell.render(page)` and `LAYOUT` to `.layout()`
and `.document()`. Omit `const ROLE` on components used only through those
methods. Only the selected Page seals metadata before its body, even when
it inherits all fields.

In a hand-built managed document, declare `PAGE` on the selected Page and
`LAYOUT` on ancestor providers. An overridden hook dispatched directly
with the default or an explicit `COMPONENT` role fails code
generation with `E0080: render_head requires an explicit role`, on every surface
(sync, async, Send, `to_async`, `to_send`). The default async hook returns the
zero-sized `NoHead` future, and every `async fn` future has a non-zero size, so
dispatch tells an override from the default. The error names the component in its
`evaluation of ... <YourType as WebRender>::render_head` note. It fires only when a
built render path dispatches the component: run `cargo build`, since `cargo check`
does not instantiate it. A forwarding wrapper with `const ROLE = T::ROLE` should
return the inner future directly (`self.0.render_head(cx)`) rather than awaiting it
in a new `async` block, so a hookless inner component stays hookless.

Run `cargo proa lint <paths> --deny warnings` as well. `render/head-role-required`
checks explicit `COMPONENT` overrides and unmarked Send hooks on their impls.
For local hooks without a declaration, it flags direct render sites it can
resolve. A component can get its role from a router in another crate.
Forwarded/application role constants are accepted without evaluation; ensure they
resolve to `LAYOUT` or `PAGE`. Three more lint errors catch placements that
dispatch always rejects:

| Code | Fires on | Runtime error it prevents |
|---|---|---|
| `render/head-mutation-in-body` | a checked `cx.head_mut()` setter in `render`, `render_send` or `render_send_sync` | `HeadError::OutsideHook` / `Closed` |
| `render/head-role-in-suspense` | a `LAYOUT` or `PAGE` component passed to `Suspense::new` (child or fallback) | `HeadError::Excluded` |
| `render/head-role-in-page` | a `LAYOUT` or `PAGE` component rendered from a `PAGE` body | `HeadError::Closed` |

The placement lints follow the macro's rendered branches and loop bodies, and
match a component only when its path resolves, in the module that writes it,
to the module defining the package's only type of that name, whose render impls
declare a literal `LAYOUT` or `PAGE`. Names from glob imports, re-exports,
external crates, or function-local items stay quiet. The editor reports them too.
Legacy setters (`set_title`, `push_meta`, ...) remain valid in manual documents.
Test inherited-only Pages through the managed route. In a hand-built document,
these Pages also need an explicit role.
A component declaring `LAYOUT` or `PAGE` renders only in a managed document,
including when it inherits the default hook. Layouts belong above the selected
Page; dispatch rejects them after sealing or inside Suspense/captures/fallbacks.
Sync, async, Send, `to_async` and `to_send` obey the same role contract. Plain
`WebContext::new()`, `render_to_string`, or `.without_head()` fails with
`HeadError::ManualMode`. Ordinary visual wrappers keep `COMPONENT` for manual
rendering or use inside a Page. `to_send_static` rejects both metadata roles.

Sync hooks return `impl SyncHeadOperation` and retain their `NoHead` absence
marker. Send hooks use `render_head_send`; their trait exposes
`impl Future<Output = Result<(), WriteError>> + Send`, and implementations may use
`async fn` returning `Result`.

Use `cx.head_mut().title(value)?` and related checked setters inside the hook.
For several fields, pass `proa::HeadMetadata { title: value.into(),
description: summary.into(), ..Default::default() }` to
`cx.head_mut().metadata(...)`. This is an atomic patch: omitted fields inherit,
and invalid fields leave the whole patch unapplied. `title_template`,
`canonical`, and `open_graph` are also supported, alongside typed Twitter cards,
page-level robots directives, icons, alternates, manifests, authors, and
verification tokens. Each field defaults to `HeadValue::Inherit`; use
`HeadValue::Clear` for explicit removal and `HeadTitle::absolute(value).into()`
for an absolute title. Lists replace entire inherited lists; Open Graph and
Twitter patch individual properties. `FrameworkBuilder::with_robots(RobotsTxt)`
continues to configure the separate `/robots.txt` file.

Place the owned `{cx.head()}` outlet inside the document's `<head>`. Select managed
mode before rendering with `RouteResponse::with_head(HeadConfig)` or app-wide
`FrameworkBuilder::with_head`. Outside HTTP, `RouteResponse::render_to_bytes`
finalizes the same managed document with no server or runtime. Head preparation
ends before the Page body.
Suspense, captures and fallbacks are body-only. Raw `.render(cx)` calls skip hooks;
macro composition and framework helpers dispatch them.

See [the implementation contract](../../design/metadata-api-proposal.md) and
[the code-first metadata guide](../../../proa_marketing/src/docs/framework/metadata.mdx).
