// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

//! Page and layout registration on an ordinary Axum `Router`.

use std::any::{type_name, Any};
use std::convert::Infallible;
use std::future::{ready, Future};
use std::marker::PhantomData;
use std::sync::Arc;

use axum::extract::{FromRequestParts, MatchedPath, OriginalUri, RawPathParams, Request};
use axum::http::{request::Parts, StatusCode};
use axum::middleware::map_request;
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::Router;
use futures::future::{BoxFuture, LocalBoxFuture};
use proa_core::{
    managed_head::ProviderGuard, to_md_async, web::base_path::encode_path_segment, AppUrl,
    BoxedWebRender, ComponentRole, DataLoader, HeadConfig, MdRender, MdRenderSync, NoLoader,
    RenderMode, RenderOutcome, RouteParam, SyncHeadOperation, WebContext, WebRender, WebRenderSync,
    WriteBuf, WriteError,
};
use proa_framework_core::{navigation as visit, PageAgent, VisitKind};
use proa_macros::html;

use super::cdn_cache::{CacheableStream, FrameworkDocument, MayStore};
use super::context::ROUTE_CONTEXT;
use super::navigation;
use super::page_cache::downstream_policy;
use super::representation::{
    advertise_markdown, markdown_page, markdown_preference, MarkdownPreference,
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
/// Registration supplies the metadata role. Omit `const ROLE` even when
/// implementing `render_head`. A Page seals the head after inheriting its
/// document and layouts' metadata. Matching explicit roles still work.
/// Pass the component itself. A box or other child container hides its
/// metadata hook until the body renders, too late to change the response.
///
/// ```
/// use axum::Router;
/// use proa_core::{MdRenderSync, WebContext, WebRender, WebRenderSync, WriteError};
/// use proa_framework_axum::{PageRoutes, SyncHeadOperation};
/// # use proa_core::RenderOutcome;
/// # use std::future::Future;
///
/// #[derive(Clone)]
/// struct Overview;
///
/// impl WebRenderSync for Overview {
///     fn render_head(&self, cx: &mut WebContext) -> impl SyncHeadOperation {
///         cx.head_mut().title("Overview")
///     }
///     fn render(self, _: &mut WebContext) -> Result<(), WriteError> { Ok(()) }
/// }
/// # #[derive(Clone)]
/// # struct Billing;
/// # impl WebRenderSync for Billing {
/// #     fn render(self, _: &mut WebContext) -> Result<(), WriteError> { Ok(()) }
/// # }
/// # impl MdRenderSync for Billing {
/// #     fn render_md(self, _: &mut WebContext) -> Result<(), WriteError> { Ok(()) }
/// # }
/// # struct Workspace<C>(C);
/// # impl<C: WebRender> WebRender for Workspace<C> {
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
    /// the response for HTML and Markdown alike. So does a status or header set
    /// in `render_head`, by the Page or by a registered layout around it.
    ///
    /// A `PageCacheLayer` hit skips the Page's extractors. Put one that refuses
    /// visitors in a layout, whose Pages are never stored, or in middleware
    /// outside the cache.
    ///
    /// A `WebRenderSync` Page is sent once it is complete, so an error in it is
    /// a 500. A `WebRender` Page streams. An error after its head cuts the
    /// response short. Once the response head is ready, independent
    /// Suspense sections can load concurrently. For an in-order visit,
    /// a layout section before its `Outlet` may still run inline while
    /// Proa waits for the Page's metadata.
    ///
    /// Browser document visits receive fallbacks and swaps. On a layout
    /// visit, independent sections can still load concurrently, but the
    /// browser receives one complete update in document order. Sections
    /// inside an error boundary stay inline so it can rewind its output.
    /// Recognized crawlers, link previews and tools like `curl` receive
    /// the resolved HTML in document
    /// order. See [`PageAgent`] and [`stream_in_order`](Self::stream_in_order).
    ///
    /// `/about` also serves `/about.md`. An index, or a path that ends in a
    /// capture, serves `index.md` below it. The canonical URL links to it, and
    /// also answers with Markdown when `Accept` names `text/markdown` and does not
    /// rank HTML higher, or when an AI product is fetching the page for a person
    /// (`Claude-User`, `ChatGPT-User`) and `Accept` allows it. Search and training
    /// crawlers get HTML unless they request Markdown.
    ///
    /// Panics at startup if the path ends in a wildcard such as `{*path}`, since
    /// no Markdown URL can follow it. Use [`page_html`](Self::page_html) there.
    fn page<F, Args, Kind, Md: 'static>(self, path: &str, page: F) -> Self
    where
        F: PageSource<S::Loader, Args, Kind>,
        F::Page: MarkdownPage<S::Loader, Md>,
        Args: FromRequestParts<S> + Send + 'static;

    /// Serve a Page as HTML only, with the same automatic Suspense
    /// delivery as [`page`](Self::page).
    ///
    /// Omit `ROLE` or keep an existing `PAGE` declaration. Registering
    /// a component that explicitly declares `LAYOUT` is a build error.
    ///
    /// ```compile_fail,E0080
    /// # use axum::Router;
    /// # use proa_core::{ComponentRole, WebContext, WebRenderSync, WriteError};
    /// # use proa_framework_axum::PageRoutes;
    /// # #[derive(Clone)]
    /// # struct Sidebar;
    /// impl WebRenderSync for Sidebar {
    ///     const ROLE: ComponentRole = ComponentRole::LAYOUT;
    /// #   fn render(self, _: &mut WebContext) -> Result<(), WriteError> { Ok(()) }
    /// }
    /// let _: Router = Router::new().page_html("/", Sidebar);
    /// ```
    fn page_html<F, Args, Kind>(self, path: &str, page: F) -> Self
    where
        F: PageSource<S::Loader, Args, Kind>,
        Args: FromRequestParts<S> + Send + 'static;

    /// Put a layout around every Page above this call, nested routers included.
    ///
    /// On supported browsers an ordinary link between Pages keeps the common
    /// layouts mounted. Proa replaces the contents of the deepest matching
    /// `Outlet`. The server still renders every visit, including the layout.
    /// Changed layout markup, a different document or an unsupported response
    /// ends reuse at that boundary. Set `data-proa-reload` on a link to force
    /// a document visit, or use [`without_layout_navigation`](Self::without_layout_navigation).
    ///
    /// `layout` takes the child, or one extractor and the child. Use a tuple for
    /// several extractors. They run for the Markdown representation too, so a
    /// layout that refuses a request refuses it in every format, and no page
    /// cache stores a Page inside a layout that takes one. Handlers that are not
    /// Pages are not covered: guard those with Axum middleware.
    ///
    /// An access check must be an extractor. Markdown leaves out the layout's
    /// HTML, so a check in its body applies only to HTML. A page cache hit skips
    /// its `render_head`.
    /// Markdown runs the hook on the component returned by each registration.
    /// A component nested inside `html!` only runs during HTML rendering.
    /// Register each layout that sets headers or status with its own `.layout()`.
    ///
    /// The extractors read the state of the Page's router, so call this before
    /// `with_state`. A Page whose router has a state of another type fails with
    /// a 500.
    ///
    /// Return the layout component so its hook can run for Markdown. The
    /// `Outlet` is the layout's input and cannot itself serve as the layout.
    ///
    /// ```compile_fail,E0080
    /// # use axum::Router;
    /// # use proa_framework_axum::{PageRoutes, Outlet};
    /// let _: Router = Router::new().layout(|child: Outlet| child);
    /// ```
    fn layout<F, Args>(self, layout: F) -> Self
    where
        F: PageLayout<S::Loader, Args>,
        Args: FromRequestParts<S> + Send + 'static;

    /// Send streamed HTML in document order to every visitor of the Pages
    /// registered so far, including nested routers. For example, use this
    /// for a section that must be readable with JavaScript disabled even
    /// in a browser. Suspense sections still load concurrently.
    ///
    /// Markdown, layout visits and ordinary Axum handlers are unaffected.
    /// This option is available on Axum routers and wrappers that can
    /// convert to and from [`Router<S>`](Router). Other implementations of
    /// [`PageRoutes`] can register Pages without implementing HTTP streaming.
    fn stream_in_order(self) -> Self
    where
        Self: Into<Router<S>> + From<Router<S>>,
    {
        Self::from(self.into().layer(axum::Extension(ForceInOrder)))
    }

    /// Keep the Pages registered so far server-only. They render the same
    /// layouts without outlet markers or a navigation module. This does not
    /// disable RSJS islands or change Markdown.
    fn without_layout_navigation(self) -> Self;

    /// Replace the default HTML document for every Page above this call.
    ///
    /// `document` is a layout that writes `<html>`, `<head>` with `{cx.head()}`,
    /// and `<body>`. Only the one registered closest to the Page runs.
    fn document<F, Args>(self, document: F) -> Self
    where
        F: PageLayout<S::Loader, Args>,
        Args: FromRequestParts<S> + Send + 'static;
}

