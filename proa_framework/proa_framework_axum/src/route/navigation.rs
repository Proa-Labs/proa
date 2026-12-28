// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

//! The browser side of PageRoutes. These boundaries describe where an
//! authorized response may be applied. They never grant access to a Page.

use std::future::Future;
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Arc, LazyLock,
};

use axum::{
    extract::{MatchedPath, Request},
    http::{header, HeaderMap, HeaderValue, StatusCode},
    middleware::{from_fn, Next},
    response::{IntoResponse, Response},
    routing::get,
    Router,
};
use proa_core::{
    DataLoader, RenderOutcome, StaticRaw, WebContext, WebRender, WebRenderSync, WriteError,
};
use proa_macros::html_sync;
use tower::ServiceExt;

use super::pages::Outlet;

#[derive(Clone, Copy)]
pub(super) struct Disabled;

/// Whether a layout visit already has the contents of `data-proa-static={key}`.
/// A large, fixed menu can send only its wrapper for such a request. Give
/// different menu contents different keys and keep request-specific data
/// outside. This is a client hint and must never grant access.
pub fn retains_layout_content(request: &proa_core::RequestContext, key: &str) -> bool {
    !key.is_empty()
        && proa_framework_core::is_layout_navigation(request)
        && request
            .headers()
            .get("x-proa-static")
            .and_then(|h| h.to_str().ok())
            .is_some_and(|keys| keys.split(',').any(|item| item.trim() == key))
}

pub(super) fn requested(headers: &HeaderMap) -> bool {
    headers.get("x-proa-client").is_some_and(|h| h == "layout")
}

pub(super) fn matches_shell(headers: &HeaderMap, document: usize, outer: usize) -> bool {
    let Some(value) = headers.get("x-proa-layout") else {
        return true;
    };
    value
        .to_str()
        .ok()
        .and_then(|value| value.split_once('.'))
        .is_some_and(|(doc, layout)| {
            doc.parse::<usize>() == Ok(document) && layout.parse::<usize>() == Ok(outer)
        })
}

pub(super) fn document_visit() -> Response {
    (
        StatusCode::NOT_ACCEPTABLE,
        [
            (header::CACHE_CONTROL, "private, no-store"),
            (header::VARY, "X-Proa-Client, X-Proa-Layout"),
        ],
    )
        .into_response()
}

// A fetch cannot install a document's per-Page browser policies.
pub(super) fn document_policy(headers: &HeaderMap) -> bool {
    [
        "content-security-policy",
        "content-security-policy-report-only",
        "permissions-policy",
        "cross-origin-opener-policy",
        "cross-origin-opener-policy-report-only",
        "cross-origin-embedder-policy",
        "cross-origin-embedder-policy-report-only",
        "refresh",
        "content-disposition",
    ]
    .iter()
    .any(|name| headers.contains_key(*name))
        || headers
            .get_all(header::REFERRER_POLICY)
            .iter()
            .any(|value| value != "strict-origin-when-cross-origin")
}

