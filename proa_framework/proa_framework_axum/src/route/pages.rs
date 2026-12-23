// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

//! Page and layout registration on an ordinary Axum `Router`.

use std::any::{type_name, Any};
use std::convert::Infallible;
use std::future::{ready, Future};
use std::pin::Pin;
use std::sync::Arc;

use axum::extract::{FromRequestParts, MatchedPath, Request};
use axum::http::{header::CACHE_CONTROL, request::Parts, HeaderMap, HeaderValue, StatusCode};
use axum::middleware::map_request;
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::Router;
use proa_core::{
    to_async, to_md_async, BoxedWebRender, ComponentRole, DataLoader, HeadConfig, MdRender,
    MdRenderSync, NoLoader, RenderOutcome, WebContext, WebRender, WebRenderSync, WriteBuf,
    WriteError,
};
use proa_macros::html;

use super::context::ROUTE_CONTEXT;
use super::representation::{
    advertise_markdown, asks_for_markdown, encode_segment, markdown_page,
    reading_agent_accepts_markdown,
};
use super::RouteResponse;

/// The child a layout receives.
pub type Outlet<L = NoLoader> = BoxedWebRender<L>;

/// Names the data loader the Pages of a router use.
///
/// A plain `Router` needs nothing: `()` loads no data. An application with its
/// own state implements this once, next to that state.
///
/// ```
/// use axum::http::request::Parts;
/// use proa_core::NoLoader;
/// use proa_framework_axum::PageState;
/// use std::sync::Arc;
///
/// #[derive(Clone)]
/// struct AppState { /* pool, config */ }
///
/// impl PageState for AppState {
///     type Loader = NoLoader; // or DataResolver<AppLoader>
///     fn loader(&self, _: &Parts) -> Arc<NoLoader> { Arc::default() }
/// }
/// ```
#[diagnostic::on_unimplemented(
    message = "`{Self}` does not name the data loader its Pages use",
    note = "implement `PageState` for `{Self}`; use `type Loader = NoLoader` if its Pages load nothing"
)]
pub trait PageState: Clone + Send + Sync + 'static {
    type Loader: DataLoader + 'static;

    /// Called once per request, after the layouts' extractors. Return a fresh
    /// `DataResolver::request_scope(...)` here to share repeated reads. `parts`
    /// carries what middleware attached, such as the signed-in user.
    fn loader(&self, parts: &Parts) -> Arc<Self::Loader>;
}

impl PageState for () {
    type Loader = NoLoader;
    fn loader(&self, _: &Parts) -> Arc<NoLoader> {
        Arc::new(NoLoader)
    }
}

/// Page, layout and document registration for Axum's [`Router`].
///
/// ```
/// use axum::Router;
/// use proa_core::{MdRenderSync, WebContext, WebRender, WebRenderSync, WriteError};
/// use proa_framework_axum::{ComponentRole, PageRoutes, SyncHeadOperation};
/// # use proa_core::RenderOutcome;
/// # use std::future::Future;
///
/// #[derive(Clone)]
/// struct Overview;
///
/// impl WebRenderSync for Overview {
///     const ROLE: ComponentRole = ComponentRole::PAGE;
///     fn render_head(&self, cx: &mut WebContext) -> impl SyncHeadOperation {
///         cx.head_mut().title("Overview")
///     }
///     fn render(self, _: &mut WebContext) -> Result<(), WriteError> { Ok(()) }
/// }
/// # #[derive(Clone)]
/// # struct Billing;
/// # impl WebRenderSync for Billing {
/// #     const ROLE: ComponentRole = ComponentRole::PAGE;
/// #     fn render(self, _: &mut WebContext) -> Result<(), WriteError> { Ok(()) }
/// # }
/// # impl MdRenderSync for Billing {
/// #     fn render_md(self, _: &mut WebContext) -> Result<(), WriteError> { Ok(()) }
/// # }
/// # struct Workspace<C>(C);
/// # impl<C: WebRender> WebRender for Workspace<C> {
/// #     const ROLE: ComponentRole = ComponentRole::LAYOUT;
/// #     fn render(self, cx: &mut WebContext) -> RenderOutcome<impl Future<Output = Result<(), WriteError>>> {
/// #         self.0.render(cx)
/// #     }
/// # }
///
/// let routes: Router = Router::new()
///     .page_html("/", Overview)  // HTML
///     .page("/billing", Billing) // HTML, and Markdown at /billing.md
///     .layout(Workspace);        // around every Page above
/// ```
pub trait PageRoutes<S: PageState>: Sized {
    /// Serve a Page as HTML and Markdown.
    ///
    /// `page` is a component. If it needs something from the request, make it a
    /// tuple struct whose fields are up to four extractors, such as
    /// `struct Billing(Account)`. An extractor that rejects the request decides
    /// the response for HTML and Markdown alike.
    ///
    /// `/about` also serves `/about.md`. An index, or a path that ends in a
    /// capture, serves `index.md` below it. The canonical URL links to it, and
    /// also answers with Markdown when `Accept` names `text/markdown` and does not
    /// rank HTML higher, or when an AI product is fetching the page for a person
    /// (`Claude-User`, `ChatGPT-User`) and `Accept` allows it. Search and training
    /// crawlers get HTML.
    ///
    /// Panics at startup if the path ends in a wildcard such as `{*path}`, since
    /// no Markdown URL can follow it. Use [`page_html`](Self::page_html) there.
    fn page<F, Args, Kind, Md>(self, path: &str, page: F) -> Self
    where
        F: PageSource<S::Loader, Args, Kind>,
        F::Page: MarkdownPage<S::Loader, Md>,
        Args: FromRequestParts<S> + Send + 'static;