impl<S: PageState> PageRoutes<S> for Router<S> {
    fn page<F, Args, Kind, Md: 'static>(self, path: &str, page: F) -> Self
    where
        F: PageSource<S::Loader, Args, Kind>,
        F::Page: MarkdownPage<S::Loader, Md>,
        Args: FromRequestParts<S> + Send + 'static,
    {
        let suffix = markdown_suffix(path);
        let markdown_path = format!("{}{suffix}", path.trim_end_matches('/'));
        let alias = page.clone();
        // Both handlers extract `Shell`: Markdown has no layouts around it, but
        // they may refuse the request or decide the response's status.
        let canonical = get(
            move |format: Format,
                  shell: Shell<S::Loader>,
                  OriginalUri(uri): OriginalUri,
                  args: Args| async move {
                let page = page.build(args);
                let mut response = match format {
                    Format::Html(delivery) => {
                        let mut response = shell.respond(page, delivery).await;
                        advertise_markdown(response.headers_mut(), &uri, suffix);
                        response
                    }
                    Format::Markdown => shell.respond_markdown(page, true).await,
                    Format::MarkdownForAgent => {
                        let mut response = shell.respond_markdown(page, true).await;
                        downstream_policy(response.headers_mut(), "private, no-store");
                        response
                    }
                };
                if let Some(document) = response.extensions_mut().get_mut::<FrameworkDocument>() {
                    document.vary_accept = true;
                }
                response
            },
        );
        let markdown = get(move |shell: Shell<S::Loader>, args: Args| async move {
            shell.respond_markdown(alias.build(args), false).await
        });
        navigation::register(self, path)
            .route(path, canonical)
            .route(&markdown_path, markdown)
    }

