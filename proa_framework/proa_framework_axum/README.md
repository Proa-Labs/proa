# proa_framework_axum

Axum/Tokio adapter that wires Proa's rendering core (`proa_core`,
`proa_macros`) to an HTTP server. It handles routing, island hydration, static
assets, and metadata layouts behind a single Axum router.

This crate is the glue between a page component and an HTTP response. If you
are writing a component, start with `proa_core` and `proa_macros`. If you are
wiring a component into an Axum server, you want this crate. If you are
adapting Proa to a different server framework or async runtime, use
[`proa_framework_core`](../proa_framework_core/README.md) instead.

## How it relates to proa_framework_core

```
proa_core / proa_stream         render engine: bytes into caller-owned buffers
            |
proa_framework_core             contracts: routes, metadata, manifests, response staging
            |
proa_framework_axum  <- you are here  axum Router, stream executors, static assets, hardening
```

The split is deliberate: `proa_framework_core` defines what a route,
manifest, and response *are*, with no dependency on axum or (with default
features off) any async runtime. This crate is the tokio + axum
implementation of those contracts, and the layer that owns everything
IO-shaped: sockets, threads, clocks, channels. The clearest example is
streaming: Proa permits render futures to be `!Send`, so the response contract
preserves `FrameworkStreamFactory::Send | Local`. Send streams go straight to
Axum. Local streams are admitted to a small persistent pinned-worker pool with
bounded queued/active work and byte-bounded per-response transport. Both paths
prepare their first item asynchronously before the service returns the response
head. A different adapter can replace exactly that execution layer and reuse
everything in `proa_framework_core` unchanged. See the
[`Send` and runtime-portability decision](../proa_framework_core/README.md#send-policy-and-runtime-portability).
The rule that keeps the boundary honest: if a change needs a timer, a spawn,
or a socket, it belongs here, never in the engine crates, and CI enforces this
by failing if tokio appears in the engine crates' no-default-features
dependency trees.

## Modules

| Module | Purpose |
|--------|---------|
| `route` | `Route`, `RouteResponse`, layouts, metadata cascade, route context layer |
| `static_service` | Serves embedded static assets (`EmbeddedStaticService`) |
| `public_assets` | Startup URL resolution and manifest-only serving for copied public files |
| `readiness` | Generic, timeout-bounded dependency probes for `/readyz` |
| `server` | Signal-aware Axum accept loop with bounded graceful draining |

For build-time fingerprinting of public images, media and downloads, see
[managed public assets](../../docs/build-output.md). `FrameworkBuilder`
mounts the catalog at startup, from `PROA_PUBLIC_ASSETS` or else from the
directory `proa build` wrote beside the executable, and enables
`cx.url("public/...")` in components, including detached streams.

## Route responses

`RouteResponse::ssr(page)` chooses delivery from the page's render trait.

| Constructor | Delivery |
|-------------|----------|
| `ssr(component)` | A `WebRender` page streams out of order. A sync-only `WebRenderSync` page renders directly into one buffer. |
| `ssr_with_loader(component, loader)` | Stream a `WebRender<L>` page with the supplied typed loader. |
| `ssr_sync(component)` | Render a `WebRenderSync` component synchronously. |
| `ssr(component).buffered()` | Finish an async page before sending status, headers and body. |
| `ssr_async_send(component)` / `ssr_stream_send(component)` | Buffer or directly stream a compiler-proved `WebRenderSend` graph. |

If a root implements both `WebRender` and `WebRenderSync`, use `ssr_stream`
or `ssr_sync` to select its implementation.

Delivery mode and capability remain outside the public representation. All SSR
paths ship baseline security headers by default (`X-Content-Type-Options:
nosn`, `Content-Type: text/html; charset=utf-8`).

Return Axum's `Html`, redirects, JSON, or other ordinary responses directly
when no Proa render is needed. Mount client-rendered SPAs through Axum router
composition.

Wrap slow children of a streamed page in `proa_stream::Suspense` to send
their fallbacks with the shell. When middleware needs the complete response or
a body failure should produce an HTTP 500, buffer the page and await it in
the handler.

```rust,ignore
async fn handler() -> axum::response::Response {
    RouteResponse::ssr(Page).buffered().await
}
```

The render then finishes inside the handler, so every middleware sees the
finished page and a render error as a 500. Returned without `.await`, a
buffered render blocks a multi-thread worker until it finishes, or, on a
current-thread runtime, is finished by `RouteContextLayer` behind an empty
placeholder that inner middleware sees. The explicit `ssr_async` and
`ssr_async_with_loader` constructors also buffer. The local async paths use
the bounded pinned-worker pool. If the full tree implements `WebRenderSend`,
pair `html_send!` with `ssr_async_send(...)` or `ssr_stream_send(...)` to
bypass that pool.

Untimed Suspense children are concurrent futures owned by the response driver,
not one Tokio task per boundary. Timed children are supervised in tasks so
their deadlines still fire while the body is backpressured. Same-turn
completions share one transport batch, and nested children are admitted only
after their parent's replacement reaches the wire.

## Defining a page

A route is an async handler returning a `RouteResponse`; pass the
component itself so the framework renders it in one pass. Rendering to a
`String` first and then returning it as HTML adds an avoidable copy. The normal
`ssr` path owns the standard reusable `RenderBuffer`,
so application pages customize only their loader:

```rust
use proa_core::{DataLoader, WebContext, WebRenderSync, WriteError};
use proa_framework_axum::RouteResponse;
use proa_macros::html_sync;

struct HomePage;

impl<L: DataLoader> WebRenderSync<L> for HomePage {
    fn render(self, cx: &mut WebContext<L>) -> Result<(), WriteError> {
        html_sync! {
            <main class="container mx-auto p-8">
                <h1 class="text-4xl font-bold">"Welcome to Proa"</h1>
            </main>
        }
        .render(cx)
    }
}

pub async fn handler() -> RouteResponse {
    RouteResponse::ssr(HomePage)
}
```

Wire it into a route table with a layout and a render mode, then hand the
result to the builder below:

```rust
use axum::routing::get;
use proa_framework_axum::{router_from_spec, Route, RouteMode};

let (router, computed_metadata) = router_from_spec(vec![Route::layout(
    "",
    &AppLayout,
    vec![Route::page("/", "Home", get(handler)).with_route_mode(RouteMode::Server)],
)]);
```

### Pages and layouts on a router

`PageRoutes` registers Pages directly on an Axum `Router`, without a handler
per Page:

```rust
use axum::Router;
use proa_framework_axum::PageRoutes;

Router::new()
    .page_html("/", Overview::default()) // HTML
    .page("/billing", Billing::new)      // HTML and Markdown
    .layout(Workspace::new)             // around every Page above
```

- A Page sets its title in `render_head`. If it needs data from the request,
  pass a constructor that takes Axum extractors. Both `Billing::new` taking
  an `Account` and the tuple constructor of `struct Billing(Account)` work.
- A status or header set in `render_head` applies to HTML and Markdown.
- A `WebRenderSync` Page is sent once it is complete, so an error is a 500. A
  `WebRender` Page streams automatically. After head publication, independent
  `Suspense` sections load together. Browsers see fallbacks and swaps. Tools
  like `curl`, link previews and recognized crawlers receive resolved HTML in
  document order. Use `.stream_in_order()` after `.layout(...)` for a section
  that needs in-order HTML in browsers too.
- `.page` answers `/billing` with Markdown when `Accept` asks for it, or when an
  AI product such as `Claude-User` or `ChatGPT-User` fetches the page for a
  person and `Accept` allows it. `/billing.md` is always Markdown. Search
  crawlers get HTML unless they explicitly request Markdown.
- Honor `Vary: Accept` and `Vary: User-Agent` when caching automatic HTML
  streams downstream. `PageCacheLayer` uses in-order HTML for every cacheable
  stream, keeping one copy. A reader can get that cached HTML and follow its
  link to `/billing.md`. Markdown selected implicitly for a reader is private
  and never enters the cache.
- `.page` requires `MdRenderSync` or `MdRender`. Use `.page_html` for a Page
  without Markdown.
- `.layout` covers nested routers, and layouts stack. A layout can take an
  extractor before its child, which reads the router's state, so call `.layout`
  before `.with_state`. If that extractor rejects the request, neither the HTML
  nor the Markdown is served, and a `PageCacheLayer` never stores a Page inside
  such a layout. Other handlers on the router are not covered; guard those with
  middleware.
- An access check must be an extractor. Markdown leaves out a layout's HTML, and
  a page cache hit skips its `render_head`.
- With `FrameworkBuilder`, ordinary links between Pages share the deepest
  matching layout in browsers with Navigation API support. An open menu,
  sidebar scroll position and RSJS islands in that layout stay mounted.
  The server still handles each request. A change to the workspace shown by
  the layout replaces that workspace. Use `data-proa-reload` on an anchor or
  `.without_layout_navigation()` after a group of Pages to use document visits.
  A scripted `location.assign(url)` still starts a document visit. If you rely
  on `beforeunload` to guard unsaved changes, use `.without_layout_navigation()`
  for those Pages. A Back or Forward visit can commit before the outlet changes.
  Merge routers before passing them to a single `FrameworkBuilder`.
  If you apply `RouteContextLayer` yourself, `context.wrap(routes)` installs the
  layer and serves the navigation module. Call it once on the combined router.
  Merge the Page routers before wrapping them. Proa reserves `/_proa/visit`,
  a versioned `/_proa/navigation.*.js` route and the `.proa-layout` and
  `.proa-layout-catchall` child paths for internal route matching.
  See [persistent layouts](../../proa_marketing/src/docs/framework/linking.mdx#persistent-layouts)
  for script lifecycles and a large navigation menu example.
- Pages get a default HTML document and a managed head. Replace the document
  with `.document(...)`.
- A router with its own state implements `PageState` to name its data loader.
- `route_url(cx, "/w/{org}/billing")` fills captures from the current request.

The [Page router guide](../../proa_marketing/src/docs/framework/page-router.mdx)
walks through a small application and how to migrate an existing route.
[`examples/desk`](../../examples/desk) demonstrates a request-dependent layout.
The [Proa website](../../proa_marketing/src/app) registers its marketing
pages, blog and documentation on nested routers.

## Composing a server

```rust
use std::time::Duration;
use proa_framework_axum::FrameworkBuilder;

let app = FrameworkBuilder::new()
    .with_dynamic_routes(my_router())
    .with_static_service(proa_framework_axum::standalone_static_router("dist"))
    .build();

let listener = tokio::net::TcpListener::bind("0.0.0.0:3000").await?;
proa_framework_axum::serve(listener, app, Duration::from_secs(30)).await?;
```

Here, `/static/app.css` reads `dist/app.css` at runtime. Deploy the trusted
`dist` directory with the server. The path is relative to the process's
working directory, so use an absolute path if that directory can change.

To bundle the stylesheet with `proa build`, put it in `public/` and link to
it with `cx.url("public/app.css")`. This requires no separate directory mount.

Proa uses Axum 0.8. Use `/{id}` for a capture and `/{*path}` for a catch-all
when registering routes on an `axum::Router`. Proa's declarative `Route`
also accepts the earlier `/:id` and `/*path` spellings.

`FrameworkBuilder::build()` returns an `axum::Router`, so anything downstream of it (middleware, nesting under another router, tracing, CORS) works via the standard Axum / tower ecosystem.

### Rendering without a server

`RouteResponse::render_to_bytes` finalizes one response into a complete HTML
document with no listener, no island manifest, and no async runtime. It is
available on this crate's `RouteResponse` and on `proa_framework_core`'s, so a
static renderer can skip Axum and tokio entirely. Static exports and snapshot
tests get the same managed head and RSJS runtime tags a served route would.
Async plans render buffered, a non-2xx status is an error, and no route context
is installed, so pages that read route metadata, route params, or the base
path should go through the built router with `oneshot` instead:

```rust,ignore
let html = RouteResponse::ssr(RootDocument { children: HomePage })
    .with_head(HeadConfig::default())
    .render_to_bytes()?;
std::fs::write("output/index.html", html)?;
```

`proa_framework_axum::serve` waits for Ctrl-C or SIGTERM, immediately stops
accepting new connections, and starts the supplied drain deadline at that
moment. Accepted connections may finish normally during the drain window. At
the deadline, the helper aborts the remaining connection tasks; dropping a
Proa streaming body also cancels its pending render stream and stalled
`Suspense` boundaries. The default used by generated sites is
`DEFAULT_GRACEFUL_SHUTDOWN_TIMEOUT` (30 seconds), and applications can pass a
different duration directly.

These lifecycle guarantees belong to this serve helper. An application that
calls `axum::serve` itself owns its signal handling, deadline, task tracking,
and streamed-body cancellation policy.

### Sitemaps and robots.txt

Configure discovery endpoints on the same builder so they share its public origin
and mount prefix:

```rust
use proa_framework_axum::{BasePath, FrameworkBuilder, RobotsTxt, SitemapUrl};

let app = FrameworkBuilder::new()
    .with_base_path(BasePath::new("/apps/demo")?)
    .with_public_origin("https://example.com")?
    .with_sitemap([SitemapUrl::new("/")?, SitemapUrl::new("/pricing")?])
    .with_robots(RobotsTxt::new().disallow("/admin")?)
    .try_build()?;
```

The sitemap contains `https://example.com/apps/demo/pricing`; robots.txt contains
`Disallow: /apps/demo/admin` and advertises the prefixed sitemap automatically.
Both endpoints are opt-in and rendered once at startup using the final builder
configuration. `try_build()` returns discovery configuration errors; `build()`
panics on them. Custom/dynamic handlers can still use the standalone document and
response helpers.

Absolute sitemap and index entries must resolve inside the final base path
directory. `try_build()` returns `DiscoveryError::OutsideBasePath` for an
out-of-mount URL, including one that escapes through literal or encoded `..`.
Local paths cannot traverse above the application root. Discovery URLs reject
fragments, controls, and raw excluded URI characters; percent-encode URL data
before passing it to the API. Robots sitemap links may still use other origins.

Incoming routes remain `/sitemap.xml` and `/robots.txt`. A prefix-stripping proxy
must expose `/robots.txt` at the origin root in addition to forwarding mounted app
paths. Do not register overlapping custom discovery handlers on this builder.

See the [complete application example](../../proa_marketing/src/docs/framework/sitemaps.mdx#run-an-application)
for application route setup, environment configuration, listener binding, and `serve()`.
Sitemap entries are explicit; registering a page route does not add it automatically.

Use `.with_sitemaps(files)` for multiple documents. Each
`SitemapFile::new("products-0", urls)?` is served at `/sitemap-products-0.xml`;
`/sitemap.xml` becomes an index linking to the documents, and robots.txt
advertises that index. Supply an awaited application generator with
`.with_sitemaps(generate_sitemaps(&db).await?)`. Generation and rendering happen
once at startup; requests serve cached bytes. The last `with_sitemap` or
`with_sitemaps` call replaces the previous configuration.

IDs must be unique, nonempty ASCII letters/digits/`-`/`_`; an empty file list is
an error. Each sitemap and index is limited to 50,000 entries and 50 MiB of
uncompressed XML. Use smaller batches for long URLs. For application-managed
refresh or dynamic responses, use `SitemapIndex` and `sitemap_index_xml` alongside
the existing standalone sitemap helpers.

[Robots.txt](../../proa_marketing/src/docs/framework/robots.mdx) uses the same
application-owned async generation pattern:
`.with_robots(generate_robots(&db).await?)`. Generate a `RobotsTxt` at startup;
requests serve its cached text, with the final builder mount applied once and
an automatic sitemap/index link. There is one robots.txt per origin.

`RobotsTxt::group_agents(["Applebot", "Bingbot"])?` shares rules across bots.
Per-group options include `.crawl_delay(Duration::from_millis(1500))` for exact
seconds and `.directive("Request-Rate", "10/1m")?` for crawler extensions.
`.host("https://example.com")?` sets an optional explicit host; repeated
`.sitemap(...)` calls add sitemap links. Extension support depends on the bot;
Google ignores crawl delay. Application-wide rules cover the bare mount and
its query variants; literal `*`/`$` in a mount are escaped independently of rule
operators. Custom directives reject comments, control
characters, malformed names, and reserved fields, while permitting spaces in
values. Only allow/disallow rules receive the base path.

User-agent tokens follow [RFC 9309 §2.2.1](https://www.rfc-editor.org/rfc/rfc9309.html#section-2.2.1).
The builder and response helper reject robots documents above
[Google's 500 KiB limit](https://developers.google.com/crawling/docs/robots-txt/robots-txt-spec#file-format).
Other adapters can use `RobotsTxt::try_render_txt()` for the same check.

### Liveness and readiness

Liveness and readiness should not share dependency policy:

- `/healthz` answers whether the process is alive. Keep it cheap and independent
  of databases, caches, and APIs; a liveness failure usually tells an
  orchestrator to restart the process.
- `/readyz` answers whether this process should receive application traffic.
  Check only dependencies required to serve that traffic; a readiness failure
  should remove the instance from service without forcing a restart.

The generated site mounts the cheap `/healthz` liveness endpoint. It
intentionally does not mount an always-ready `/readyz`: that would claim
dependency readiness without checking a dependency. Add an honest application
probe by merging a `Readiness` router:

```rust,ignore
use std::time::Duration;
use proa_framework_axum::Readiness;

let database_readiness = Readiness::new("database", {
    let pool = pool.clone();
    move || {
        let pool = pool.clone();
        async move {
            // Replace this with the cheapest operation that proves the
            // application's required database path can accept work.
            pool.acquire().await.map(drop)
        }
    }
})
.with_timeout(Duration::from_secs(1));

let app = app.merge(database_readiness.into_router());
```

`into_router()` mounts GET and HEAD `/readyz`; `into_route()` returns a
`MethodRouter` for a custom path or nested router. Compose several required
dependencies inside one async probe using the application's desired
short-circuiting or concurrency policy.

Every request runs a fresh probe, so failures are not sticky and simultaneous
requests do not serialize behind shared framework state. Success is exactly
`200` with `ready\n`; probe failure or timeout is exactly `503` with
`not ready\n`. Both outcomes are `text/plain; charset=utf-8` and carry
`Cache-Control: no-store`. Internal errors and timeout durations are written to
structured logs, never to the public body. The default deadline is
`DEFAULT_READINESS_TIMEOUT` (2 seconds).

The framework does not spawn probe tasks. If the handler request future is
dropped, its timeout and probe futures are dropped too. Dependency clients
should therefore use cancellation-safe async operations.

### Strict script Content Security Policy

Turn it on with one builder call:

```rust,ignore
let app = FrameworkBuilder::new()
    .with_strict_csp()
    .build();
```

Each request gets a fresh 128-bit nonce, installed as a
`proa_framework_axum::CspNonce` request extension before Proa's route context runs,
and the response carries the matching policy:

```text
default-src 'self'; script-src 'nonce-…' 'strict-dynamic';
style-src 'self' 'unsafe-inline'; object-src 'none';
base-uri 'self'; frame-ancestors 'none'
```

Proa applies that nonce to rsjs state, import maps, module bootstraps, React
props, streaming runtime tags, and every out-of-order boundary swap. Raw
`<script>` tags you write by hand still need their own `nonce` attribute, read
from `cx.csp_nonce()`.

`CspPolicy` adjusts the non-script directives and supports a report-only
rollout:

```rust,ignore
use proa_framework_axum::CspPolicy;

let app = FrameworkBuilder::new()
    .with_csp_policy(
        CspPolicy::strict()
            .with_directive("img-src", "'self' data: https://cdn.example")
            .report_only(true),
    )
    .build();
```

`script-src` is deliberately not settable through `with_directive`, since
replacing it would drop the nonce; use `allow_script_source` to append extra
sources. The layer leaves an existing `Content-Security-Policy` header alone,
so a single handler can set its own policy.

In CSP Level 3 browsers, `'strict-dynamic'` makes the nonce, not a broad
same-origin or CDN allowlist, the root of script trust, including dependencies
loaded by a trusted module. Prefer self-hosting production dependencies even
though the default React runtime currently resolves through `esm.sh`. Adding
`'self'` or `https://esm.sh` as compatibility fallbacks permits any matching
script in browsers that do not enforce `'strict-dynamic'`, so treat that as a
deliberate security tradeoff rather than the strict policy.

Do not reuse a nonce across responses or substitute a request ID for
cryptographic randomness. The example keeps inline styles enabled because Proa
applications may intentionally render style attributes; remove that exception
when the application uses classes and external stylesheets exclusively. Script
execution does not require `'unsafe-inline'`.

## Security posture

The framework applies these baseline controls:

- **CRLF / header injection** — all response headers use Axum's typed `HeaderValue`; no user-controlled strings flow into header sinks.
- **SSRF** — no endpoint fetches URLs supplied via query/header.
- **Middleware-trust bypass** — no custom internal header (`X-Proa-*`, `X-Forwarded-*`) is trusted for authorization.
- **Default security headers** — `X-Content-Type-Options: nosniff` and explicit UTF-8 charset are injected on every SSR response (`route/response.rs`, `zero_copy_body.rs`).

## Testing

```
cargo test -p proa_framework_axum --lib
```

Lib tests cover the layout/metadata composition path. Framework integration tests live in this crate's `tests/` directory.