    /// Serve a Page as HTML only.
    fn page_html<F, Args, Kind>(self, path: &str, page: F) -> Self
    where
        F: PageSource<S::Loader, Args, Kind>,
        Args: FromRequestParts<S> + Send + 'static;

    /// Put a layout around every Page above this call, nested routers included.
    ///
    /// `layout` takes the child, or one extractor and the child. Use a tuple for
    /// several extractors. They run for the Markdown representation too, so a
    /// layout that refuses a request refuses it in every format. Handlers that
    /// are not Pages are not covered: guard those with Axum middleware.
    fn layout<F, Args>(self, layout: F) -> Self
    where
        F: PageLayout<S::Loader, Args>,
        Args: FromRequestParts<()> + Send + 'static;

    /// Replace the default HTML document for every Page above this call.
    ///
    /// `document` is a layout that writes `<html>`, `<head>` with `{cx.head()}`,
    /// and `<body>`. The one registered closest to the Page wins.
    fn document<F, Args>(self, document: F) -> Self
    where
        F: PageLayout<S::Loader, Args>,
        Args: FromRequestParts<()> + Send + 'static;
}

impl<S: PageState> PageRoutes<S> for Router<S> {
    fn page<F, Args, Kind, Md>(self, path: &str, page: F) -> Self
    where
        F: PageSource<S::Loader, Args, Kind>,
        F::Page: MarkdownPage<S::Loader, Md>,
        Args: FromRequestParts<S> + Send + 'static,
    {
        let suffix = markdown_suffix(path);
        let markdown_path = format!("{}{suffix}", path.trim_end_matches('/'));
        let alias = page.clone();
        // Both handlers extract `Shell`: Markdown discards the HTML it would
        // build, but not a layout's refusal.
        let canonical = get(
            move |shell: Shell<S::Loader>, matched: MatchedPath, headers: HeaderMap, args: Args| async move {
                let page = page.build(args);
                let requested = asks_for_markdown(&headers);
                if requested || reading_agent_accepts_markdown(&headers) {
                    let markdown = page.into_markdown();
                    let mut response = markdown_page(markdown, shell.loader, true).await;
                    if !requested {
                        // Shared caches do not key on `User-Agent`. Keep an
                        // agent's Markdown from reaching a browser.
                        let private = HeaderValue::from_static("private, no-store");
                        response.headers_mut().insert(CACHE_CONTROL, private);
                    }
                    return response;
                }
                let pattern = format!("{}{suffix}", matched.as_str().trim_end_matches('/'));
                let mut response = shell.render(page).await;
                advertise_markdown(response.headers_mut(), &pattern);
                response
            },
        );
        let markdown = get(move |shell: Shell<S::Loader>, args: Args| async move {
            markdown_page(alias.build(args).into_markdown(), shell.loader, false).await
        });
        self.route(path, canonical).route(&markdown_path, markdown)
    }

    fn page_html<F, Args, Kind>(self, path: &str, page: F) -> Self
    where
        F: PageSource<S::Loader, Args, Kind>,
        Args: FromRequestParts<S> + Send + 'static,
    {
        self.route(
            path,
            get(move |shell: Shell<S::Loader>, args: Args| async move {
                shell.render(page.build(args)).await
            }),
        )
    }

    fn layout<F, Args>(self, layout: F) -> Self
    where
        F: PageLayout<S::Loader, Args>,
        Args: FromRequestParts<()> + Send + 'static,
    {
        with_frame(self, Slot::Layout, layout)
    }