    fn page_html<F, Args, Kind>(self, path: &str, page: F) -> Self
    where
        F: PageSource<S::Loader, Args, Kind>,
        Args: FromRequestParts<S> + Send + 'static,
    {
        navigation::register(self, path).route(
            path,
            get(
                move |delivery: HtmlDelivery, shell: Shell<S::Loader>, args: Args| async move {
                    shell.respond(page.build(args), delivery).await
                },
            ),
        )
    }

    fn layout<F, Args>(self, layout: F) -> Self
    where
        F: PageLayout<S::Loader, Args>,
        Args: FromRequestParts<S> + Send + 'static,
    {
        with_frame(self, Slot::Layout, layout)
    }

    fn without_layout_navigation(self) -> Self {
        self.layer(axum::Extension(navigation::Disabled))
    }

    fn document<F, Args>(self, document: F) -> Self
    where
        F: PageLayout<S::Loader, Args>,
        Args: FromRequestParts<S> + Send + 'static,
    {
        with_frame(self, Slot::Document, document)
    }
}

#[derive(Clone, Copy)]
struct ForceInOrder;

/// Capture the hint before user extractors can consume request headers.
/// The client protocol and a cacheable stream each have a fixed format.
enum HtmlDelivery {
    Client,
    Document { agent: PageAgent, forced: bool },
}

impl<S: Sync> FromRequestParts<S> for HtmlDelivery {
    type Rejection = Infallible;

    async fn from_request_parts(parts: &mut Parts, _: &S) -> Result<Self, Infallible> {
        if VisitKind::from_headers(&parts.headers).is_client() {
            return Ok(Self::Client);
        }
        Ok(Self::Document {
            agent: PageAgent::from_headers(&parts.headers),
            forced: parts.extensions.get::<ForceInOrder>().is_some(),
        })
    }
}

/// What a client gets at a Page's canonical URL. The handler extracts this first:
/// a request that refuses storage must not wait, or make others wait, for a page
/// cache while its other extractors run.
enum Format {
    Html(HtmlDelivery),
    Markdown,
    /// Shared caches do not key on `User-Agent`. This must reach none of them, or
    /// a browser could get it.
    MarkdownForAgent,
}

impl<S: Sync> FromRequestParts<S> for Format {
    type Rejection = Infallible;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Infallible> {
        let delivery = HtmlDelivery::from_request_parts(parts, state).await?;
        let HtmlDelivery::Document { agent, .. } = delivery else {
            return Ok(Self::Html(delivery));
        };
        Ok(match markdown_preference(&parts.headers) {
            MarkdownPreference::Preferred | MarkdownPreference::Tied => Self::Markdown,
            MarkdownPreference::Implicit if agent == PageAgent::Reader => {
                refuse_storage(parts);
                Self::MarkdownForAgent
            }
            _ => Self::Html(delivery),
        })
    }
}

