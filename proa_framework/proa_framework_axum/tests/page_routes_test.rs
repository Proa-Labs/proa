// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

//! `PageRoutes` through the real Axum router.

use axum::{
    body::{to_bytes, Body},
    extract::{FromRequestParts, Path},
    http::{header, request::Parts, Request, StatusCode},
    response::{IntoResponse, Response},
    routing::get,
    Router,
};
use futures::StreamExt as _;
use proa_core::{
    BasePath, ComponentRole, DataLoader, HeadConfig, LoadError, LoadKey, LoadRequest, LoadValue,
    MdRender, MdRenderSync, RenderOutcome, SyncHeadOperation, WebContext, WebRender, WebRenderSync,
    WriteError,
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
use tower::ServiceExt as _;

#[derive(Clone)]
struct Leaf(&'static str);

impl<L: DataLoader> WebRenderSync<L> for Leaf {
    const ROLE: ComponentRole = ComponentRole::PAGE;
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
            const ROLE: ComponentRole = ComponentRole::LAYOUT;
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
    FrameworkBuilder::new().with_dynamic_routes(routes).build()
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
}

impl DataLoader for Store {
    fn load(
        &self,
        request: &LoadRequest,
    ) -> impl Future<Output = Result<LoadValue, LoadError>> + Send {
        self.lookups.fetch_add(1, Ordering::SeqCst);
        let slow = request.key().to_string().contains("slow");
        async move {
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
    const ROLE: ComponentRole = ComponentRole::PAGE;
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
        const ROLE: ComponentRole = ComponentRole::LAYOUT;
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
    assert_eq!(body.matches("<html").count(), 1);
    assert!(body.contains("<title>Home | Inner</title>"));

    // The application's own configuration still wins.
    let head = HeadConfig::default()
        .with_defaults(|head| head.description("From the app"))
        .unwrap();
    let app = FrameworkBuilder::new()
        .with_head(head)
        .with_strict_csp()
        .with_dynamic_routes(pages())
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
        .page_html("/bad/{org}", Links("/w/{team}"));
    let app = FrameworkBuilder::new()
        .with_base_path(BasePath::new("/tenant").unwrap())
        .with_dynamic_routes(routes)
        .build();
    for (path, href) in [
        ("/w/a%26b", "/tenant/w/a%26b/billing"),
        ("/w/a%2Fb/billing", "/tenant/w/a%2Fb/billing"),
        ("/files/x/y%20z", "/tenant/raw/x/y%20z"),
    ] {
        let (status, body) = html(&app, path).await;
        assert_eq!(status, 200, "{path}");
        assert!(body.contains(&format!("href=\"{href}\"")), "{path}: {body}");
    }
    let response = send(&app, "/bad/acme", "text/html").await;
    let failed = response.status() == 500;
    assert!(failed || to_bytes(response.into_body(), usize::MAX).await.is_err());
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