    fn document<F, Args>(self, document: F) -> Self
    where
        F: PageLayout<S::Loader, Args>,
        Args: FromRequestParts<()> + Send + 'static,
    {
        with_frame(self, Slot::Document, document)
    }
}

fn markdown_suffix(path: &str) -> &'static str {
    if path.ends_with(['/', '}']) {
        "/index.md"
    } else {
        ".md"
    }
}

// A request collects one frame per enclosing `.layout` or `.document`, outermost
// first, and only a Page resolves them. The loader type is erased because a
// nested router may have its own state, then checked when the Page asks.
type Bind<L> = Box<dyn FnOnce(Outlet<L>) -> Outlet<L> + Send>;
type Prepared<'a, L> = Pin<Box<dyn Future<Output = Result<Bind<L>, Response>> + Send + 'a>>;

struct Frame<L: DataLoader> {
    slot: Slot,
    prepare: Box<dyn for<'a> Fn(&'a mut Parts) -> Prepared<'a, L> + Send + Sync>,
}

#[derive(Clone, Copy)]
enum Slot {
    Layout,
    Document,
}

#[derive(Clone)]
struct ErasedFrame {
    layout: &'static str,
    frame: Arc<dyn Any + Send + Sync>,
}

#[derive(Clone, Default)]
struct Frames(Vec<ErasedFrame>);

fn with_frame<S, F, Args>(router: Router<S>, slot: Slot, layout: F) -> Router<S>
where
    S: PageState,
    F: PageLayout<S::Loader, Args>,
    Args: FromRequestParts<()> + Send + 'static,
{
    const {
        assert!(
            F::ROLE.is_layout(),
            "a layout or document must declare `const ROLE: ComponentRole = ComponentRole::LAYOUT`"
        );
    }
    let layout = Arc::new(layout);
    let frame = Frame::<S::Loader> {
        slot,
        prepare: Box::new(move |parts| {
            let layout = Arc::clone(&layout);
            Box::pin(async move {
                let args = Args::from_request_parts(parts, &())
                    .await
                    .map_err(IntoResponse::into_response)?;
                let bind: Bind<S::Loader> = Box::new(move |child| layout.wrap(args, child));
                Ok(bind)
            })
        }),
    };
    let erased = ErasedFrame {
        layout: type_name::<F>(),
        frame: Arc::new(frame),
    };
    router.layer(map_request(move |mut request: Request| {
        let frames = request.extensions_mut().get_or_insert_default::<Frames>();
        frames.0.push(erased.clone());
        ready(Ok::<_, Infallible>(request))
    }))
}

/// The layouts around the matched route, for a handler that needs its own status.
///
/// Registered Pages use it implicitly. In a custom handler or `.fallback(...)`,
/// extract it and render a Page:
///
/// ```
/// # use axum::{http::StatusCode, response::IntoResponse, Router};
/// # use proa_core::{ComponentRole, WebContext, WebRenderSync, WriteError};
/// # use proa_framework_axum::Shell;
/// # struct NotFound;
/// # impl WebRenderSync for NotFound {
/// #     const ROLE: ComponentRole = ComponentRole::PAGE;
/// #     fn render(self, _: &mut WebContext) -> Result<(), WriteError> { Ok(()) }
/// # }
/// async fn missing(shell: Shell) -> impl IntoResponse {
///     (StatusCode::NOT_FOUND, shell.render(NotFound))
/// }
/// # let _: Router = Router::new().fallback(missing);
/// ```
pub struct Shell<L: DataLoader = NoLoader> {
    layouts: Vec<Bind<L>>,
    document: Option<Bind<L>>,
    loader: Arc<L>,
}

impl<S, L> FromRequestParts<S> for Shell<L>
where
    S: PageState<Loader = L>,
    L: DataLoader + 'static,
{
    type Rejection = Response;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Response> {
        let Frames(frames) = parts.extensions.get().cloned().unwrap_or_default();
        let mut layouts = Vec::with_capacity(frames.len());
        let mut document = None;
        for ErasedFrame { layout, frame } in frames {
            // Never drop a layout silently: it may be the one that refuses.
            let Some(frame) = frame.downcast_ref::<Frame<L>>() else {
                tracing::error!(
                    layout,
                    page_loader = type_name::<L>(),
                    "a layout and a Page below it use different data loaders; register \
                     both on routers with the same `PageState::Loader`"
                );
                return Err(StatusCode::INTERNAL_SERVER_ERROR.into_response());
            };
            let bind = (frame.prepare)(parts).await?;
            match frame.slot {
                Slot::Layout => layouts.push(bind),
                Slot::Document => document = Some(bind),
            }
        }
        Ok(Self {
            layouts,
            document,
            loader: state.loader(parts),
        })
    }
}