/// Keep the response out of the page caches around this handler.
fn refuse_storage(parts: &Parts) {
    if let Some(storage) = parts.extensions.get::<MayStore>() {
        storage.refuse();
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
// first, and only a Page resolves them. The types are erased because a nested
// router may have its own state, then checked when the Page asks.
struct Frame<L: DataLoader> {
    prepare: Box<Prepare<L>>,
}

type Prepare<L> = dyn for<'a> Fn(&'a mut Parts, &'a AnyState) -> BoxFuture<'a, Result<Box<dyn Bound<L>>, Response>>
    + Send
    + Sync;
type AnyState = dyn Any + Send + Sync;

#[derive(Clone, Copy, PartialEq)]
enum Slot {
    Layout,
    Document,
}

#[derive(Clone)]
struct ErasedFrame {
    slot: Slot,
    key: usize,
    layout: &'static str,
    reads_request: bool,
    frame: Arc<AnyState>,
}

#[derive(Clone, Default)]
struct Frames(Vec<ErasedFrame>);

fn with_frame<S, F, Args>(router: Router<S>, slot: Slot, layout: F) -> Router<S>
where
    S: PageState,
    F: PageLayout<S::Loader, Args>,
    Args: FromRequestParts<S> + Send + 'static,
{
    const {
        assert!(
            <F::Component as WebRender<S::Loader>>::__PROA_CAN_REGISTER,
            "return the layout or document itself, not an Outlet or child container; the router must be able to run its head hook without rendering HTML"
        );
        assert!(
            !<F::Component as WebRender<S::Loader>>::ROLE.is_page(),
            "a layout or document declares ComponentRole::PAGE; remove its ROLE or register it as a Page"
        );
    }
    let layout = Arc::new(layout);
    let frame = Frame::<S::Loader> {
        prepare: Box::new(move |parts, state| {
            let layout = Arc::clone(&layout);
            Box::pin(async move {
                let args = match F::without_request() {
                    Some(args) => args,
                    None => {
                        let state = state.downcast_ref::<S>().ok_or_else(|| {
                            mismatch(type_name::<F>(), "router state", type_name::<S>())
                        })?;
                        Args::from_request_parts(parts, state)
                            .await
                            .map_err(IntoResponse::into_response)?
                    }
                };
                Ok(Box::new(Binding { layout, args }) as Box<dyn Bound<S::Loader>>)
            })
        }),
    };
    let erased = ErasedFrame {
        slot,
        key: navigation::registration(),
        layout: type_name::<F>(),
        reads_request: F::without_request().is_none(),
        frame: Arc::new(frame),
    };
    router.layer(map_request(move |mut request: Request| {
        let frames = request.extensions_mut().get_or_insert_default::<Frames>();
        frames.0.push(erased.clone());
        ready(Ok::<_, Infallible>(request))
    }))
}

/// Never drop a layout silently: it may be the one that refuses.
fn mismatch(layout: &str, what: &str, expected: &str) -> Response {
    tracing::error!(
        layout,
        expected,
        "a layout and a Page inside it have a different {what}; register both on routers with \
         the same state, and call `.layout` before `.with_state`"
    );
    StatusCode::INTERNAL_SERVER_ERROR.into_response()
}

/// A layout with its extracted values, waiting for its child.
trait Bound<L: DataLoader>: Send {
    fn wrap(self: Box<Self>, child: Outlet<L>) -> Outlet<L>;

    /// Run only the layout's `render_head`.
    fn head<'a>(
        self: Box<Self>,
        cx: &'a mut WebContext<L>,
    ) -> LocalBoxFuture<'a, Result<ProviderGuard, WriteError>>
    where
        Self: 'a;
}

struct Binding<F, Args> {
    layout: Arc<F>,
    args: Args,
}

impl<L, F, Args> Bound<L> for Binding<F, Args>
where
    L: DataLoader,
    F: PageLayout<L, Args>,
    Args: Send + 'static,
{
    fn wrap(self: Box<Self>, child: Outlet<L>) -> Outlet<L> {
        Outlet::new(Registered::<_, false>(self.layout.wrap(self.args, child)))
    }

    fn head<'a>(
        self: Box<Self>,
        cx: &'a mut WebContext<L>,
    ) -> LocalBoxFuture<'a, Result<ProviderGuard, WriteError>>
    where
        Self: 'a,
    {
        Box::pin(async move {
            let layout = self.layout.wrap(self.args, Outlet::from_sync(()));
            let hook = cx
                .require_managed_head()?
                .begin_hook_for(type_name::<F::Component>())?;
            hook.finish(layout.render_head(cx).await)
        })
    }
}

