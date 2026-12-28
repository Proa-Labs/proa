// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

//! Axum routing, registration and asset publication for layout visits.
//! The request and response contract lives in proa_framework_core.

use std::sync::{
    atomic::{AtomicUsize, Ordering},
    LazyLock,
};

use axum::{
    extract::{MatchedPath, Request},
    http::{header, HeaderMap, StatusCode},
    middleware::{from_fn, Next},
    response::{IntoResponse, Response},
    routing::get,
    Router,
};
use proa_framework_core::{navigation as visit, VisitKind};
use tower::ServiceExt;

#[derive(Clone, Copy)]
pub(super) struct Disabled;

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
    // Minify code only. The stream marker must match the emitted inline
    // script byte for byte, including when the adapter compresses the JS.
    let source = visit::BROWSER_SOURCE;
    let compact = minify.then(|| {
        crate::rsjs_assets::minify_module(source).expect("built-in navigation module must parse")
    });
    visit::browser_module(compact.as_deref().unwrap_or(source))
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
        let original = visit::BROWSER_SOURCE;
        if minify {
            assert!(body.len() < original.len());
            assert!(body.contains("streamRuntimeTag"));
        } else {
            assert_eq!(body, original);
        }
    }
}

pub(super) static PATH: LazyLock<String> = LazyLock::new(|| {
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
    let supported = match headers.get("x-proa-path").and_then(|h| h.to_str().ok()) {
        Some(path) => is_page(routes, path).await,
        None => false,
    };
    visit::probe_response(supported)
}

pub(super) fn install(router: Router) -> Router {
    let routes = router.clone().layer(from_fn(pattern));
    let matcher = routes.clone();
    router
        .layer(from_fn(move |request: Request, next: Next| {
            let routes = routes.clone();
            async move {
                let kind = VisitKind::from_headers(request.headers());
                if kind == VisitKind::Layout && !is_page(routes, request.uri().path()).await {
                    return visit::document_visit();
                }
                let mut response = next.run(request).await;
                visit::finalize_headers(kind, response.headers_mut());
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