impl<L: DataLoader + 'static> Shell<L> {
    /// Render a Page inside the enclosing layouts and document.
    pub fn render<P, Kind>(self, page: P) -> RouteResponse<L>
    where
        P: RenderPage<L, Kind>,
    {
        const {
            assert!(
                P::ROLE.is_page(),
                "a Page must declare `const ROLE: ComponentRole = ComponentRole::PAGE`"
            );
        }
        let body = self
            .layouts
            .into_iter()
            .rev()
            .fold(page.into_outlet(), |child, bind| bind(child));
        let document = match self.document {
            Some(bind) => bind(body),
            None => Outlet::new(DefaultDocument(body)),
        };
        let response = RouteResponse::ssr_stream_with_loader(document, self.loader);
        // Pages always need the managed head. Keep the application's
        // configuration when `FrameworkBuilder::with_head` supplied one.
        let configured = ROUTE_CONTEXT
            .try_with(|cx| cx.borrow().head_config().is_some())
            .unwrap_or(false);
        if configured {
            response
        } else {
            response.with_head(HeadConfig::default())
        }
    }
}

struct DefaultDocument<C>(C);

impl<L: DataLoader, C: WebRender<L>> WebRender<L> for DefaultDocument<C> {
    fn render(
        self,
        cx: &mut WebContext<L>,
    ) -> RenderOutcome<impl Future<Output = Result<(), WriteError>>> {
        html! {
            <!DOCTYPE html>
            <html lang="en">
                <head>
                    <meta charset="utf-8" />
                    <meta name="viewport" content="width=device-width, initial-scale=1" />
                    {cx.head()}
                </head>
                <body>{self.0}</body>
            </html>
        }
        .render(cx)
    }
}

// The traits below only describe what the registration methods accept. The
// marker types keep the sync, async, value and extractor forms from overlapping.
#[doc(hidden)]
pub struct Sync_;
#[doc(hidden)]
pub struct Async_;
#[doc(hidden)]
pub struct Value<R>(R);
#[doc(hidden)]
pub struct Extracted<R>(R);

/// A component that can be the selected Page. Implemented for every
/// `WebRenderSync` and `WebRender` component.
#[diagnostic::on_unimplemented(
    message = "`{Self}` cannot be rendered as a Page",
    note = "implement `WebRenderSync` or `WebRender` for it, with `ROLE = ComponentRole::PAGE`"
)]
pub trait RenderPage<L: DataLoader, Kind>: Send + 'static {
    #[doc(hidden)]
    const ROLE: ComponentRole;
    #[doc(hidden)]
    fn into_outlet(self) -> Outlet<L>;
}

impl<L: DataLoader, P: WebRenderSync<L> + Send + 'static> RenderPage<L, Sync_> for P {
    const ROLE: ComponentRole = P::ROLE;
    fn into_outlet(self) -> Outlet<L> {
        Outlet::new(to_async(self))
    }
}

impl<L: DataLoader, P: WebRender<L> + Send + 'static> RenderPage<L, Async_> for P {
    const ROLE: ComponentRole = P::ROLE;
    fn into_outlet(self) -> Outlet<L> {
        Outlet::new(self)
    }
}

/// A Page with a Markdown body. Implemented for every `MdRenderSync` and
/// `MdRender` component.
#[diagnostic::on_unimplemented(
    message = "`{Self}` has no Markdown version",
    label = "`.page()` serves HTML and Markdown",
    note = "implement `MdRenderSync` for `{Self}`, or register it with `.page_html()`"
)]
pub trait MarkdownPage<L: DataLoader, Kind>: Send + 'static {
    #[doc(hidden)]
    fn into_markdown(self) -> impl MdRender<L> + Send + 'static;
}

impl<L: DataLoader, P: MdRenderSync<L> + Send + 'static> MarkdownPage<L, Sync_> for P {
    fn into_markdown(self) -> impl MdRender<L> + Send + 'static {
        to_md_async(self)
    }
}

impl<L: DataLoader, P: MdRender<L> + Send + 'static> MarkdownPage<L, Async_> for P {
    fn into_markdown(self) -> impl MdRender<L> + Send + 'static {
        self
    }
}