type PreparedFrame<L> = (usize, Box<dyn Bound<L>>);

/// The layouts around the matched route, for a handler that needs its own status.
///
/// Registered Pages use it implicitly. In a custom handler or `.fallback(...)`,
/// extract it and render a Page. The response streams; use
/// `shell.render(page).buffered().await` to finish it first.
///
/// ```
/// # use axum::{http::StatusCode, response::IntoResponse, Router};
/// # use proa_core::{WebContext, WebRenderSync, WriteError};
/// # use proa_framework_axum::Shell;
/// # struct NotFound;
/// # impl WebRenderSync for NotFound {
/// #     fn render(self, _: &mut WebContext) -> Result<(), WriteError> { Ok(()) }
/// # }
/// async fn missing(shell: Shell) -> impl IntoResponse {
///     (StatusCode::NOT_FOUND, shell.render(NotFound))
/// }
/// # let _: Router = Router::new().fallback(missing);
/// ```
pub struct Shell<L: DataLoader = NoLoader> {
    layouts: Vec<PreparedFrame<L>>,
    document: Option<PreparedFrame<L>>,
    loader: Arc<L>,
    navigation: bool,
    cache: Option<visit::PublicLayoutCache>,
}

impl<S, L> FromRequestParts<S> for Shell<L>
where
    S: PageState<Loader = L>,
    L: DataLoader + 'static,
{
    type Rejection = Response;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Response> {
        fill_route_params(parts).await;
        let Frames(mut frames) = parts.extensions.get().cloned().unwrap_or_default();
        // The closest document replaces the others, which then must not run.
        let closest = frames.iter().rposition(|f| f.slot == Slot::Document);
        let document_key = closest.map_or(0, |index| frames[index].key);
        let outer = frames.iter().find(|f| f.slot == Slot::Layout);
        let navigation = outer.is_some()
            && parts.extensions.get::<navigation::Disabled>().is_none()
            && ROUTE_CONTEXT
                .try_with(|cx| {
                    cx.borrow().navigation_route.as_ref().is_some_and(|route| {
                        parts
                            .extensions
                            .get::<MatchedPath>()
                            .is_some_and(|current| current.as_str() == route.as_str())
                    })
                })
                .unwrap_or(false);
        let layout_visit = VisitKind::from_headers(&parts.headers) == VisitKind::Layout;
        let requested = layout_visit && parts.headers.contains_key("x-proa-cache");
        let cache = parts
            .extensions
            .get::<visit::PublicLayoutCache>()
            .copied()
            .filter(|cache| {
                requested
                    && parts.extensions.get::<proa_core::CspNonce>().is_none()
                    && cache.accepts(&parts.method, &parts.headers)
            });
        // Reject an incompatible client visit before either the layout or
        // the Page can fetch data. A document visit runs every extractor.
        if layout_visit
            && (!navigation
                || (requested && cache.is_none())
                || !visit::matches_shell(
                    &parts.headers,
                    document_key,
                    outer.map_or(0, |frame| frame.key),
                ))
        {
            refuse_storage(parts);
            return Err(visit::document_visit());
        }
        let mut index = 0..;
        frames.retain(|f| index.next() == closest || f.slot == Slot::Layout);

        // A stored Page would skip a layout's extractor, and its refusal.
        if frames.iter().any(|frame| frame.reads_request) {
            refuse_storage(parts);
        }
        let mut layouts = Vec::with_capacity(frames.len());
        let mut document = None;
        for frame in frames {
            let Some(typed) = frame.frame.downcast_ref::<Frame<L>>() else {
                return Err(mismatch(frame.layout, "data loader", type_name::<L>()));
            };
            let bound = (frame.key, (typed.prepare)(parts, state).await?);
            match frame.slot {
                Slot::Layout => layouts.push(bound),
                Slot::Document => document = Some(bound),
            }
        }
        Ok(Self {
            navigation,
            cache,
            layouts,
            document,
            loader: state.loader(parts),
        })
    }
}

/// The route context reads the captures from the matched pattern. A `.fallback`
/// handler, or a router mounted with `nest_service`, has none, or has that of a
/// route outside it. Axum still has every value.
async fn fill_route_params(parts: &mut Parts) {
    let Ok(captured) = RawPathParams::from_request_parts(parts, &()).await else {
        return;
    };
    let _ = ROUTE_CONTEXT.try_with(|cx| {
        let mut cx = cx.borrow_mut();
        if cx.current_route_params().len() != captured.iter().count() {
            let params = captured
                .iter()
                .map(|(name, value)| RouteParam::new(name, value));
            cx.set_route_params(params.collect());
        }
    });
}

