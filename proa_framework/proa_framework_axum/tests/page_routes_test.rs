// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

//! `PageRoutes` through the real Axum router.

use axum::{
    body::{to_bytes, Body},
    extract::{FromRequestParts, Path, Query, State},
    http::{header, request::Parts, HeaderMap, HeaderName, HeaderValue, Request, StatusCode},
    response::{IntoResponse, Response},
    routing::{any, get},
    Router,
};
use futures::StreamExt as _;
use proa_core::{
    BasePath, ComponentRole, DataLoader, HeadConfig, HeadUrlPolicy, LoadError, LoadKey,
    LoadRequest, LoadValue, MdRender, MdRenderSync, RenderOutcome, SyncHeadOperation, WebContext,
    WebRender, WebRenderSync, WriteError,
};
use proa_framework_axum::{
    route_url, FrameworkBuilder, Outlet, PageCacheLayer, PageRoutes, PageState, Shell,
};
use proa_macros::{html, html_sync, md_sync};
use proa_stream::{DataResolver, Suspense};
use std::{
    future::Future,
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc, Mutex,
    },
    time::Duration,
};
use tokio::sync::Barrier;
use tower::ServiceExt as _;

#[derive(Clone)]
struct Leaf(&'static str);

impl<L: DataLoader> WebRenderSync<L> for Leaf {
    fn render_head(&self, cx: &mut WebContext<L>) -> impl SyncHeadOperation {
        cx.head_mut().title(self.0)
    }
    fn render(self, cx: &mut WebContext<L>) -> Result<(), WriteError> {
        WebRenderSync::render(
            html_sync! {
                <main data-leaf>{self.0}</main>
            },
            cx,
        )
    }
}

impl<L: DataLoader> MdRenderSync<L> for Leaf {
    fn render_md(self, cx: &mut WebContext<L>) -> Result<(), WriteError> {
        MdRenderSync::render_md(md_sync! { "# {self.0}" }, cx)
    }
}

macro_rules! layout {
    ($name:ident, $marker:ident) => {
        struct $name<C>(C);
        impl<L: DataLoader, C: WebRender<L>> WebRender<L> for $name<C> {
            async fn render_head(&self, cx: &mut WebContext<L>) -> Result<(), WriteError> {
                cx.head_mut()
                    .title_template(concat!("%s | ", stringify!($name)))
            }
            fn render(
                self,
                cx: &mut WebContext<L>,
            ) -> RenderOutcome<impl Future<Output = Result<(), WriteError>>> {
                html! { <section class={stringify!($marker)}>{self.0}</section> }.render(cx)
            }
        }
    };
}
layout!(Outer, outer);
layout!(Inner, inner);

fn app(routes: Router) -> Router {
    FrameworkBuilder::new().with_routes(routes).build()
}

async fn send(app: &Router, path: &str, accept: &str) -> Response {
    let request = Request::builder().uri(path).header(header::ACCEPT, accept);
    app.clone()
        .oneshot(request.body(Body::empty()).unwrap())
        .await
        .unwrap()
}

async fn text(response: Response) -> String {
    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    String::from_utf8(bytes.to_vec()).unwrap()
}

async fn html(app: &Router, path: &str) -> (u16, String) {
    let response = send(app, path, "text/html").await;
    (response.status().as_u16(), text(response).await)
}

fn is_markdown(response: &Response) -> bool {
    response.headers()[header::CONTENT_TYPE]
        .to_str()
        .unwrap()
        .starts_with("text/markdown")
}

#[tokio::test]
async fn page_adds_a_markdown_url_and_page_html_does_not() {
    let docs = Router::new()
        .page("/", Leaf("Index"))
        .page("/about", Leaf("About"))
        .page("/items/{id}", Leaf("Item"))
        .page_html("/plain", Leaf("Plain"))
        .layout(Outer);
    let app = app(Router::new().nest("/docs", docs));
    for (path, markdown, title) in [
        ("/docs", "/docs/index.md", "Index"),
        ("/docs/about", "/docs/about.md", "About"),
        ("/docs/items/a%26b", "/docs/items/a%26b/index.md", "Item"),
    ] {
        let response = send(&app, path, "text/html").await;
        assert_eq!(response.status(), 200, "{path}");
        let link = response.headers()[header::LINK].to_str().unwrap();
        assert!(link.starts_with(&format!("<{markdown}>;")), "{link}");
        assert_eq!(response.headers()[header::VARY], "Accept");
        let body = text(response).await;
        assert!(body.contains(&format!("<title>{title} | Outer</title>")));

        for (path, accept) in [(path, "text/markdown"), (markdown, "text/html")] {
            let response = send(&app, path, accept).await;
            assert_eq!(response.status(), 200, "{path} {accept}");
            assert!(is_markdown(&response), "{path} {accept}");
            assert!(!response.headers().contains_key(header::LINK));
            assert_eq!(text(response).await.trim(), format!("# {title}"));
        }
    }
    let plain = send(&app, "/docs/plain", "text/markdown").await;
    assert!(!is_markdown(&plain) && !plain.headers().contains_key(header::LINK));
    assert_eq!(html(&app, "/docs/plain.md").await.0, 404);
}

#[tokio::test]
async fn the_markdown_link_works_wherever_the_app_is_mounted() {
    let built = |base: &str| {
        let area = Router::new().page("/{id}", Leaf("Area"));
        let routes = Router::new()
            .page("/", Leaf("Index"))
            .page("/about", Leaf("About"))
            // Not the mount, although it looks the same.
            .page("/apps/intro", Leaf("Intro"))
            .nest("/area", area);
        FrameworkBuilder::new()
            .with_base_path(BasePath::new(base).unwrap())
            .with_routes(routes)
            .build()
    };
    let outer = Router::new;
    let dispatch = move |request: axum::extract::Request| built("").oneshot(request);
    for (index, stripped, app) in [
        ("/", "", built("")),
        ("/", "/apps", built("/apps")),
        ("/apps", "", outer().nest("/apps", built("/apps"))),
        ("/apps/", "", outer().nest("/apps/", built("/apps"))),
        ("/apps", "", outer().nest_service("/apps", built("/apps"))),
        ("/apps", "", outer().nest("/apps", built(""))),
        ("/v2", "/apps", outer().nest("/v2", built("/apps"))),
        ("/v2", "/apps", outer().nest("/v2", built("/apps/v2"))),
        ("/t/acme", "", outer().nest("/t/{org}", built("/t/acme"))),
        (
            "/",
            "",
            outer()
                .route("/", any(dispatch))
                .route("/{*path}", any(dispatch)),
        ),
    ] {
        let mount = index.trim_end_matches('/');
        for (path, title) in [
            (index.to_owned(), "Index"),
            (format!("{mount}/about"), "About"),
            (format!("{mount}/apps/intro"), "Intro"),
            (format!("{mount}/area/7"), "Area"),
        ] {
            let case = format!("{path} {stripped:?}");
            let response = send(&app, &path, "text/html").await;
            assert_eq!(response.status(), 200, "{case}");
            let link = response.headers()[header::LINK].to_str().unwrap();
            let link = link.split_once('>').unwrap().0.strip_prefix('<').unwrap();
            // The proxy in front of the app removes this prefix.
            let target = link.strip_prefix(stripped).unwrap();
            let markdown = send(&app, target, "*/*").await;
            assert!(is_markdown(&markdown), "{case}: {link}");
            assert!(text(markdown).await.contains(title), "{case}: {link}");
        }
    }
}

#[tokio::test]
async fn the_markdown_link_keeps_the_query_the_page_read() {
    struct Search(Query<Vec<(String, String)>>);
    impl Search {
        fn term(self) -> Option<String> {
            let Self(Query(pairs)) = self;
            pairs.into_iter().next().map(|(_, value)| value)
        }
    }
    impl WebRenderSync for Search {
        const ROLE: ComponentRole = ComponentRole::PAGE;
        fn render(self, cx: &mut WebContext) -> Result<(), WriteError> {
            WebRenderSync::render(
                html_sync! {
                    <main>{self.term()}</main>
                },
                cx,
            )
        }
    }
    impl MdRenderSync for Search {
        fn render_md(self, cx: &mut WebContext) -> Result<(), WriteError> {
            let term = self.term().unwrap_or_default();
            MdRenderSync::render_md(md_sync! { "Results for {term}" }, cx)
        }
    }
    let app = app(Router::new().page("/search", Search));
    for (query, linked, term) in [
        ("?q=rust&page=2", "?q=rust&page=2", "rust"),
        ("?q=%3Cb%3E", "?q=%3Cb%3E", "b"),
        // Valid in a request line, but not in a header.
        ("?q=café|{x}", "?q=caf%C3%A9%7C%7Bx%7D", "café"),
        ("?", "", ""),
        ("", "", ""),
    ] {
        let response = send(&app, &format!("/search{query}"), "text/html").await;
        let link = response.headers()[header::LINK].to_str().unwrap();
        let target = format!("/search.md{linked}");
        assert!(link.starts_with(&format!("<{target}>;")), "{query}: {link}");
        let markdown = text(send(&app, &target, "*/*").await).await;
        assert!(markdown.contains(term), "{query}: {markdown}");
    }
    // The link is a hint. It must not make the response head too large.
    let long = format!("/search?q={}", "x".repeat(5000));
    let response = send(&app, &long, "text/html").await;
    assert_eq!(response.status(), 200);
    assert!(!response.headers().contains_key(header::LINK));
}

#[tokio::test]
async fn the_markdown_link_repeats_the_requested_path() {
    let item = Router::new().page("/items/{id}", Leaf("Item"));
    let routes = Router::new()
        .page("/w/{org}", Leaf("Org"))
        .page("/{org}/about", Leaf("About"))
        .nest("/orgs/{id}", item);
    let app = app(routes);
    for (path, markdown) in [
        // Both captures are called `id`.
        ("/orgs/1/items/2", "/orgs/1/items/2/index.md"),
        ("/w/a%2Fb", "/w/a%2Fb/index.md"),
        ("/w/café", "/w/caf%C3%A9/index.md"),
        // Browsers read `/\\` as `//`, which starts another site's address.
        ("/\\evil.example/about", "/%5Cevil.example/about.md"),
    ] {
        let response = send(&app, path, "text/html").await;
        assert_eq!(response.status(), 200, "{path}");
        let link = response.headers()[header::LINK].to_str().unwrap();
        assert!(link.starts_with(&format!("<{markdown}>;")), "{link}");
        assert!(is_markdown(&send(&app, markdown, "*/*").await), "{path}");
    }
}

const CHROME: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 \
    (KHTML, like Gecko) Chrome/143.0.0.0 Safari/537.36";
const CHATGPT: &str = "Mozilla/5.0 AppleWebKit/537.36 (KHTML, like Gecko); compatible; \
    ChatGPT-User/1.0; +https://openai.com/bot";
const BROWSER_ACCEPT: &str = "text/html,application/xhtml+xml,application/xml;q=0.9,*/*;q=0.8";

async fn fetch(app: &Router, path: &str, agent: &str, accept: Option<&str>) -> Response {
    let mut request = Request::builder()
        .uri(path)
        .header(header::USER_AGENT, agent);
    if let Some(accept) = accept {
        request = request.header(header::ACCEPT, accept);
    }
    let request = request.body(Body::empty()).unwrap();
    app.clone().oneshot(request).await.unwrap()
}

#[tokio::test]
async fn an_agent_reading_for_a_person_gets_markdown_unless_it_asks_for_html() {
    let routes = Router::new()
        .page("/about", Leaf("About"))
        .page_html("/plain", Leaf("Plain"));
    let app = app(routes);
    let claude = "Claude-User (claude-code/2.1; +https://support.anthropic.com/)";
    let gemini_cli = "Mozilla/5.0 (compatible; Google-Gemini-CLI/1.0; \
        +https://github.com/google-gemini/gemini-cli)";
    let googlebot = "Mozilla/5.0 (compatible; Googlebot/2.1; +http://www.google.com/bot.html)";
    let gptbot = "Mozilla/5.0 AppleWebKit/537.36 (KHTML, like Gecko); compatible; GPTBot/1.4";
    for (agent, accept, markdown) in [
        (CHATGPT, Some(BROWSER_ACCEPT), true),
        (CHATGPT, None, true),
        (claude, Some("*/*"), true),
        (claude, Some("text/markdown, text/html, */*"), true),
        (claude, Some("text/markdown, text/html;q=0.9"), true),
        (claude, Some("text/html"), false),
        (claude, Some("text/html, text/markdown;q=0.5"), false),
        (claude, Some("text/markdown;q=0, */*"), false),
        (gemini_cli, Some("*/*"), true),
        ("GoogleAgent-URLContext", Some("*/*"), true),
        (CHROME, Some(BROWSER_ACCEPT), false),
        (CHROME, Some("text/markdown"), true),
        (googlebot, Some("*/*"), false),
        (gptbot, Some("*/*"), false),
        ("curl/8.7.1", Some("*/*"), false),
        ("axios/1.13.2", Some("text/markdown, text/html, */*"), true),
    ] {
        let response = fetch(&app, "/about", agent, accept).await;
        assert_eq!(is_markdown(&response), markdown, "{agent} {accept:?}");
        assert_eq!(response.headers()[header::VARY], "Accept");
        // Without Markdown there is nothing to choose.
        let plain = fetch(&app, "/plain", agent, accept).await;
        assert!(!is_markdown(&plain) && plain.status() == 200);
    }
}

#[tokio::test]
async fn an_agents_markdown_never_reaches_a_browser_through_the_page_cache() {
    #[derive(Clone)]
    struct Counted(Arc<AtomicUsize>);
    impl WebRenderSync for Counted {
        const ROLE: ComponentRole = ComponentRole::PAGE;
        fn render(self, cx: &mut WebContext) -> Result<(), WriteError> {
            self.0.fetch_add(1, Ordering::SeqCst);
            WebRenderSync::render(
                html_sync! {
                    <main>"HTML"</main>
                },
                cx,
            )
        }
    }
    impl MdRenderSync for Counted {
        fn render_md(self, cx: &mut WebContext) -> Result<(), WriteError> {
            MdRenderSync::render_md(md_sync! { "Markdown" }, cx)
        }
    }
    let renders = Arc::new(AtomicUsize::new(0));
    let routes = Router::new()
        .page("/about", Counted(Arc::clone(&renders)))
        .layer(PageCacheLayer::new("build"));
    let app = app(routes);
    // The same URL and `Accept`, so only the user agent tells them apart.
    for (agent, expected) in [
        (CHATGPT, "Markdown"),
        (CHROME, "HTML"),
        (CHATGPT, "Markdown"),
        (CHROME, "HTML"),
    ] {
        let response = fetch(&app, "/about", agent, Some(BROWSER_ACCEPT)).await;
        // Caches outside the application do not key on `User-Agent` at all.
        let control = response.headers()[header::CACHE_CONTROL].clone();
        assert_eq!(
            control == "private, no-store",
            expected == "Markdown",
            "{control:?}"
        );
        assert!(text(response).await.contains(expected), "{agent}");
    }
    assert_eq!(renders.load(Ordering::SeqCst), 1, "the HTML must be cached");
}

const CDN: HeaderName = HeaderName::from_static("cdn-cache-control");

/// A streamed Page that sets a status and a header in `render_head`.
#[derive(Clone)]
struct Decides(u16, HeaderName, &'static str);
impl WebRender for Decides {
    async fn render_head(&self, cx: &mut WebContext) -> Result<(), WriteError> {
        let response = cx.response_mut();
        response.set_status(StatusCode::from_u16(self.0).unwrap());
        response.append_header(self.1.clone(), HeaderValue::from_static(self.2));
        cx.head_mut().title("Unused in Markdown")
    }
    fn render(
        self,
        cx: &mut WebContext,
    ) -> RenderOutcome<impl Future<Output = Result<(), WriteError>>> {
        WebRender::render(
            html! {
                <main>"Body"</main>
            },
            cx,
        )
    }
}
impl MdRenderSync for Decides {
    fn render_md(self, cx: &mut WebContext) -> Result<(), WriteError> {
        MdRenderSync::render_md(md_sync! { "Body" }, cx)
    }
}

#[tokio::test]
async fn render_head_decides_the_response_for_both_formats() {
    struct Closed<C>(C);
    impl<C: WebRender> WebRender for Closed<C> {
        const ROLE: ComponentRole = ComponentRole::LAYOUT;
        async fn render_head(&self, cx: &mut WebContext) -> Result<(), WriteError> {
            cx.response_mut().set_status(StatusCode::FORBIDDEN);
            cx.head_mut().title_template("%s | Closed")
        }
        fn render(
            self,
            cx: &mut WebContext,
        ) -> RenderOutcome<impl Future<Output = Result<(), WriteError>>> {
            self.0.render(cx)
        }
    }
    let app = app(Router::new()
        .page("/closed", Leaf("Closed"))
        .layout(Closed)
        .page("/moved", Decides(303, header::LOCATION, "/new"))
        .page("/empty", Decides(204, header::SET_COOKIE, "a=b"))
        .page(
            "/linked",
            Decides(200, header::LINK, "</app.css>; rel=preload"),
        ));
    for (path, status, name, value) in [
        ("/closed", 403, header::VARY, "Accept"),
        ("/moved", 303, header::LOCATION, "/new"),
        ("/empty", 204, header::SET_COOKIE, "a=b"),
        ("/linked", 200, header::LINK, "</app.css>; rel=preload"),
    ] {
        for accept in ["text/html", "text/markdown"] {
            let response = send(&app, path, accept).await;
            assert_eq!(response.status(), status, "{path} {accept}");
            let values = response.headers().get_all(&name).iter();
            assert_eq!(
                values.filter(|found| *found == value).count(),
                1,
                "{path} {accept}"
            );
            // A Page's own link does not replace the one to its Markdown.
            let mut links = response.headers().get_all(header::LINK).iter();
            let advertised = links.any(|link| link.to_str().unwrap().contains(".md>"));
            assert_eq!(advertised, accept == "text/html", "{path} {accept}");
            assert_eq!(text(response).await.is_empty(), status == 204, "{path}");
        }
    }
}

#[tokio::test]
async fn an_agents_markdown_overrides_a_public_cdn_policy() {
    let app = app(Router::new().page("/", Decides(200, CDN, "public, max-age=600")));
    let response = fetch(&app, "/", CHATGPT, Some(BROWSER_ACCEPT)).await;
    assert!(is_markdown(&response));
    for name in [header::CACHE_CONTROL, CDN] {
        let values: Vec<_> = response.headers().get_all(&name).iter().collect();
        assert_eq!(values, ["private, no-store"], "{name}");
    }
    // The Page's own policy stands where the URL and `Accept` are enough.
    let response = fetch(&app, "/", CHROME, Some(BROWSER_ACCEPT)).await;
    assert_eq!(response.headers()[&CDN], "public, max-age=600");
}

struct Refused;
impl<S: Sync> FromRequestParts<S> for Refused {
    type Rejection = StatusCode;
    async fn from_request_parts(parts: &mut Parts, _: &S) -> Result<Self, StatusCode> {
        match parts.headers.contains_key("x-member") {
            true => Ok(Self),
            false => Err(StatusCode::UNAUTHORIZED),
        }
    }
}

#[tokio::test]
async fn a_page_cache_cannot_skip_a_layouts_extractor() {
    let cache = || PageCacheLayer::new("build");
    let guard = |_: Refused, child: Outlet| Inner(child);
    let page = || Router::new().page_html("/", Leaf("Secret"));
    for (order, routes) in [
        ("cache inside", page().layer(cache()).layout(guard)),
        ("cache outside", page().layout(guard).layer(cache())),
        ("two caches", {
            let inner = page().layer(cache());
            inner.layout(guard).layer(cache())
        }),
    ] {
        let app = app(routes);
        let member = Request::builder().uri("/").header("x-member", "1");
        let member = member.body(Body::empty()).unwrap();
        let response = app.clone().oneshot(member).await.unwrap();
        assert_eq!(response.headers()["x-proa-page-cache"], "BYPASS", "{order}");
        assert!(text(response).await.contains("Secret"), "{order}");
        assert_eq!(html(&app, "/").await.0, 401, "{order}");
    }
    // A layout that takes only its child leaves the Page as public as it was.
    let app = app(page().layout(Inner).layer(cache()));
    for status in ["MISS", "HIT"] {
        let response = send(&app, "/", "text/html").await;
        assert_eq!(response.headers()["x-proa-page-cache"], status);
        text(response).await;
    }
}

#[tokio::test]
async fn a_nested_page_cache_keeps_each_prefix_apart() {
    struct Shop(Path<String>);
    impl WebRenderSync for Shop {
        const ROLE: ComponentRole = ComponentRole::PAGE;
        fn render(self, cx: &mut WebContext) -> Result<(), WriteError> {
            let Self(Path(name)) = self;
            WebRenderSync::render(
                html_sync! {
                    <main>{name}</main>
                },
                cx,
            )
        }
    }
    let cache = PageCacheLayer::new("build");
    let page = |title| {
        let routes = Router::new().page_html("/", Leaf(title));
        routes.layer(cache.clone())
    };
    let shop = Router::new().page_html("/", Shop).layer(cache.clone());
    let routes = Router::new()
        .nest("/shops/{shop}", shop)
        .nest("/docs", page("Docs"))
        .nest_service("/blog", page("Blog"));
    let app = app(routes);
    for status in ["MISS", "HIT"] {
        for (path, expected) in [
            ("/shops/acme", "acme"),
            ("/shops/globex", "globex"),
            ("/docs", "Docs"),
            ("/blog", "Blog"),
        ] {
            let response = send(&app, path, "text/html").await;
            assert_eq!(response.headers()["x-proa-page-cache"], status, "{path}");
            let body = text(response).await;
            assert!(
                body.contains(&format!(">{expected}</main>")),
                "{path}: {body}"
            );
        }
    }
}

#[tokio::test]
async fn requests_that_cannot_share_a_render_do_not_wait_for_each_other() {
    // Finishes only when two requests render at the same time.
    #[derive(Clone)]
    struct Meet(Arc<Barrier>);
    impl WebRender for Meet {
        const ROLE: ComponentRole = ComponentRole::PAGE;
        fn render(
            self,
            cx: &mut WebContext,
        ) -> RenderOutcome<impl Future<Output = Result<(), WriteError>>> {
            RenderOutcome::pending(async move {
                self.0.wait().await;
                WebRenderSync::render(
                    html_sync! {
                        <main>"Met"</main>
                    },
                    cx,
                )
            })
        }
    }
    impl MdRender for Meet {
        fn render_md(
            self,
            cx: &mut WebContext,
        ) -> RenderOutcome<impl Future<Output = Result<(), WriteError>>> {
            RenderOutcome::pending(async move {
                self.0.wait().await;
                MdRenderSync::render_md(md_sync! { "Met" }, cx)
            })
        }
    }
    let page = || Router::new().page("/", Meet(Arc::new(Barrier::new(2))));
    let cache = || PageCacheLayer::new("build");
    let private = page().layout(|_: HeaderMap, child: Outlet| Inner(child));
    for (agent, routes) in [
        (CHATGPT, page().layer(cache())),
        (CHROME, private.layer(cache())),
    ] {
        let app = app(routes);
        let get = || async { text(fetch(&app, "/", agent, Some(BROWSER_ACCEPT)).await).await };
        let both = async { tokio::join!(get(), get()) };
        let (one, two) = tokio::time::timeout(Duration::from_secs(5), both)
            .await
            .unwrap_or_else(|_| panic!("{agent}: one request waited for the other"));
        assert!(one.contains("Met") && two.contains("Met"), "{agent}");
    }
}

#[tokio::test]
async fn a_page_that_is_never_stored_has_no_cache_deadline() {
    struct Late;
    impl<S: Sync> FromRequestParts<S> for Late {
        type Rejection = StatusCode;
        async fn from_request_parts(_: &mut Parts, _: &S) -> Result<Self, StatusCode> {
            tokio::time::sleep(Duration::from_millis(100)).await;
            Ok(Self)
        }
    }
    struct Slow(#[allow(dead_code)] Late);
    impl WebRender for Slow {
        const ROLE: ComponentRole = ComponentRole::PAGE;
        async fn render_head(&self, cx: &mut WebContext) -> Result<(), WriteError> {
            tokio::time::sleep(Duration::from_millis(100)).await;
            cx.head_mut().title("Slow")
        }
        fn render(
            self,
            cx: &mut WebContext,
        ) -> RenderOutcome<impl Future<Output = Result<(), WriteError>>> {
            WebRender::render(
                html! {
                    <main>"Slow"</main>
                },
                cx,
            )
        }
    }
    impl MdRenderSync for Slow {
        fn render_md(self, cx: &mut WebContext) -> Result<(), WriteError> {
            MdRenderSync::render_md(md_sync! { "Slow" }, cx)
        }
    }
    let cache = || PageCacheLayer::new("build").with_timeout(Duration::from_millis(20));
    let page = || Router::new().page("/", Slow);
    let private = || page().layout(|_: HeaderMap, child: Outlet| Inner(child));
    for (case, agent, app) in [
        ("inside", CHROME, app(private().layer(cache()))),
        ("outside", CHROME, app(private()).layer(cache())),
        ("agent inside", CHATGPT, app(page().layer(cache()))),
        ("agent outside", CHATGPT, app(page()).layer(cache())),
    ] {
        let response = fetch(&app, "/", agent, Some(BROWSER_ACCEPT)).await;
        assert_eq!(response.status(), 200, "{case}");
        assert_eq!(response.headers()["x-proa-page-cache"], "BYPASS", "{case}");
        assert!(text(response).await.contains("Slow"), "{case}");
    }
}

#[tokio::test]
async fn a_layouts_extractor_reads_the_router_state() {
    let state = || AppState {
        store: Arc::default(),
    };
    fn named(State(app): State<AppState>, child: Outlet<Loads>) -> Outer<Outlet<Loads>> {
        app.store.lookups.fetch_add(1, Ordering::SeqCst);
        Outer(child)
    }
    type Loads = DataResolver<Store>;

    let shared = state();
    let routes = Router::new()
        .nest("/in", Router::new().page("/", Leaf("In")).layout(Inner))
        .layout(named)
        .with_state(shared.clone());
    let app = app(routes);
    let (status, body) = html(&app, "/in").await;
    assert!(status == 200 && body.contains("\"outer\""), "{body}");
    assert_eq!(html(&app, "/in/index.md").await.0, 200);
    assert_eq!(shared.store.lookups.load(Ordering::SeqCst), 2);

    // Another state is an error, not a layout that goes missing. A layout that
    // takes only its child does not need one.
    #[derive(Clone)]
    struct Other(AppState);
    impl PageState for Other {
        type Loader = Loads;
        fn loader(&self, parts: &Parts) -> Arc<Loads> {
            self.0.loader(parts)
        }
    }
    let nested = || {
        let inner = Router::new().page_html("/", Leaf("In"));
        Router::<AppState>::new().nest("/in", inner.with_state(Other(state())))
    };
    let wrapped = self::app(nested().layout(Outer).with_state(state()));
    assert_eq!(html(&wrapped, "/in").await.0, 200);
    let wrapped = self::app(nested().layout(named).with_state(state()));
    assert_eq!(html(&wrapped, "/in").await.0, 500);
}

#[tokio::test]
async fn a_layout_wraps_every_page_above_it_and_none_below() {
    let inner = Router::new()
        .page_html("/", Leaf("In"))
        .layout(Inner)
        .page_html("/late", Leaf("Late"));
    let app = app(Router::new()
        .nest("/a", inner)
        .layout(Outer)
        .page_html("/bare", Leaf("Bare")));
    for (path, outer, inner, title) in [
        ("/a", true, true, "In | Inner"),
        ("/a/late", true, false, "Late | Outer"),
        ("/bare", false, false, "Bare"),
    ] {
        let (status, body) = html(&app, path).await;
        assert_eq!(status, 200, "{path}");
        assert_eq!(body.contains("\"outer\""), outer, "{path}: {body}");
        assert_eq!(body.contains("\"inner\""), inner, "{path}: {body}");
        assert!(body.contains(&format!("<title>{title}</title>")), "{body}");
        assert_eq!(body.matches("<html").count(), 1);
        assert_eq!(body.matches("data-leaf").count(), 1);
    }
    let (_, body) = html(&app, "/a").await;
    assert!(body.find("\"outer\"").unwrap() < body.find("\"inner\"").unwrap());
}

#[tokio::test]
async fn registration_seals_inherited_metadata_even_without_a_page_hook() {
    #[derive(Clone)]
    struct Buffered;
    impl WebRenderSync for Buffered {
        fn render(self, cx: &mut WebContext) -> Result<(), WriteError> {
            WebRenderSync::render(
                html_sync! {
                    <main />
                },
                cx,
            )
        }
    }
    #[derive(Clone)]
    struct Streamed;
    impl WebRender for Streamed {
        fn render(
            self,
            cx: &mut WebContext,
        ) -> RenderOutcome<impl Future<Output = Result<(), WriteError>>> {
            WebRender::render(
                html! {
                    <main />
                },
                cx,
            )
        }
    }
    struct Inherited<C>(C);
    impl<C: WebRender> WebRender for Inherited<C> {
        async fn render_head(&self, cx: &mut WebContext) -> Result<(), WriteError> {
            cx.head_mut().title("Inherited")
        }
        fn render(
            self,
            cx: &mut WebContext,
        ) -> RenderOutcome<impl Future<Output = Result<(), WriteError>>> {
            self.0.render(cx)
        }
    }

    let app = app(Router::new()
        .page_html("/buffered", Buffered)
        .page_html("/streamed", Streamed)
        .layout(Inherited));
    for path in ["/buffered", "/streamed"] {
        let (status, body) = html(&app, path).await;
        assert_eq!(status, 200, "{path}: {body}");
        assert_eq!(
            body.matches("<title>Inherited</title>").count(),
            1,
            "{body}"
        );
        assert_eq!(body.matches("<main").count(), 1, "{body}");
    }
}

#[tokio::test]
async fn only_registered_layouts_advertise_matching_outlets() {
    let section = || {
        Router::new()
            .page("/", Leaf("Index"))
            .page_html("/details", Leaf("Details"))
            .layout(Inner)
    };
    let app = app(Router::new()
        .nest("/first", section())
        .nest("/second", section())
        .nest("/full", section().without_layout_navigation())
        .layout(Outer)
        .page_html("/plain", Leaf("Plain")));
    let keys = |body: &str| {
        body.split("<!--proa:outlet:")
            .skip(1)
            .map(|part| part.split_once("-->").unwrap().0.parse::<usize>().unwrap())
            .collect::<Vec<_>>()
    };
    let first = text(send(&app, "/first", "text/html").await).await;
    assert_eq!(first.matches("<!--/proa:outlet-->").count(), 2);
    assert_eq!(first.matches("data-proa-navigation=").count(), 1);
    let outer_inner = keys(&first);
    assert_eq!(outer_inner.len(), 2);
    assert_ne!(outer_inner[0], outer_inner[1]);

    let request = Request::get("/first/details")
        .header("X-Proa-Client", "layout")
        .header("X-Proa-Layout", format!("0.{}", outer_inner[0]))
        .body(Body::empty())
        .unwrap();
    let response = app.clone().oneshot(request).await.unwrap();
    assert_eq!(response.headers()["x-proa-navigation"], "1");
    assert_eq!(
        response.headers()[header::CACHE_CONTROL],
        "private, no-store"
    );
    let payload: serde_json::Value = serde_json::from_str(&text(response).await).unwrap();
    assert_eq!(keys(payload["html"].as_str().unwrap()), outer_inner);
    assert_eq!(payload["assets"], "");

    // A second call to the same constructor is a different layout.
    let second = keys(&html(&app, "/second").await.1);
    assert_eq!(second[0], outer_inner[0]);
    assert_ne!(second[1], outer_inner[1]);
    for path in ["/full", "/plain", "/first/index.md"] {
        let response = send(&app, path, "text/html").await;
        assert_eq!(response.status(), StatusCode::OK, "{path}");
        assert!(!response.headers().contains_key("x-proa-navigation"));
        let body = text(response).await;
        assert!(keys(&body).is_empty());
        assert!(!body.contains("data-proa-navigation"));
        if path == "/full" {
            assert_eq!(body.matches("<section ").count(), 2);
        }
    }
}

#[tokio::test]
async fn layout_payloads_are_private_even_when_the_document_is_cached() {
    let page = |headers: HeaderMap| {
        Leaf(if headers.contains_key("x-proa-static") {
            "Held"
        } else {
            "Full"
        })
    };
    let routes = || Router::new().page_html("/", page).layout(Outer);
    let cache = || PageCacheLayer::new("test");
    for router in [app(routes().layer(cache())), app(routes()).layer(cache())] {
        for held in [false, true, false] {
            let mut request = Request::get("/").header("x-proa-client", "layout");
            if held {
                request = request.header("x-proa-static", "menu");
            }
            let response = router
                .clone()
                .oneshot(request.body(Body::empty()).unwrap())
                .await
                .unwrap();
            assert_eq!(response.headers()["x-proa-page-cache"], "BYPASS");
            assert_eq!(
                response.headers()[header::CACHE_CONTROL],
                "private, no-store"
            );
            let payload: serde_json::Value = serde_json::from_str(&text(response).await).unwrap();
            assert_eq!(
                payload["title"],
                if held { "Held | Outer" } else { "Full | Outer" }
            );
        }
        let _ = html(&router, "/").await;
        let hit = send(&router, "/", "text/html").await;
        assert_eq!(hit.headers()["x-proa-page-cache"], "HIT");
        assert_eq!(hit.headers()["server-timing"], "proa-layout");
        assert_eq!(hit.headers()["x-proa-navigation"], "1");
    }
}

#[tokio::test]
async fn public_layout_requires_anonymous_requests_and_a_matching_route_revision() {
    use proa_framework_axum::PublicLayoutCache;
    let calls = Arc::new(AtomicUsize::new(0));
    let section = || {
        let seen = Arc::clone(&calls);
        Router::new()
            .page("/", move |_: HeaderMap| {
                seen.fetch_add(1, Ordering::SeqCst);
                Leaf("Article")
            })
            .layout(Outer)
    };
    let router = app(Router::new()
        .nest(
            "/docs",
            section().layer(axum::Extension(PublicLayoutCache::new("build.1").unwrap())),
        )
        .nest("/private", section()));
    let request = |path| {
        Request::get(path)
            .header("x-proa-client", "layout")
            .header(header::ACCEPT, "text/html")
    };
    for req in [
        request("/private").header("x-proa-cache", "build.1"),
        request("/docs").header("x-proa-cache", "old"),
        request("/docs")
            .header("x-proa-cache", "build.1")
            .header("x-proa-cache", "build.1"),
        request("/docs")
            .header("x-proa-cache", "build.1")
            .header(header::COOKIE, "id=1"),
        request("/docs")
            .header("x-proa-cache", "build.1")
            .header(header::AUTHORIZATION, "Bearer x"),
        request("/docs")
            .header("x-proa-cache", "build.1")
            .header(header::CACHE_CONTROL, "no-store"),
    ] {
        let response = router
            .clone()
            .oneshot(req.body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::NOT_ACCEPTABLE);
        assert_eq!(
            response.headers()[header::CACHE_CONTROL],
            "private, no-store"
        );
        assert!(!response.headers().contains_key("x-proa-cache"));
    }
    assert_eq!(calls.load(Ordering::SeqCst), 0);
    for tagged in [true, false] {
        let mut req = request("/docs").header(header::CACHE_CONTROL, "no-cache");
        if tagged {
            req = req.header("x-proa-cache", "build.1");
        }
        let response = router
            .clone()
            .oneshot(req.body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let headers = response.headers();
        assert_eq!(headers["x-proa-navigation"], "1");
        assert_eq!(headers[CDN], "private, no-store");
        if tagged {
            assert_eq!(
                headers[header::CACHE_CONTROL],
                "private, max-age=15",
                "{headers:?}"
            );
            assert_eq!(headers["x-proa-cache"], "build.1");
            assert!(headers
                .get_all(header::VARY)
                .iter()
                .any(|h| h == "X-Proa-Cache"));
        } else {
            assert_eq!(headers[header::CACHE_CONTROL], "private, no-store");
            assert!(!headers.contains_key("x-proa-cache"));
        }
    }
    assert_eq!(calls.load(Ordering::SeqCst), 2);
}

#[tokio::test]
async fn a_public_outlet_round_trips_and_negotiates_without_changing_old_clients() {
    use proa_framework_axum::PublicLayoutCache;
    use serde_json::Value;

    let routes = Router::new()
        .page("/a", Leaf("α"))
        .page("/b", Leaf("β"))
        .layout(Inner)
        .layout(Outer)
        .layer(axum::Extension(PublicLayoutCache::new("v42").unwrap()));
    let router = app(routes);
    async fn fetch(
        router: &Router,
        path: &str,
        public: bool,
        offer: Option<&str>,
    ) -> (HeaderMap, Vec<u8>) {
        let mut request = Request::get(path)
            .header(header::ACCEPT, "text/html")
            .header("x-proa-client", "layout");
        if public {
            request = request.header("x-proa-cache", "v42");
        }
        if let Some(offer) = offer {
            request = request.header("x-proa-outlet", offer);
        }
        let response = router
            .clone()
            .oneshot(request.body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(response.headers()["x-proa-navigation"], "1");
        assert_eq!(response.headers()[CDN], "private, no-store");
        assert_eq!(response.headers().contains_key("x-proa-cache"), public);
        let (parts, body) = response.into_parts();
        (
            parts.headers,
            to_bytes(body, 1_000_000).await.unwrap().to_vec(),
        )
    }
    fn frame(bytes: &[u8]) -> (Value, &str) {
        let (line, body) = std::str::from_utf8(bytes)
            .unwrap()
            .split_once('\n')
            .unwrap();
        let meta: Value = serde_json::from_str(line).unwrap();
        assert_eq!(meta["bytes"], body.len());
        (meta, body)
    }

    let (headers, seed) = fetch(&router, "/a", true, Some("v1")).await;
    assert_eq!(
        headers[header::CONTENT_TYPE],
        "application/vnd.proa.outlet.v1"
    );
    assert!(headers
        .get_all(header::VARY)
        .iter()
        .any(|h| h == "X-Proa-Outlet"));
    let (first, _) = frame(&seed);
    let key = first["key"].as_str().unwrap();
    let (_, next) = fetch(&router, "/b", true, Some(key)).await;
    let (meta, content) = frame(&next);
    assert_eq!(meta["key"], key);
    assert!(meta.get("layout").is_none());
    assert!(!content.contains("proa:outlet"));
    let restored = [
        meta["prefix"].as_str().unwrap(),
        first["layout"][0].as_str().unwrap(),
        content,
        first["layout"][1].as_str().unwrap(),
    ]
    .concat();
    for (public, version) in [(true, None), (true, Some("v0")), (false, Some(key))] {
        let (headers, json) = fetch(&router, "/b", public, version).await;
        // Older clients reject unknown Vary fields and retry with cookies.
        assert!(headers.get_all(header::VARY).iter().all(|value| {
            value.to_str().unwrap().split(',').all(|name| {
                matches!(
                    name.trim().to_ascii_lowercase().as_str(),
                    "accept"
                        | "accept-encoding"
                        | "x-proa-client"
                        | "x-proa-layout"
                        | "x-proa-static"
                        | "x-proa-cache"
                )
            })
        }));
        assert_eq!(
            headers[header::CONTENT_TYPE],
            "application/json; charset=utf-8"
        );
        let expected: Value = serde_json::from_slice(&json).unwrap();
        assert_eq!(expected["html"], restored);
        assert_eq!(expected["title"], meta["title"]);
        assert_eq!(expected["assets"], meta["assets"]);
    }
}

#[tokio::test]
async fn public_outlets_are_visible_and_replaceable_inside_route_middleware() {
    use proa_framework_axum::PublicLayoutCache;

    async fn replace(response: Response) -> Response {
        let (mut parts, body) = response.into_parts();
        assert_eq!(
            parts.headers[header::CONTENT_TYPE],
            "application/vnd.proa.outlet.v1"
        );
        let bytes = to_bytes(body, 1_000_000).await.unwrap();
        let (_, content) = std::str::from_utf8(&bytes)
            .unwrap()
            .split_once('\n')
            .unwrap();
        assert!(content.contains("data-leaf"));
        parts.status = StatusCode::SERVICE_UNAVAILABLE;
        parts.headers.remove(header::CONTENT_LENGTH);
        parts
            .headers
            .insert(header::CONTENT_TYPE, HeaderValue::from_static("text/plain"));
        Response::from_parts(parts, Body::from("unavailable"))
    }

    let routes = Router::new()
        .page_html("/", Leaf("Docs"))
        .layout(Outer)
        .layer(axum::Extension(PublicLayoutCache::new("v42").unwrap()))
        .layer(axum::middleware::map_response(replace));
    let request = Request::get("/")
        .header("x-proa-client", "layout")
        .header("x-proa-cache", "v42")
        .header("x-proa-outlet", "v1")
        .body(Body::empty())
        .unwrap();
    let response = app(routes).oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    assert!(!response.headers().contains_key("x-proa-cache"));
    assert_eq!(
        to_bytes(response.into_body(), 100).await.unwrap(),
        "unavailable"
    );
}

#[tokio::test]
async fn public_layout_respects_both_render_and_late_middleware_refusals() {
    use proa_framework_axum::PublicLayoutCache;
    use tower_http::set_header::SetResponseHeaderLayer;

    for (name, value) in [
        (header::CACHE_CONTROL, "private, no-store"),
        (header::SET_COOKIE, "session=secret"),
        (header::VARY, "Accept-Language"),
        (header::CONTENT_SECURITY_POLICY, "default-src 'self'"),
        (CDN, "no-store"),
    ] {
        for (late, route) in [
            (
                false,
                Router::new().page_html("/", Decides(200, name.clone(), value)),
            ),
            (
                true,
                Router::new().page_html("/", Leaf("Docs")).layer(
                    SetResponseHeaderLayer::appending(
                        name.clone(),
                        HeaderValue::from_static(value),
                    ),
                ),
            ),
        ] {
            let router = app(route
                .layout(Outer)
                .layer(axum::Extension(PublicLayoutCache::new("v1").unwrap())));
            for framed in [false, true] {
                let mut req = Request::get("/")
                    .header("x-proa-client", "layout")
                    .header("x-proa-cache", "v1");
                if framed {
                    req = req.header("x-proa-outlet", "v1");
                }
                let response = router
                    .clone()
                    .oneshot(req.body(Body::empty()).unwrap())
                    .await
                    .unwrap();
                assert_eq!(response.status(), StatusCode::OK);
                if name == header::SET_COOKIE {
                    // A render-time refusal prevents framing. Middleware
                    // runs later and must revoke even a completed frame.
                    assert_eq!(
                        response.headers()[header::CONTENT_TYPE]
                            == "application/vnd.proa.outlet.v1",
                        framed && late
                    );
                }
                assert_eq!(
                    response.headers()[header::CACHE_CONTROL],
                    "private, no-store",
                    "{name}"
                );
                assert!(!response.headers().contains_key("x-proa-cache"));
            }
        }
    }
}

#[tokio::test]
async fn a_different_or_disabled_layout_does_not_start_the_page() {
    let calls = Arc::new(AtomicUsize::new(0));
    let page = {
        let calls = calls.clone();
        move |_: HeaderMap| {
            calls.fetch_add(1, Ordering::Relaxed);
            Leaf("Report")
        }
    };
    let routes = Router::new()
        .page_html("/off", page.clone())
        .without_layout_navigation()
        .page_html("/other", page.clone())
        .layout(Inner)
        .page_html("/plain", page);
    let app = app(routes);
    for path in ["/off", "/other", "/plain"] {
        let request = Request::get(path)
            .header("x-proa-client", "layout")
            .header("x-proa-layout", "0.0")
            .body(Body::empty())
            .unwrap();
        let response = app.clone().oneshot(request).await.unwrap();
        assert_eq!(response.status(), StatusCode::NOT_ACCEPTABLE, "{path}");
    }
    assert_eq!(calls.load(Ordering::Relaxed), 0);
}

#[tokio::test]
async fn page_policies_require_a_document_visit_in_both_directions() {
    let app = app(Router::new()
        .page_html(
            "/checkout",
            Decides(200, header::CONTENT_SECURITY_POLICY, "default-src 'self'"),
        )
        .layout(Outer));
    for client in [false, true] {
        let mut request = Request::get("/checkout");
        if client {
            request = request.header("x-proa-client", "layout");
        }
        let response = app
            .clone()
            .oneshot(request.body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(
            response.headers()[header::CONTENT_SECURITY_POLICY],
            "default-src 'self'"
        );
        assert!(!response.headers().contains_key("x-proa-navigation"));
        assert!(!text(response).await.contains("data-proa-navigation"));
    }
}

#[tokio::test]
async fn a_route_layer_can_require_document_visits_after_rendering() {
    use tower_http::set_header::SetResponseHeaderLayer;
    let app = app(Router::new()
        .page_html("/checkout", Leaf("Checkout"))
        .layer(SetResponseHeaderLayer::overriding(
            header::CONTENT_SECURITY_POLICY,
            HeaderValue::from_static("default-src 'self'"),
        ))
        .merge(Router::new().page_html("/trial", Leaf("Trial")).layer(
            SetResponseHeaderLayer::overriding(
                header::CONTENT_SECURITY_POLICY_REPORT_ONLY,
                HeaderValue::from_static("default-src 'self'"),
            ),
        ))
        .page_html("/", Leaf("Home"))
        .layout(Outer));
    let home = send(&app, "/", "text/html").await;
    assert_eq!(home.headers()["server-timing"], "proa-layout");
    let trial = send(&app, "/trial", "text/html").await;
    assert!(trial
        .headers()
        .contains_key(header::CONTENT_SECURITY_POLICY_REPORT_ONLY));
    assert!(!trial.headers().contains_key("server-timing"));
    for client in [false, true] {
        let mut request = Request::get("/checkout");
        if client {
            request = request.header("x-proa-client", "layout");
        }
        let response = app
            .clone()
            .oneshot(request.body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response.headers()[header::CONTENT_SECURITY_POLICY],
            "default-src 'self'"
        );
        assert!(!response.headers().contains_key("x-proa-navigation"));
        assert!(!response.headers().contains_key("server-timing"));
    }
}

#[tokio::test]
async fn checking_a_link_never_dispatches_the_linked_handler() {
    let calls = Arc::new(AtomicUsize::new(0));
    let count = {
        let calls = calls.clone();
        move || async move {
            calls.fetch_add(1, Ordering::Relaxed);
            StatusCode::NO_CONTENT
        }
    };
    let routes = Router::new()
        .page_html("/", Leaf("Home"))
        .page_html("/projects/{id}", Leaf("Project"))
        .route("/projects/new", get(count.clone()))
        .page_html("/guides/{*rest}", Leaf("Guide"))
        .layout(Outer);
    let router = app(routes).route("/invite", get(count));
    for (path, eligible) in [
        ("/", true),
        ("/projects/one", true),
        ("/projects/new", false),
        ("/guides/one/two", true),
        ("/invite", false),
        ("/unknown", false),
        ("https://example.com/", false),
    ] {
        let request = Request::head("/_proa/visit")
            .header("x-proa-path", path)
            .body(Body::empty())
            .unwrap();
        let response = router.clone().oneshot(request).await.unwrap();
        assert_eq!(response.status(), StatusCode::NO_CONTENT, "{path}");
        assert_eq!(
            response.headers().contains_key("x-proa-navigation"),
            eligible,
            "{path}"
        );
        assert_eq!(
            response.headers()[header::CACHE_CONTROL],
            "private, no-store"
        );
    }
    assert_eq!(calls.load(Ordering::Relaxed), 0);
    assert_eq!(
        send(&router, "/invite?token=once", "text/html")
            .await
            .status(),
        StatusCode::NO_CONTENT
    );
    assert_eq!(calls.load(Ordering::Relaxed), 1);
}

#[tokio::test]
async fn an_opaque_service_gets_document_navigation() {
    let pages = || Router::new().page_html("/", Leaf("Home")).layout(Outer);
    for (router, path) in [
        (
            app(Router::new().nest_service("/nested", pages())),
            "/nested",
        ),
        (app(Router::new().fallback_service(pages())), "/"),
    ] {
        let response = send(&router, path, "text/html").await;
        assert_eq!(response.status(), StatusCode::OK);
        assert!(!response.headers().contains_key("server-timing"));
        assert!(!text(response).await.contains("data-proa-navigation"));
    }
}

#[tokio::test]
async fn layout_requests_follow_nested_mounts_and_catch_all_pages() {
    let area = Router::new()
        .page_html("/", Leaf("Overview"))
        .page_html("/billing", Leaf("Billing"))
        .page_html("/files/{*path}", Leaf("Files"))
        .layout(Inner);
    let app = Router::new().nest("/base", app(Router::new().nest("/w/{org}", area)));
    for path in [
        "/base/w/a%26b",
        "/base/w/acme/billing",
        "/base/w/acme/files/test/a.txt",
    ] {
        let request = Request::get(path)
            .header("x-proa-client", "layout")
            .body(Body::empty())
            .unwrap();
        let response = app.clone().oneshot(request).await.unwrap();
        assert_eq!(response.status(), StatusCode::OK, "{path}");
        assert_eq!(response.headers()["x-proa-navigation"], "1");
    }
}

#[tokio::test]
async fn a_layout_request_does_not_run_the_wrong_get_handler() {
    let calls = Arc::new(AtomicUsize::new(0));
    let handler = {
        let calls = calls.clone();
        move || async move {
            calls.fetch_add(1, Ordering::Relaxed);
            StatusCode::NO_CONTENT
        }
    };
    let routes = Router::new()
        .page_html("/{slug}", Leaf("Dynamic"))
        .route("/invite", get(handler.clone()))
        .route("/download/{id}", any(handler.clone()))
        .route("/team/{id}/{file}", get(handler.clone()))
        .route_service(
            "/files",
            tower::service_fn({
                let handler = handler.clone();
                move |_: Request<Body>| {
                    let run = handler.clone();
                    async move { Ok::<_, std::convert::Infallible>(run().await.into_response()) }
                }
            }),
        )
        .fallback(handler)
        .layout(Outer);
    let app = app(Router::new().nest("/app", routes));
    let visit = async |path: &str| {
        let request = Request::get(path)
            .header("x-proa-client", "layout")
            .body(Body::empty())
            .unwrap();
        app.clone().oneshot(request).await.unwrap()
    };
    assert_eq!(visit("/app/billing").await.status(), StatusCode::OK);
    for path in [
        "/app/invite?token=once",
        "/app/download/file",
        "/app/files",
        "/app/team/7",
    ] {
        let response = visit(path).await;
        assert_eq!(response.status(), StatusCode::NOT_ACCEPTABLE, "{path}");
        assert_eq!(
            response.headers()[header::CACHE_CONTROL],
            "private, no-store"
        );
        assert_eq!(calls.load(Ordering::Relaxed), 0, "{path}");
        assert_eq!(
            send(&app, path, "text/html").await.status(),
            StatusCode::NO_CONTENT
        );
        assert_eq!(calls.swap(0, Ordering::Relaxed), 1, "{path}");
    }
}

#[tokio::test]
async fn navigation_module_respects_mount_nonce_and_http_method() {
    let router = || {
        FrameworkBuilder::new()
            .with_strict_csp()
            .with_base_path(BasePath::new("/prefix").unwrap())
            .with_routes(Router::new().page_html("/", Leaf("Index")).layout(Inner))
            .build()
    };
    for (app, mount) in [
        (router(), ""),
        (Router::new().nest("/prefix", router()), "/prefix"),
    ] {
        let response = send(
            &app,
            if mount.is_empty() { "/" } else { mount },
            "text/html",
        )
        .await;
        let policy = response.headers()[header::CONTENT_SECURITY_POLICY]
            .to_str()
            .unwrap()
            .to_owned();
        let body = text(response).await;
        let script = body
            .split_once("<script ")
            .unwrap()
            .1
            .split_once('>')
            .unwrap()
            .0;
        let attribute = |name| {
            script
                .split_once(name)
                .unwrap()
                .1
                .split_once('"')
                .unwrap()
                .0
        };
        let src = attribute("src=\"");
        assert!(src.starts_with("/prefix/_proa/navigation."), "{src}");
        assert!(policy.contains(&format!("'nonce-{}'", attribute("nonce=\""))));
        let local = if mount.is_empty() {
            src.strip_prefix("/prefix").unwrap()
        } else {
            src
        };
        let asset = send(&app, local, "*/*").await;
        assert_eq!(asset.status(), StatusCode::OK, "{local}");
        assert_eq!(
            asset.headers()[header::CONTENT_TYPE],
            "text/javascript; charset=utf-8"
        );
        assert_eq!(
            asset.headers()[header::CACHE_CONTROL],
            "public, max-age=31536000, immutable"
        );
        let bytes = text(asset).await;
        let digest = proa_assets::sha256(bytes.as_bytes());
        assert_eq!(
            src,
            format!("/prefix/_proa/navigation.{}.js", &digest[..16])
        );
        let head = app
            .clone()
            .oneshot(Request::head(local).body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(
            head.headers()[header::CONTENT_LENGTH],
            bytes.len().to_string()
        );
        assert!(text(head).await.is_empty());
        assert_eq!(html(&app, &format!("{local}.old")).await.0, 404);
        let post = app
            .oneshot(Request::post(local).body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert!(!post.status().is_success());
    }
}

#[tokio::test]
async fn a_layout_that_refuses_a_request_refuses_every_representation() {
    #[derive(Clone, Default)]
    struct Calls(Arc<Mutex<Vec<&'static str>>>);
    fn record(parts: &Parts, name: &'static str) {
        let calls = parts.extensions.get::<Calls>().unwrap();
        calls.0.lock().unwrap().push(name);
    }
    struct Tenant;
    impl FromRequestParts<()> for Tenant {
        type Rejection = StatusCode;
        async fn from_request_parts(parts: &mut Parts, _: &()) -> Result<Self, StatusCode> {
            record(parts, "tenant");
            Ok(Self)
        }
    }
    struct Member;
    impl FromRequestParts<()> for Member {
        type Rejection = StatusCode;
        async fn from_request_parts(parts: &mut Parts, _: &()) -> Result<Self, StatusCode> {
            record(parts, "member");
            match parts.uri.query() {
                Some("member") => Ok(Self),
                _ => Err(StatusCode::FORBIDDEN),
            }
        }
    }
    struct Loaded;
    impl FromRequestParts<()> for Loaded {
        type Rejection = StatusCode;
        async fn from_request_parts(parts: &mut Parts, _: &()) -> Result<Self, StatusCode> {
            record(parts, "page");
            match parts.uri.path() {
                path if path.starts_with("/gone") => Err(StatusCode::GONE),
                _ => Ok(Self),
            }
        }
    }
    struct Secret(Loaded);
    impl WebRenderSync for Secret {
        const ROLE: ComponentRole = ComponentRole::PAGE;
        fn render(self, cx: &mut WebContext) -> Result<(), WriteError> {
            let Self(Loaded) = self;
            WebRenderSync::render(
                html_sync! {
                    <main>"Secret"</main>
                },
                cx,
            )
        }
    }
    impl MdRenderSync for Secret {
        fn render_md(self, cx: &mut WebContext) -> Result<(), WriteError> {
            MdRenderSync::render_md(md_sync! { "Secret" }, cx)
        }
    }
    let area = Router::new()
        .page("/", Secret)
        .page("/gone", Secret)
        .route("/health", get(|| async { StatusCode::NO_CONTENT }))
        .layout(|_: Member, child: Outlet| Inner(child));
    let app = app(Router::new()
        .nest("/area", area)
        .layout(|_: Tenant, child: Outlet| Outer(child)));
    let call = async |path: &str, accept: &str| {
        let calls = Calls::default();
        let request = Request::builder().uri(path).header(header::ACCEPT, accept);
        let request = request.extension(calls.clone()).body(Body::empty());
        let response = app.clone().oneshot(request.unwrap()).await.unwrap();
        let order = calls.0.lock().unwrap().clone();
        (response.status().as_u16(), order, text(response).await)
    };
    let calls = Calls::default();
    let request = Request::get("/area")
        .header("X-Proa-Client", "layout")
        .extension(calls.clone())
        .body(Body::empty())
        .unwrap();
    let denied = app.clone().oneshot(request).await.unwrap();
    assert_eq!(denied.status(), StatusCode::FORBIDDEN);
    assert!(!denied.headers().contains_key("x-proa-navigation"));
    assert_eq!(*calls.0.lock().unwrap(), ["tenant", "member"]);
    for (path, accept) in [
        ("/area", "text/html"),
        ("/area", "text/markdown"),
        ("/area/index.md", "*/*"),
    ] {
        let (status, order, body) = call(path, accept).await;
        assert_eq!(status, 403, "{path} {accept}");
        assert_eq!(order, ["tenant", "member"], "the Page must not start");
        assert!(!body.contains("Secret"));

        let (status, order, body) = call(&format!("{path}?member"), accept).await;
        assert_eq!(status, 200, "{path} {accept}");
        assert_eq!(order, ["tenant", "member", "page"]);
        assert!(body.contains("Secret"));
    }
    // A Page's own extractor decides the response for both formats too.
    for (path, accept) in [
        ("/area/gone?member", "text/html"),
        ("/area/gone?member", "text/markdown"),
        ("/area/gone.md?member", "*/*"),
    ] {
        assert_eq!(call(path, accept).await.0, 410, "{path} {accept}");
    }
    // Not a Page, so layouts do not apply. Middleware is the tool here.
    assert_eq!(call("/area/health", "*/*").await.0, 204);
}

// An application with a loader, an async Page and a slow section.
#[derive(Clone, Default)]
struct Store {
    lookups: Arc<AtomicUsize>,
    rendezvous: Option<Arc<Barrier>>,
}

impl DataLoader for Store {
    fn load(
        &self,
        request: &LoadRequest,
    ) -> impl Future<Output = Result<LoadValue, LoadError>> + Send {
        self.lookups.fetch_add(1, Ordering::SeqCst);
        let slow = request.key().to_string().contains("slow");
        async move {
            if let Some(gate) = &self.rendezvous {
                gate.wait().await;
            }
            if slow {
                tokio::time::sleep(Duration::from_millis(150)).await;
            }
            Ok(LoadValue::typed(String::from(if slow {
                "Slow"
            } else {
                "Jacket"
            })))
        }
    }
}

#[derive(Clone)]
struct AppState {
    store: Arc<Store>,
}

impl PageState for AppState {
    type Loader = DataResolver<Store>;
    fn loader(&self, _: &Parts) -> Arc<Self::Loader> {
        DataResolver::request_scope(Arc::clone(&self.store))
    }
}

#[derive(Clone)]
struct Catalog;

const PANEL_KEYS: [&str; 2] = ["first", "second"];

struct Panel(&'static str);

impl<L: DataLoader> WebRender<L> for Panel {
    fn render(
        self,
        cx: &mut WebContext<L>,
    ) -> RenderOutcome<impl Future<Output = Result<(), WriteError>>> {
        RenderOutcome::pending(async move {
            let value = cx
                .load_typed::<String>(LoadKey::named("panel", self.0))
                .await?;
            WebRenderSync::render(
                html_sync! {
                    <p data-panel={self.0}>{value.as_str()}</p>
                },
                cx,
            )
        })
    }
}

impl<L: DataLoader + 'static> WebRender<L> for Catalog {
    fn render(
        self,
        cx: &mut WebContext<L>,
    ) -> RenderOutcome<impl Future<Output = Result<(), WriteError>>> {
        html! {
            <main data-catalog>
                {for key in PANEL_KEYS {
                    html! {
                        {Suspense::new(Panel(key), html_sync! {
                            <p data-loading />
                        })}
                    }
                }}
            </main>
        }
        .render(cx)
    }
}

impl<L: DataLoader> MdRenderSync<L> for Catalog {
    fn render_md(self, cx: &mut WebContext<L>) -> Result<(), WriteError> {
        // A name-only list lets us detect HTML loads started before negotiation.
        MdRenderSync::render_md(
            md_sync! { r###"
                {for key in PANEL_KEYS { md_sync! { "- {key}\n" } }}
                "###
            },
            cx,
        )
    }
}

struct CatalogLayout<C>(C);

impl<L: DataLoader + 'static, C: WebRender<L>> WebRender<L> for CatalogLayout<C> {
    fn render(
        self,
        cx: &mut WebContext<L>,
    ) -> RenderOutcome<impl Future<Output = Result<(), WriteError>>> {
        // A layout section uses the same data as the Page's first panel.
        html! {
            {self.0}
            <footer>
                {Suspense::new(Panel("first"), html_sync! {
                    <p data-loading />
                })}
            </footer>
        }
        .render(cx)
    }
}

fn catalog_routes() -> Router<AppState> {
    Router::new()
        .page("/catalog", Catalog)
        .page_html("/html", Catalog)
        .layout(CatalogLayout)
}

fn varies_on(response: &Response, field: &str) -> bool {
    response.headers().get_all(header::VARY).iter().any(|h| {
        h.to_str()
            .unwrap()
            .split(',')
            .any(|value| value.trim().eq_ignore_ascii_case(field))
    })
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn layout_pages_stream_the_same_sections_for_browsers_and_fetchers() {
    // Both different keys must enter the loader before either may return.
    // The repeated key should join the first request even while it is pending.
    let store = Arc::new(Store {
        rendezvous: Some(Arc::new(Barrier::new(2))),
        ..Store::default()
    });
    let app = app(catalog_routes().with_state(AppState {
        store: store.clone(),
    }));
    for (path, agent, ordered) in [
        ("/catalog", "curl/8.7.1", true),
        ("/catalog", CHROME, false),
        ("/html", "GPTBot/1.4", true),
        ("/html", "unknown/1", false),
    ] {
        store.lookups.store(0, Ordering::SeqCst);
        let body = tokio::time::timeout(Duration::from_secs(5), async {
            let response = fetch(&app, path, agent, Some("*/*")).await;
            assert_eq!(response.status(), 200);
            assert!(varies_on(&response, "User-Agent"), "{agent} {path}");
            assert_eq!(varies_on(&response, "Accept"), path == "/catalog");
            text(response).await
        })
        .await
        .expect("independent sections waited for one another");
        assert_eq!(store.lookups.load(Ordering::SeqCst), 2);
        assert!(body.contains("data-proa-navigation="));
        assert_eq!(body.contains("data-loading"), !ordered, "{agent}");
        assert_eq!(body.contains(proa_stream::inline_runtime_tag()), !ordered);
        assert_eq!(body.contains("proa-tpl-"), !ordered);
        if ordered {
            let panels = body
                .split("data-panel=\"")
                .skip(1)
                .map(|tail| tail.split('"').next().unwrap())
                .collect::<Vec<_>>();
            assert_eq!(panels, ["first", "second", "first"]);
        }
    }
}

#[tokio::test]
async fn layout_pages_choose_markdown_before_html_delivery_and_keep_client_visits() {
    let store = Arc::new(Store::default());
    let app = app(catalog_routes().with_state(AppState {
        store: store.clone(),
    }));
    for (path, agent, accept, markdown) in [
        ("/catalog", "curl/8.7.1", "text/markdown", true),
        ("/catalog", "GPTBot/1.4", "text/markdown, text/html", true),
        ("/catalog", CHATGPT, "*/*", true),
        ("/catalog.md", "curl/8.7.1", "text/html", true),
        ("/catalog", CHATGPT, "text/markdown;q=0, */*", false),
        ("/catalog", "Claude-User", "text/html", false),
        (
            "/catalog",
            "GPTBot/1.4",
            "text/html, text/markdown;q=0.3",
            false,
        ),
        ("/html", CHATGPT, "text/markdown", false),
    ] {
        store.lookups.store(0, Ordering::SeqCst);
        let response = fetch(&app, path, agent, Some(accept)).await;
        assert_eq!(is_markdown(&response), markdown, "{agent} {path} {accept}");
        let body = text(response).await;
        assert!(!body.contains("data-loading"));
        assert_eq!(body.contains("data-panel="), !markdown);
        if markdown {
            assert_eq!(body.trim(), "- first\n- second");
        }
        assert_eq!(
            store.lookups.load(Ordering::SeqCst),
            if markdown { 0 } else { 2 }
        );
    }
    for (kind, accept) in [("layout", "*/*"), ("1", "text/markdown")] {
        let request = Request::get("/catalog")
            .header("x-proa-client", kind)
            .header(header::USER_AGENT, CHATGPT)
            .header(header::ACCEPT, accept)
            .body(Body::empty())
            .unwrap();
        let response = app.clone().oneshot(request).await.unwrap();
        assert!(!varies_on(&response, "User-Agent"));
        let payload: serde_json::Value = serde_json::from_str(&text(response).await).unwrap();
        assert!(payload["html"].as_str().unwrap().contains("data-panel="));
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn layout_visits_run_siblings_together_and_return_one_ordered_payload() {
    #[derive(Clone)]
    struct Nested;
    impl<L: DataLoader + 'static> WebRender<L> for Nested {
        fn render(
            self,
            cx: &mut WebContext<L>,
        ) -> RenderOutcome<impl Future<Output = Result<(), WriteError>>> {
            html! { {Suspense::new(Catalog, "loading")} }.render(cx)
        }
    }
    let store = Arc::new(Store {
        rendezvous: Some(Arc::new(Barrier::new(2))),
        ..Store::default()
    });
    let app = app(Router::new()
        .page("/catalog", Catalog)
        .page_html("/html", Nested)
        .layout(CatalogLayout)
        .with_state(AppState {
            store: store.clone(),
        }));
    for path in ["/catalog", "/html"] {
        store.lookups.store(0, Ordering::SeqCst);
        let request = Request::get(path)
            .header("x-proa-client", "layout")
            .header(header::ACCEPT, "text/html")
            .body(Body::empty())
            .unwrap();
        let response = tokio::time::timeout(Duration::from_secs(5), app.clone().oneshot(request))
            .await
            .expect("both panels must enter the loader before either can finish")
            .unwrap();
        assert_eq!(response.status(), 200);
        assert_eq!(
            response.headers()[header::CACHE_CONTROL],
            "private, no-store"
        );
        assert_eq!(response.headers()["x-proa-navigation"], "1");
        let payload: serde_json::Value = serde_json::from_str(&text(response).await).unwrap();
        let html = payload["html"].as_str().unwrap();
        let panels = html
            .split("data-panel=\"")
            .skip(1)
            .map(|tail| tail.split('"').next().unwrap())
            .collect::<Vec<_>>();
        assert_eq!(panels, ["first", "second", "first"]);
        assert_eq!(store.lookups.load(Ordering::SeqCst), 2);
        assert_eq!(payload["assets"], "");
        assert!(!html.contains("data-loading"));
        assert!(!html.contains("proa-tpl-"));
        assert!(!html.contains(proa_stream::inline_runtime_tag()));
    }
}

#[tokio::test]
async fn layout_pages_respect_accept_across_field_lines() {
    let app = app(catalog_routes().with_state(AppState {
        store: Arc::new(Store::default()),
    }));
    for (value, markdown) in [("text/markdown;q=0", false), ("text/markdown", true)] {
        let request = Request::get("/catalog")
            .header(header::USER_AGENT, CHATGPT)
            .header(header::ACCEPT, "*/*")
            .header(header::ACCEPT, value)
            .body(Body::empty())
            .unwrap();
        let response = app.clone().oneshot(request).await.unwrap();
        assert_eq!(is_markdown(&response), markdown);
        assert_eq!(text(response).await.contains("data-panel="), !markdown);
    }
}

// A route inventory implements the original PageRoutes API without owning an
// Axum router. Adding a streaming option must not make that implementation fail.
#[tokio::test]
async fn page_registration_works_with_and_without_an_http_transport() {
    #[derive(Default)]
    struct Inventory(Vec<String>);

    impl<S: PageState> PageRoutes<S> for Inventory {
        fn page<F, Args, Kind, Md: 'static>(mut self, path: &str, _: F) -> Self
        where
            F: proa_framework_axum::PageSource<S::Loader, Args, Kind>,
            F::Page: proa_framework_axum::MarkdownPage<S::Loader, Md>,
            Args: FromRequestParts<S> + Send + 'static,
        {
            self.0.push(path.into());
            self
        }

        fn page_html<F, Args, Kind>(mut self, path: &str, _: F) -> Self {
            self.0.push(path.into());
            self
        }

        fn layout<F, Args>(self, _: F) -> Self {
            self
        }

        fn without_layout_navigation(self) -> Self {
            self
        }

        fn document<F, Args>(self, _: F) -> Self {
            self
        }
    }

    fn register<R: PageRoutes<()>>(routes: R) -> R {
        routes
            .page("/", Leaf("Home"))
            .page_html("/settings", Leaf("Settings"))
            .layout(Inner)
    }

    let Inventory(paths) = register(Inventory::default());
    assert_eq!(paths, ["/", "/settings"]);
    let server = app(register(Router::new()).stream_in_order());
    for path in paths {
        assert_eq!(html(&server, &path).await.0, 200);
    }
}

#[tokio::test]
async fn layout_pages_can_require_ordered_html_for_one_section() {
    let routes = Router::new()
        .nest("/manual", catalog_routes())
        .stream_in_order()
        .page_html("/automatic", Catalog)
        .layout(Inner)
        .with_state(AppState {
            store: Arc::new(Store::default()),
        });
    let app = app(routes);
    for (path, ordered) in [
        ("/manual/catalog", true),
        ("/manual/html", true),
        ("/automatic", false),
    ] {
        let response = fetch(&app, path, CHROME, Some(BROWSER_ACCEPT)).await;
        assert_eq!(varies_on(&response, "User-Agent"), !ordered);
        let body = text(response).await;
        assert!(body.contains("data-proa-navigation="));
        assert_eq!(body.contains("data-panel="), ordered);
        assert_eq!(body.contains("data-loading"), !ordered);
    }
    for (agent, accept) in [(CHROME, "text/markdown"), (CHATGPT, "*/*")] {
        assert!(is_markdown(
            &fetch(&app, "/manual/catalog", agent, Some(accept)).await
        ));
    }
}

#[tokio::test]
async fn layout_pages_keep_negotiation_fields_after_middleware_replaces_vary() {
    let routes = catalog_routes()
        .with_state(AppState {
            store: Arc::new(Store::default()),
        })
        .layer(axum::middleware::map_response(
            |mut response: Response| async move {
                response
                    .headers_mut()
                    .insert(header::VARY, HeaderValue::from_static("Origin"));
                response
            },
        ));
    let app = app(routes);
    for (path, accept, varies_by_agent) in [
        ("/catalog", "text/html", true),
        ("/catalog", "text/markdown", false),
        ("/html", "text/html", true),
        ("/catalog.md", "text/html", false),
    ] {
        let response = fetch(&app, path, "curl/8", Some(accept)).await;
        assert!(varies_on(&response, "Origin"));
        assert_eq!(varies_on(&response, "User-Agent"), varies_by_agent);
        assert_eq!(
            varies_on(&response, "X-Proa-Client"),
            path != "/catalog.md",
            "{path} {accept}"
        );
        assert_eq!(
            varies_on(&response, "Accept"),
            path == "/catalog",
            "{path} {accept}"
        );
    }
}

#[tokio::test]
async fn layout_pages_share_the_same_ordered_html_in_the_page_cache() {
    let routes = catalog_routes().with_state(AppState {
        store: Arc::new(Store::default()),
    });
    let cache = || PageCacheLayer::new("test");
    for app in [
        app(routes.clone().layer(cache())),
        app(routes).layer(cache()),
    ] {
        for (agent, expect) in [(CHROME, "MISS"), ("curl/8.7.1", "HIT")] {
            let response = fetch(&app, "/catalog", agent, Some("*/*")).await;
            assert_eq!(response.headers()["x-proa-page-cache"], expect);
            assert!(!varies_on(&response, "User-Agent"));
            let body = text(response).await;
            assert!(body.contains("data-panel="));
            assert!(!body.contains("data-loading"));
        }
    }
}

#[derive(Clone)]
struct Slow;
impl<L: DataLoader + 'static> WebRender<L> for Slow {
    fn render(
        self,
        cx: &mut WebContext<L>,
    ) -> RenderOutcome<impl Future<Output = Result<(), WriteError>>> {
        RenderOutcome::pending(async move {
            let value = cx
                .load_typed::<String>(LoadKey::named("section", "slow"))
                .await?;
            WebRenderSync::render(
                html_sync! {
                    <p data-slow>{value.as_str()}</p>
                },
                cx,
            )
        })
    }
}

struct Product(Path<u32>);
impl<L: DataLoader + 'static> WebRender<L> for Product {
    async fn render_head(&self, cx: &mut WebContext<L>) -> Result<(), WriteError> {
        let Self(Path(id)) = self;
        if *id != 42 {
            cx.response_mut().set_status(StatusCode::NOT_FOUND);
            return cx.head_mut().title("No such product");
        }
        let name = cx
            .load_typed::<String>(LoadKey::named("product", "42"))
            .await?;
        cx.head_mut().title(name.as_str().to_owned())
    }
    fn render(
        self,
        cx: &mut WebContext<L>,
    ) -> RenderOutcome<impl Future<Output = Result<(), WriteError>>> {
        html! {
            <main data-product>
                {Suspense::new(Slow, html_sync! {
                    <p data-loading>"Loading"</p>
                })}
            </main>
        }
        .render(cx)
    }
}
impl<L: DataLoader> MdRender<L> for Product {
    fn render_md(
        self,
        cx: &mut WebContext<L>,
    ) -> RenderOutcome<impl Future<Output = Result<(), WriteError>>> {
        RenderOutcome::pending(async move {
            let name = cx
                .load_typed::<String>(LoadKey::named("product", "42"))
                .await?;
            proa_macros::omit!(crate::Slow);
            MdRenderSync::render_md(md_sync! { "# {name.as_str()}" }, cx)
        })
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_async_page_loads_data_and_streams_its_slow_section() {
    let store = Arc::new(Store::default());
    let routes = Router::new()
        .page("/products/{id}", Product)
        .page_html("/sync", Leaf("Sync"))
        .layout(Outer)
        .with_state(AppState {
            store: Arc::clone(&store),
        });
    let app = app(routes);
    let path = "/products/42";
    store.lookups.store(0, Ordering::SeqCst);
    let response = send(&app, path, "text/html").await;
    assert_eq!(response.status(), 200, "{path}");
    let mut body = response.into_body().into_data_stream();
    let mut sent = String::new();
    while !sent.contains("data-loading") {
        sent.push_str(std::str::from_utf8(&body.next().await.unwrap().unwrap()).unwrap());
    }
    assert!(sent.contains("<title>Jacket | Outer</title>"), "{sent}");
    assert!(
        !sent.contains("<template id=\"proa-tpl-1\""),
        "the shell must not wait: {sent}"
    );
    while let Some(chunk) = body.next().await {
        sent.push_str(std::str::from_utf8(&chunk.unwrap()).unwrap());
    }
    // Only streaming scripts following the navigation bootstrap are safe
    // to ignore when comparing a full response to a layout visit.
    let boot = sent.find("data-proa-navigation=").unwrap();
    let runtime = sent.find(proa_stream::inline_runtime_tag()).unwrap();
    assert!(boot < runtime, "{sent}");
    // The slow section follows in a base64 template: `<p data-slow>Slow</p>`.
    assert!(sent.contains("PHAgZGF0YS1zbG93PlNsb3c8L3A+"), "{sent}");
    assert_eq!(store.lookups.load(Ordering::SeqCst), 2);

    store.lookups.store(0, Ordering::SeqCst);
    let response = send(&app, path, "text/markdown").await;
    assert!(is_markdown(&response));
    assert_eq!(text(response).await.trim(), "# Jacket");
    assert_eq!(store.lookups.load(Ordering::SeqCst), 1);
    // The head runs before anything is sent, so a Page can still set its status.
    let (status, body) = html(&app, "/products/7").await;
    assert!(status == 404 && body.contains("No such product"), "{body}");
    for (path, accept) in [
        ("/products/7", "text/markdown"),
        ("/products/7/index.md", "*/*"),
    ] {
        let response = send(&app, path, accept).await;
        assert!(response.status() == 404 && is_markdown(&response), "{path}");
    }
    let (status, body) = html(&app, "/sync").await;
    assert!(status == 200 && body.contains("<title>Sync | Outer</title>"));
}

#[tokio::test]
async fn a_layout_with_another_loader_fails_instead_of_disappearing() {
    let inner: Router = Router::new()
        .page_html("/", Leaf("In"))
        .with_state(AppState {
            store: Arc::default(),
        });
    let app = app(Router::new().nest("/in", inner).layout(Outer));
    let (status, body) = html(&app, "/in").await;
    assert_eq!(status, 500);
    assert!(!body.contains("data-leaf"), "{body}");
}

#[tokio::test]
async fn the_document_has_a_default_and_can_be_replaced() {
    struct Theme(String);
    impl<S: Sync> FromRequestParts<S> for Theme {
        type Rejection = StatusCode;
        async fn from_request_parts(parts: &mut Parts, _: &S) -> Result<Self, StatusCode> {
            Ok(Self(parts.uri.query().unwrap_or("light").to_owned()))
        }
    }
    struct Root<C>(Theme, C);
    impl<C: WebRender> WebRender for Root<C> {
        async fn render_head(&self, cx: &mut WebContext) -> Result<(), WriteError> {
            cx.head_mut().description(self.0 .0.clone())
        }
        fn render(
            self,
            cx: &mut WebContext,
        ) -> RenderOutcome<impl Future<Output = Result<(), WriteError>>> {
            html! {
                <!DOCTYPE html>
                <html lang="fr" class={self.0.0}>
                    <head>
                        <meta charset="utf-8" />
                        {cx.head()}
                    </head>
                    <body>{self.1}</body>
                </html>
            }
            .render(cx)
        }
    }
    let pages = || Router::new().page_html("/", Leaf("Home")).layout(Inner);
    // No `with_head`: a Page brings the managed head with it.
    let (status, body) = html(&app(pages()), "/").await;
    assert_eq!(status, 200);
    for part in [
        r#"<html lang="en">"#,
        r#"<meta charset="utf-8""#,
        r#"name="viewport""#,
        "<title>Home | Inner</title>",
    ] {
        assert_eq!(body.matches(part).count(), 1, "{part}: {body}");
    }
    let routes = Router::new()
        .nest("/fr", pages().document(Root))
        .document(|_: Theme, child: Outlet| Root(Theme("outer".into()), child));
    let (_, body) = html(&app(routes), "/fr?dark").await;
    assert!(body.contains(r#"<html lang="fr" class="dark">"#), "{body}");
    assert_eq!(
        body.matches(r#"name="description" content="dark""#).count(),
        1,
        "{body}"
    );
    assert_eq!(body.matches("<html").count(), 1);
    assert!(body.contains("<title>Home | Inner</title>"));

    // A replaced document does not run, so it cannot refuse the request.
    let refusing = |_: Refused, child: Outlet| Root(Theme("outer".into()), child);
    let public = pages().document(Root).document(refusing);
    assert_eq!(html(&self::app(public), "/").await.0, 200);
    assert_eq!(
        html(&self::app(pages().document(refusing)), "/").await.0,
        401
    );

    // The application's own configuration still wins.
    let head = HeadConfig::default()
        .with_defaults(|head| head.description("From the app"))
        .unwrap();
    let app = FrameworkBuilder::new()
        .with_head(head)
        .with_strict_csp()
        .with_routes(pages())
        .build();
    let response = send(&app, "/", "text/html").await;
    assert!(response.headers()[header::CONTENT_SECURITY_POLICY]
        .to_str()
        .unwrap()
        .contains("'strict-dynamic'"));
    assert!(text(response).await.contains("From the app"));
}

#[tokio::test]
async fn a_fallback_renders_a_page_with_its_own_status() {
    async fn missing(shell: Shell) -> impl IntoResponse {
        (StatusCode::NOT_FOUND, shell.render(Leaf("Missing")))
    }
    let area = Router::new()
        .page_html("/", Leaf("In"))
        .fallback(missing)
        .layout(Inner);
    let app = app(Router::new().nest("/a", area));
    let (status, body) = html(&app, "/a/unknown").await;
    assert_eq!(status, 404);
    assert!(body.contains("\"inner\"") && body.contains("Missing"));
    assert_eq!(html(&app, "/unknown").await, (404, String::new()));

    // The layout links with the captures of the router it is nested in.
    struct Nav<C>(C);
    impl<C: WebRender> WebRender for Nav<C> {
        const ROLE: ComponentRole = ComponentRole::LAYOUT;
        fn render(
            self,
            cx: &mut WebContext,
        ) -> RenderOutcome<impl Future<Output = Result<(), WriteError>>> {
            RenderOutcome::pending(async move {
                let billing = route_url(cx, "/w/{org}/billing")?;
                html! {
                    <a href={billing}>"Billing"</a>
                    {self.0}
                }
                .render(cx)
                .resolve()
                .await
            })
        }
    }
    let org = || -> Router {
        Router::new()
            .page("/about", Leaf("About"))
            .fallback(missing)
            .layout(Nav)
    };
    let nested = move || self::app(Router::new().nest("/w/{org}", org()));
    // Another application forwards to this one, with captures of its own.
    let forward = move |request: axum::extract::Request| nested().oneshot(request);
    for app in [
        nested(),
        self::app(Router::new().nest_service("/w/{org}", org())),
        Router::new().route("/{a}/{b}/{c}", any(forward)),
    ] {
        for org in ["acme", "a%26b"] {
            for (page, expected) in [("about", 200), ("unknown", 404)] {
                let path = format!("/w/{org}/{page}");
                let (status, body) = html(&app, &path).await;
                assert_eq!(status, expected, "{path}: {body}");
                let link = format!("href=\"/w/{org}/billing\"");
                assert!(body.contains(&link), "{path}: {body}");
            }
        }
    }
}

#[tokio::test]
async fn route_url_fills_captures_from_the_request() {
    #[derive(Clone)]
    struct Links(&'static str);
    impl WebRenderSync for Links {
        const ROLE: ComponentRole = ComponentRole::PAGE;
        fn render(self, cx: &mut WebContext) -> Result<(), WriteError> {
            let url = route_url(cx, self.0)?;
            WebRenderSync::render(
                html_sync! {
                    <a href={url}>"Go"</a>
                },
                cx,
            )
        }
    }
    let routes = Router::new()
        .page_html("/w/{org}", Links("/w/{org}/billing"))
        .page_html("/w/{org}/billing", Links("/w/{org}/billing"))
        .page_html("/files/{*path}", Links("/raw/{*path}"))
        .page_html("/{*path}", Links("/{*path}"))
        .page_html("/bad/{org}", Links("/w/{team}"))
        .nest_service(
            "/t/{org}",
            Router::<()>::new().page_html("/items/{id}", Links("/t/{org}/items/{id}")),
        )
        .nest(
            "/orgs/{id}",
            Router::new().page_html("/items/{id}", Links("/items/{id}")),
        );
    let app = FrameworkBuilder::new()
        .with_base_path(BasePath::new("/tenant").unwrap())
        .with_routes(routes)
        .build();
    for (path, href) in [
        ("/w/a%26b", "/tenant/w/a%26b/billing"),
        ("/w/a%2Fb/billing", "/tenant/w/a%2Fb/billing"),
        ("/files/x/y%20z", "/tenant/raw/x/y%20z"),
        ("/t/acme/items/7", "/tenant/t/acme/items/7"),
        // Never `//evil.example`, which is another site.
        ("//evil.example/login", "/tenant/evil.example/login"),
        ("///evil.example", "/tenant/evil.example"),
        ("/files/a..b/.c", "/tenant/raw/a..b/.c"),
        // Never `../`, which a browser resolves to another route.
        ("/files/..%2F..%2Flogout", "/tenant/raw/..%2F..%2Flogout"),
        ("/.%2F%2Fevil.example", "/tenant/.%2F%2Fevil.example"),
    ] {
        let (status, body) = html(&app, path).await;
        assert_eq!(status, 200, "{path}");
        assert!(body.contains(&format!("href=\"{href}\"")), "{path}: {body}");
    }
    // A Page that does not stream fails before anything is sent.
    // In `<head>`, the URL policy adds the mount, so it must not be there yet.
    #[derive(Clone)]
    struct Canonical;
    impl WebRenderSync for Canonical {
        const ROLE: ComponentRole = ComponentRole::PAGE;
        fn render_head(&self, cx: &mut WebContext) -> impl SyncHeadOperation {
            let url = route_url(cx, "/w/{org}/billing")?;
            cx.head_mut().canonical(url)
        }
        fn render(self, _: &mut WebContext) -> Result<(), WriteError> {
            Ok(())
        }
    }
    let urls = HeadUrlPolicy::new("https://shop.example", "/tenant").unwrap();
    let mounted = FrameworkBuilder::new()
        .with_base_path(BasePath::new("/tenant").unwrap())
        .with_head(HeadConfig::default().with_urls(urls))
        .with_routes(Router::new().page_html("/w/{org}", Canonical))
        .build();
    let (_, body) = html(&mounted, "/w/a%26b").await;
    assert!(
        body.contains("href=\"https://shop.example/tenant/w/a%26b/billing\""),
        "{body}"
    );

    // `/orgs/1/items/2` has two values for `{id}`.
    for path in [
        "/bad/acme",
        "/files/..",
        "/w/%2E%2E/billing",
        "/orgs/1/items/2",
    ] {
        assert_eq!(html(&app, path).await.0, 500, "{path}");
    }
}

#[tokio::test]
async fn axum_decides_precedence_duplicates_and_trailing_slashes() {
    let routes = Router::new()
        .page_html("/items/{id}", Leaf("Dynamic"))
        .page_html("/items/new", Leaf("Static"))
        .page_html("/items/{id}/{*rest}", Leaf("Rest"));
    let app = app(routes);
    for (path, status, title) in [
        ("/items/new", 200, "Static"),
        ("/items/7", 200, "Dynamic"),
        ("/items/7/a/b", 200, "Rest"),
        ("/items", 404, ""),
        ("/items/new/", 404, ""),
    ] {
        let (code, body) = html(&app, path).await;
        assert_eq!(code, status, "{path}: {body}");
        assert!(body.contains(title), "{path}: {body}");
    }
    let duplicate = std::panic::catch_unwind(|| -> Router {
        Router::new()
            .page("/about", Leaf("One"))
            .page_html("/about.md", Leaf("Two"))
    });
    assert!(duplicate.is_err(), "a duplicate route must fail at startup");
    let wildcard = std::panic::catch_unwind(|| -> Router {
        Router::new().page("/files/{*path}", Leaf("File"))
    });
    assert!(wildcard.is_err(), "no Markdown URL can follow a wildcard");
}