/// What `.page()` and `.page_html()` accept: a cloneable Page, or a tuple
/// struct whose fields are up to four extractors.
#[diagnostic::on_unimplemented(
    message = "`{Self}` cannot be registered as a Page",
    label = "expected a Page component",
    note = "a Page implements `WebRenderSync` or `WebRender` with `ROLE = ComponentRole::PAGE`",
    note = "it is a value that is `Clone`, or a tuple struct whose fields are Axum extractors"
)]
pub trait PageSource<L: DataLoader, Args, Kind>: Clone + Send + Sync + 'static {
    #[doc(hidden)]
    type Render;
    #[doc(hidden)]
    type Page: RenderPage<L, Self::Render>;
    #[doc(hidden)]
    fn build(self, args: Args) -> Self::Page;
}

impl<L, P, R> PageSource<L, (), Value<R>> for P
where
    L: DataLoader,
    P: RenderPage<L, R> + Clone + Sync,
{
    type Render = R;
    type Page = P;
    fn build(self, (): ()) -> P {
        self
    }
}

macro_rules! extracted {
    ($($Arg:ident $arg:ident),+) => {
        impl<L, F, P, R, $($Arg),+> PageSource<L, ($($Arg,)+), Extracted<R>> for F
        where
            L: DataLoader,
            F: FnOnce($($Arg),+) -> P + Clone + Send + Sync + 'static,
            P: RenderPage<L, R>,
        {
            type Render = R;
            type Page = P;
            fn build(self, ($($arg,)+): ($($Arg,)+)) -> P {
                self($($arg),+)
            }
        }
    };
}
extracted!(A a);
extracted!(A a, B b);
extracted!(A a, B b, C c);
extracted!(A a, B b, C c, D d);

/// What `.layout()` and `.document()` accept: a function or tuple struct that
/// takes the child, or one extractor and the child, and returns a component
/// with `ROLE = ComponentRole::LAYOUT`.
#[diagnostic::on_unimplemented(
    message = "`{Self}` cannot be registered as a layout",
    label = "expected `Layout(child)` or `Layout(extractor, child)`",
    note = "the component must implement `WebRender` for any child; group several extractors in a tuple"
)]
pub trait PageLayout<L: DataLoader, Args>: Send + Sync + 'static {
    #[doc(hidden)]
    const ROLE: ComponentRole;
    #[doc(hidden)]
    fn wrap(&self, args: Args, child: Outlet<L>) -> Outlet<L>;
}

impl<L, F, C> PageLayout<L, ()> for F
where
    L: DataLoader,
    F: Fn(Outlet<L>) -> C + Send + Sync + 'static,
    C: WebRender<L> + Send + 'static,
{
    const ROLE: ComponentRole = C::ROLE;
    fn wrap(&self, (): (), child: Outlet<L>) -> Outlet<L> {
        Outlet::new(self(child))
    }
}

impl<L, F, T, C> PageLayout<L, (T,)> for F
where
    L: DataLoader,
    F: Fn(T, Outlet<L>) -> C + Send + Sync + 'static,
    C: WebRender<L> + Send + 'static,
{
    const ROLE: ComponentRole = C::ROLE;
    fn wrap(&self, (value,): (T,), child: Outlet<L>) -> Outlet<L> {
        Outlet::new(self(value, child))
    }
}

/// Fill a route pattern's captures from the current request.
///
/// On `/w/acme`, `route_url(cx, "/w/{org}/billing")` is `/w/acme/billing`, with
/// each value percent-encoded and the deployment base path prepended. It is an
/// error to name a capture the matched route does not have.
pub fn route_url<L: DataLoader, B: WriteBuf>(
    cx: &WebContext<L, B>,
    pattern: &str,
) -> Result<String, WriteError> {
    let mut path = String::with_capacity(pattern.len() + 16);
    let mut rest = pattern;
    while let Some((before, after)) = rest.split_once('{') {
        let (name, after) = after
            .split_once('}')
            .ok_or_else(|| WriteError::render(format!("unclosed `{{` in route `{pattern}`")))?;
        path.push_str(before);
        let missing = || {
            WriteError::render(format!(
                "route `{pattern}` needs `{name}`, which this request does not have"
            ))
        };
        if let Some(name) = name.strip_prefix('*') {
            let value = cx.param(name).ok_or_else(missing)?;
            for (index, segment) in value.split('/').enumerate() {
                if index > 0 {
                    path.push('/');
                }
                path.extend(encode_segment(segment));
            }
        } else {
            path.extend(encode_segment(cx.param(name).ok_or_else(missing)?));
        }
        rest = after;
    }
    path.push_str(rest);
    cx.url(&path).try_to_string()
}