impl<L: DataLoader + 'static> Shell<L> {
    /// Render a Page inside the enclosing layouts and document. This selects
    /// the Page just like `.page_html()`, so it needs no `const ROLE`.
    /// Pass the Page directly. An `Outlet` has already erased its head hook.
    ///
    /// ```compile_fail,E0080
    /// # use axum::{Router, routing::get};
    /// # use proa_framework_axum::{Shell, Outlet};
    /// let _: Router = Router::new().route("/", get(|shell: Shell| async move {
    ///     shell.render(Outlet::from_sync(()))
    /// }));
    /// ```
    pub fn render<P, Kind>(self, page: P) -> RouteResponse<L>
    where
        P: RenderPage<L, Kind>,
    {
        const {
            assert!(
                P::ROLE.is_page(),
                "a custom RenderPage implementation must supply a Page boundary"
            );
        }
        let mut body = page.into_outlet();
        for (key, layout) in self.layouts.into_iter().rev() {
            if self.navigation {
                body = Outlet::new(visit::outlet(key, body));
            }
            body = layout.wrap(body);
        }
        if self.navigation {
            let document = self.document.as_ref().map_or(0, |(key, _)| *key);
            body = Outlet::new(visit::with_runtime(
                document,
                navigation::PATH.as_str(),
                body,
            ));
        }
        let document = match self.document {
            Some((_, document)) => document.wrap(body),
            None => Outlet::new(DefaultDocument(body)),
        };
        RouteResponse::ssr_stream_with_loader(document, self.loader)
            .with_head(head_config())
            .with_layout_cache(self.cache)
    }

    async fn respond<P, Kind>(self, page: P, delivery: HtmlDelivery) -> Response
    where
        P: RenderPage<L, Kind>,
    {
        let navigation = self.navigation;
        let cache = self.cache;
        let response = self.render(page);
        let mut response = if !P::STREAMS {
            response.buffered().await
        } else if let HtmlDelivery::Document { agent, forced } = delivery {
            let mut html = if forced || agent.prefers_in_order() {
                response.with_render_mode(RenderMode::ChunkedInOrder).await
            } else {
                response.await
            };
            // Page caches already render in order for every visitor. Keep
            // that single entry shareable without varying on raw UA strings.
            if !forced && html.extensions().get::<CacheableStream>().is_none() {
                if let Some(document) = html.extensions_mut().get_mut::<FrameworkDocument>() {
                    document.vary_agent = true;
                }
            }
            html
        } else {
            response.await
        };
        if navigation {
            visit::mark_page(&mut response);
            if let Some(cache) = cache {
                response.extensions_mut().insert(cache);
            }
        }
        response
    }

    async fn respond_markdown<P, Kind, Md>(self, page: P, canonical: bool) -> Response
    where
        P: RenderPage<L, Kind> + MarkdownPage<L, Md>,
        Kind: 'static,
        Md: 'static,
    {
        let page = MarkdownDocument {
            head: head_config(),
            around: self
                .document
                .into_iter()
                .chain(self.layouts)
                .map(|(_, frame)| frame)
                .collect(),
            page,
            kinds: PhantomData,
        };
        markdown_page(page, self.loader, canonical).await
    }
}

/// Pages always need the managed head. Keep the application's configuration
/// when `FrameworkBuilder::with_head` supplied one.
fn head_config() -> HeadConfig {
    ROUTE_CONTEXT
        .try_with(|cx| cx.borrow().head_config().cloned())
        .ok()
        .flatten()
        .unwrap_or_default()
}

/// A Page as Markdown. It first runs `render_head` of the document, each layout
/// and the Page, which may set the status and headers. The titles go unused.
struct MarkdownDocument<L: DataLoader, P, Kind, Md> {
    head: HeadConfig,
    around: Vec<Box<dyn Bound<L>>>,
    page: P,
    kinds: PhantomData<fn() -> (Kind, Md)>,
}