/// Clones and mounts of the same router share a registration. Two uses of
/// the same Rust constructor may capture different state, so type names are
/// insufficient. The browser also verifies the rendered shell at each level.
pub(super) fn registration() -> usize {
    static NEXT: AtomicUsize = AtomicUsize::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

// Build and fingerprint the asset once. The client can recognize the exact
// inline loader emitted by this build without maintaining a second JS copy.
static MODULE: LazyLock<String> = LazyLock::new(|| module(crate::rsjs_assets::minify()));

fn module(minify: bool) -> String {
    let tag = serde_json::to_string(proa_stream::inline_runtime_tag())
        .expect("a static script tag is JSON serializable");
    // Treat the marker as data even when compressing the module. The client
    // compares it byte for byte with the inline script in a streamed page.
    let source = include_str!("navigation.js");
    let compact = minify.then(|| {
        crate::rsjs_assets::minify_module(source).expect("built-in navigation module must parse")
    });
    let body = compact.as_deref().unwrap_or(source);
    format!("const streamRuntimeTag = {tag};\n{body}")
}

#[test]
fn navigation_builds_with_and_without_compression() {
    for minify in [false, true] {
        let source = module(minify);
        let (declaration, body) = source.split_once('\n').unwrap();
        let tag = declaration
            .strip_prefix("const streamRuntimeTag = ")
            .unwrap()
            .strip_suffix(';')
            .unwrap();
        assert_eq!(
            serde_json::from_str::<String>(tag).unwrap(),
            proa_stream::inline_runtime_tag()
        );
        let original = include_str!("navigation.js");
        if minify {
            assert!(body.len() < original.len());
            assert!(body.contains("streamRuntimeTag"));
        } else {
            assert_eq!(body, original);
        }
    }
}

static PATH: LazyLock<String> = LazyLock::new(|| {
    let digest = proa_assets::sha256(MODULE.as_bytes());
    format!("/_proa/navigation.{}.js", &digest[..16])
});

// Axum composes route patterns when nesting and merging. Keep a marker
// alongside each Page so the same matcher can classify a layout request
// before it runs an unrelated GET handler. The marker serves no content.
const MARKER: &str = "/.proa-layout";
const WILDCARD: &str = "/.proa-layout-catchall";

pub(super) fn register<S: Clone + Send + Sync + 'static>(
    router: Router<S>,
    path: &str,
) -> Router<S> {
    let marker = if let Some((parent, _)) = path.rsplit_once("/{*") {
        // Axum requires the catch-all to be last. Put its marker alongside it.
        format!("{parent}{WILDCARD}")
    } else if path == "/" {
        MARKER.into()
    } else {
        format!("{path}{MARKER}")
    };
    router.route(&marker, get(|| async { StatusCode::NOT_FOUND }))
}

// This layer deliberately does not call the next service, including for
// catch-all routes and fallbacks. Only Axum's pattern match is needed.
async fn pattern(request: Request, _: Next) -> Response {
    let mut response = StatusCode::NO_CONTENT.into_response();
    if let Some(path) = request.extensions().get::<MatchedPath>() {
        response.extensions_mut().insert(path.clone());
    }
    response
}

fn marker(mut path: &str, mut matched: &str) -> Option<(String, String)> {
    if path == "/" {
        path = "";
        matched = "";
    }
    let suffix = if let Some((parent, _)) = matched.rsplit_once("/{*") {
        path = &path[..path.match_indices('/').nth(parent.matches('/').count())?.0];
        matched = parent;
        WILDCARD
    } else {
        MARKER
    };
    Some((format!("{path}{suffix}"), format!("{matched}{suffix}")))
}

async fn matched_path(routes: Router, path: &str) -> Option<MatchedPath> {
    let request = Request::get(path).body(axum::body::Body::empty()).ok()?;
    routes
        .oneshot(request)
        .await
        .expect("infallible Axum router")
        .extensions_mut()
        .remove::<MatchedPath>()
}

async fn is_page(routes: Router, path: &str) -> bool {
    if !path.starts_with('/') || path.contains(['?', '#']) {
        return false;
    }
    let Some(matched) = matched_path(routes.clone(), path).await else {
        return false;
    };
    let Some((probe, expected)) = marker(path, matched.as_str()) else {
        return false;
    };
    matched_path(routes, &probe)
        .await
        .is_some_and(|pattern| pattern.as_str() == expected)
}

// Ask a framework endpoint about a path, without dispatching the
// destination. A same-origin link can lead to another app, a download,
// or a handler registered after this middleware. Never probe those by GET.
async fn supports_visit(routes: Router, headers: HeaderMap) -> Response {
    let mut response = StatusCode::NO_CONTENT.into_response();
    let path = headers.get("x-proa-path").and_then(|h| h.to_str().ok());
    if let Some(path) = path {
        if is_page(routes, path).await {
            response
                .headers_mut()
                .insert("x-proa-navigation", HeaderValue::from_static("1"));
        }
    }
    super::page_cache::downstream_policy(response.headers_mut(), "private, no-store");
    response
        .headers_mut()
        .insert(header::VARY, HeaderValue::from_static("X-Proa-Path"));
    response
}