impl<L, P, Kind, Md> MdRender<L> for MarkdownDocument<L, P, Kind, Md>
where
    L: DataLoader,
    P: RenderPage<L, Kind> + MarkdownPage<L, Md>,
{
    fn render_md(
        self,
        cx: &mut WebContext<L>,
    ) -> RenderOutcome<impl Future<Output = Result<(), WriteError>>> {
        RenderOutcome::pending(async move {
            cx.configure_head(self.head, Arc::new(|_, _| Ok(())))?;
            let head = cx.require_managed_head()?;
            let mut providers = Vec::with_capacity(self.around.len() + 1);
            for layout in self.around {
                providers.push(layout.head(cx).await?);
            }
            let hook = head.begin_hook_for(type_name::<P>())?;
            providers.push(hook.finish(self.page.head(cx).await)?);
            head.seal()?;
            for provider in providers {
                provider.finish(Ok(()))?;
            }
            self.page.into_markdown().render_md(cx).resolve().await
        })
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

// Supply the role before the outlet erases the type. Forward the inner hook
// and body directly so the existing head dispatcher enters each boundary
// once. A sync Page needs its role before the sync-to-async adapter too.
struct Registered<C, const IS_PAGE: bool>(C);

impl<L: DataLoader, C: WebRenderSync<L>> WebRenderSync<L> for Registered<C, true> {
    const ROLE: ComponentRole = ComponentRole::PAGE;

    fn render_head(&self, cx: &mut WebContext<L>) -> impl SyncHeadOperation {
        self.0.render_head(cx)
    }

    fn render(self, cx: &mut WebContext<L>) -> Result<(), WriteError> {
        self.0.render(cx)
    }
}

impl<L: DataLoader, C: WebRender<L>, const IS_PAGE: bool> WebRender<L> for Registered<C, IS_PAGE> {
    const ROLE: ComponentRole = if IS_PAGE {
        ComponentRole::PAGE
    } else {
        ComponentRole::LAYOUT
    };

    fn render_head(&self, cx: &mut WebContext<L>) -> impl Future<Output = Result<(), WriteError>> {
        self.0.render_head(cx)
    }

    fn render(
        self,
        cx: &mut WebContext<L>,
    ) -> RenderOutcome<impl Future<Output = Result<(), WriteError>>> {
        self.0.render(cx)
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
    note = "implement `WebRenderSync` or `WebRender` for it"
)]
pub trait RenderPage<L: DataLoader, Kind>: Send + 'static {
    #[doc(hidden)]
    const ROLE: ComponentRole;
    /// Whether to send the head before the body is complete.
    #[doc(hidden)]
    const STREAMS: bool;
    #[doc(hidden)]
    fn head(&self, cx: &mut WebContext<L>) -> impl Future<Output = Result<(), WriteError>>;
    #[doc(hidden)]
    fn into_outlet(self) -> Outlet<L>;
}

const fn page_role(declared: ComponentRole, can_register: bool) -> ComponentRole {
    assert!(
        can_register,
        "pass the Page itself, not an Outlet or child container; the router must be able to run its head hook before its body"
    );
    assert!(
        !declared.is_layout(),
        "a Page declares ComponentRole::LAYOUT; remove its ROLE or register it as a layout"
    );
    ComponentRole::PAGE
}

impl<L: DataLoader, P: WebRenderSync<L> + Send + 'static> RenderPage<L, Sync_> for P {
    const ROLE: ComponentRole = page_role(P::ROLE, P::__PROA_CAN_REGISTER);
    const STREAMS: bool = false;
    async fn head(&self, cx: &mut WebContext<L>) -> Result<(), WriteError> {
        self.render_head(cx).finish()
    }
    fn into_outlet(self) -> Outlet<L> {
        Outlet::from_sync(Registered::<_, true>(self))
    }
}

impl<L: DataLoader, P: WebRender<L> + Send + 'static> RenderPage<L, Async_> for P {
    const ROLE: ComponentRole = page_role(P::ROLE, P::__PROA_CAN_REGISTER);
    const STREAMS: bool = true;
    fn head(&self, cx: &mut WebContext<L>) -> impl Future<Output = Result<(), WriteError>> {
        self.render_head(cx)
    }
    fn into_outlet(self) -> Outlet<L> {
        Outlet::new(Registered::<_, true>(self))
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
    note = "a Page implements `WebRenderSync` or `WebRender`",
    note = "it is a value that is `Clone`, or a tuple struct whose fields are Axum extractors"
)]
pub trait PageSource<L: DataLoader, Args, Kind>: Clone + Send + Sync + 'static {
    #[doc(hidden)]
    type Render: 'static;
    #[doc(hidden)]
    type Page: RenderPage<L, Self::Render>;
    #[doc(hidden)]
    fn build(self, args: Args) -> Self::Page;
}