pub(super) fn install(router: Router) -> Router {
    let routes = router.clone().layer(from_fn(pattern));
    let matcher = routes.clone();
    router
        .layer(from_fn(move |request: Request, next: Next| {
            let routes = routes.clone();
            async move {
                let visit = requested(request.headers());
                if visit && !is_page(routes, request.uri().path()).await {
                    return document_visit();
                }
                let mut response = next.run(request).await;
                let headers = response.headers_mut();
                // Route-specific middleware can supply a policy *after*
                // rendering. Server-Timing is visible to the initial module
                // even when the body is already streaming. Require an
                // affirmative signal on both sides of every transition.
                if headers.contains_key("x-proa-navigation") {
                    if document_policy(headers) {
                        headers.remove("x-proa-navigation");
                    } else if !visit {
                        headers.append("server-timing", HeaderValue::from_static("proa-layout"));
                    }
                }
                if visit {
                    super::page_cache::downstream_policy(headers, "private, no-store");
                    headers.append(
                        header::VARY,
                        HeaderValue::from_static("X-Proa-Layout, X-Proa-Static"),
                    );
                }
                response
            }
        }))
        .route(
            &PATH,
            get(|| async {
                (
                    [
                        (header::CONTENT_TYPE, "text/javascript; charset=utf-8"),
                        (header::CACHE_CONTROL, "public, max-age=31536000, immutable"),
                        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
                    ],
                    MODULE.as_str(),
                )
            }),
        )
        .route(
            "/_proa/visit",
            get(move |headers: HeaderMap| supports_visit(matcher, headers)),
        )
}

pub(super) fn outlet<L: DataLoader + 'static>(key: usize, child: Outlet<L>) -> Outlet<L> {
    Outlet::new(Boundary { key, child })
}

struct Boundary<L: DataLoader> {
    key: usize,
    child: Outlet<L>,
}

impl<L: DataLoader> WebRender<L> for Boundary<L> {
    fn render(
        self,
        cx: &mut WebContext<L>,
    ) -> RenderOutcome<impl Future<Output = Result<(), WriteError>>> {
        // Comments preserve direct-child selectors and work around table
        // rows, text, or several siblings without introducing an element.
        RenderOutcome::pending(async move {
            WebRenderSync::render(
                html_sync! {
                    {StaticRaw("<!--proa:outlet:")}
                    {self.key}
                    {StaticRaw("-->")}
                },
                cx,
            )?;
            self.child.render(cx).resolve().await?;
            WebRenderSync::render(StaticRaw("<!--/proa:outlet-->"), cx)
        })
    }
}

pub(super) fn with_runtime<L: DataLoader + 'static>(
    document: usize,
    child: Outlet<L>,
) -> Outlet<L> {
    Outlet::new(WithRuntime { document, child })
}

struct WithRuntime<L: DataLoader> {
    document: usize,
    child: Outlet<L>,
}

impl<L: DataLoader> WebRender<L> for WithRuntime<L> {
    fn render(
        self,
        cx: &mut WebContext<L>,
    ) -> RenderOutcome<impl Future<Output = Result<(), WriteError>>> {
        RenderOutcome::pending(async move {
            self.child.render(cx).resolve().await?;
            if document_policy(cx.response().headers()) {
                return Ok(());
            }
            let nonce = cx.csp_nonce_cloned();
            let runtime = cx
                .request()
                .framework_assets()
                .and_then(|files| files.get(rsjs::manifest::RUNTIME_PATH))
                .map(|file| Arc::clone(&file.path));
            WebRenderSync::render(
                html_sync! {
                    <script
                        type="module"
                        src={cx.url(&PATH)}
                        nonce={nonce.as_ref().map(|value| value.as_str())}
                        data-proa-navigation={self.document}
                        data-proa-runtime={runtime.as_deref()}
                    ></script>
                },
                cx,
            )
        })
    }
}