impl<L, P, R> PageSource<L, (), Value<R>> for P
where
    L: DataLoader,
    P: RenderPage<L, R> + Clone + Sync,
    R: 'static,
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
            R: 'static,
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
/// takes the child, or one extractor and the child, and returns a `WebRender`
/// component. The router gives it the layout role.
#[diagnostic::on_unimplemented(
    message = "`{Self}` cannot be registered as a layout",
    label = "expected `Layout(child)` or `Layout(extractor, child)`",
    note = "the component must implement `WebRender` for any child; group several extractors in a tuple"
)]
pub trait PageLayout<L: DataLoader, Args>: Send + Sync + 'static {
    #[doc(hidden)]
    type Component: WebRender<L> + Send + 'static;
    /// The arguments of a layout that takes only its child.
    #[doc(hidden)]
    fn without_request() -> Option<Args>;
    #[doc(hidden)]
    fn wrap(&self, args: Args, child: Outlet<L>) -> Self::Component;
}

impl<L, F, C> PageLayout<L, ()> for F
where
    L: DataLoader,
    F: Fn(Outlet<L>) -> C + Send + Sync + 'static,
    C: WebRender<L> + Send + 'static,
{
    type Component = C;
    fn without_request() -> Option<()> {
        Some(())
    }
    fn wrap(&self, (): (), child: Outlet<L>) -> C {
        self(child)
    }
}

impl<L, F, T, C> PageLayout<L, (T,)> for F
where
    L: DataLoader,
    F: Fn(T, Outlet<L>) -> C + Send + Sync + 'static,
    C: WebRender<L> + Send + 'static,
{
    type Component = C;
    fn without_request() -> Option<(T,)> {
        None
    }
    fn wrap(&self, (value,): (T,), child: Outlet<L>) -> C {
        self(value, child)
    }
}

/// Fill a route pattern's captures from the current request.
///
/// On `/w/acme`, `route_url(cx, "/w/{org}/billing")` is `/w/acme/billing`, with
/// each value percent-encoded. Like `cx.url`, it adds the deployment base path in
/// `href={...}`, and suits `canonical` and other head fields. The result always
/// stays inside the pattern.
///
/// It is an error to name a capture that this request does not have, or whose
/// whole value is `.` or `..`. So is one that two routers around the Page both
/// use, even if one belongs to an application that forwards to this one: rename
/// the capture in either.
pub fn route_url<L: DataLoader, B: WriteBuf>(
    cx: &WebContext<L, B>,
    pattern: &str,
) -> Result<AppUrl<'static>, WriteError> {
    let mut path = String::with_capacity(pattern.len() + 16);
    let mut rest = pattern;
    while let Some((before, after)) = rest.split_once('{') {
        let (name, after) = after
            .split_once('}')
            .ok_or_else(|| WriteError::render(format!("unclosed `{{` in route `{pattern}`")))?;
        path.push_str(before);
        let capture = |name| {
            let params = cx.route_params().into_iter().flatten();
            let mut values = params.filter(|param| param.key() == name);
            let problem = match (values.next(), values.next()) {
                (Some(param), None) => return Ok(param.value()),
                (None, _) => "which this request does not have",
                _ => "but two routers around this Page both capture it; rename one",
            };
            Err(WriteError::render(format!(
                "route `{pattern}` needs `{name}`, {problem}"
            )))
        };
        if let Some(name) = name.strip_prefix('*') {
            let value = capture(name)?;
            if has_dot_segment(value) {
                // Arrived as `..%2Flogout`. A plain `/` would make it a step up.
                path.extend(encode_path_segment(value));
            } else {
                for (index, segment) in value.split('/').enumerate() {
                    if index > 0 {
                        path.push('/');
                    }
                    path.extend(encode_path_segment(segment));
                }
            }
        } else {
            path.extend(encode_path_segment(capture(name)?));
        }
        rest = after;
    }
    path.push_str(rest);
    if path.split(['?', '#']).next().is_some_and(has_dot_segment) {
        return Err(WriteError::render(format!(
            "route `{pattern}` filled from this request has a `.` or `..` segment"
        )));
    }
    // `/{*path}` can be filled with `/evil.example`. Browsers read `//` as the
    // start of another site's address.
    let extra = path.bytes().take_while(|byte| *byte == b'/').count();
    path.drain(..extra.saturating_sub(1));
    Ok(cx.request().base_path().url_owned(path))
}

/// Browsers resolve these segments, even percent-encoded.
fn has_dot_segment(path: &str) -> bool {
    path.split('/').any(|segment| matches!(segment, "." | ".."))
}
