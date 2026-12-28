// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

//! Layout navigation shared by server adapters.
//!
//! A browser can suggest a representation and an existing shell. An adapter
//! must match a registered Page and run its usual access checks before
//! rendering. Recheck the final headers after route middleware has run.

use std::{future::Future, sync::Arc};

use http::{header, HeaderMap, HeaderValue, Response, StatusCode};
use proa_core::{
    DataLoader, RenderOutcome, RequestContext, StaticRaw, WebContext, WebRender, WebRenderSync,
    WriteError,
};
use proa_macros::html_sync;

use crate::response::set_downstream_cache_policy;

mod cache;
pub(crate) mod wire;
pub use cache::{finalize_response, PublicLayoutCache};

/// How a request wants its Page rendered, independent of route eligibility.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VisitKind {
    /// Normal browser request, including a non-text client header.
    Document,
    /// Legacy JSON client response with the linked scripts in its HTML.
    Client,
    /// Layout response with an independently validated module plan.
    Layout,
}

impl VisitKind {
    /// Preserve legacy clients, which may send any text value, including
    /// an empty one. Only the exact `layout` token enables layout behavior.
    pub fn from_headers(headers: &HeaderMap) -> Self {
        match headers
            .get("x-proa-client")
            .and_then(|value| value.to_str().ok())
        {
            Some("layout") => Self::Layout,
            Some(_) => Self::Client,
            None => Self::Document,
        }
    }

    /// Both JSON representations use the client response finalizer.
    pub fn is_client(self) -> bool {
        self != Self::Document
    }
}

/// Whether this request asks for the layout-navigation representation.
/// This header is a rendering hint only. Always run the same access checks.
pub fn is_layout_navigation(request: &RequestContext) -> bool {
    VisitKind::from_headers(request.headers()) == VisitKind::Layout
}

/// Whether a layout visit already has the contents of `data-proa-static={key}`.
/// A large, fixed menu can send only its wrapper for such a request. Give
/// different menu contents different keys and keep request-specific data
/// outside. This is a client hint and must never grant access.
pub fn retains_layout_content(request: &RequestContext, key: &str) -> bool {
    !key.is_empty()
        && is_layout_navigation(request)
        && request
            .headers()
            .get("x-proa-static")
            .and_then(|h| h.to_str().ok())
            .is_some_and(|keys| keys.split(',').any(|item| item.trim() == key))
}

/// Check the document and outer layout registration before loading data.
/// Older callers omit the key. A present but malformed value fails closed.
pub fn matches_shell(headers: &HeaderMap, document: usize, outer: usize) -> bool {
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

/// Tell the browser to request an ordinary document without running a
/// handler for an incompatible shell or a route outside the Page router.
pub fn document_visit<B: Default>() -> Response<B> {
    let mut response = Response::default();
    *response.status_mut() = StatusCode::NOT_ACCEPTABLE;
    let headers = response.headers_mut();
    headers.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, no-store"),
    );
    headers.insert(
        header::VARY,
        HeaderValue::from_static("X-Proa-Client, X-Proa-Layout"),
    );
    response
}

/// Answer a path probe using the result of the adapter's route match.
/// The probe must never execute the destination handler.
pub fn probe_response<B: Default>(is_page: bool) -> Response<B> {
    let mut response = Response::default();
    *response.status_mut() = StatusCode::NO_CONTENT;
    let headers = response.headers_mut();
    if is_page {
        headers.insert("x-proa-navigation", HeaderValue::from_static("1"));
    }
    set_downstream_cache_policy(headers, "private, no-store");
    headers.insert(header::VARY, HeaderValue::from_static("X-Proa-Path"));
    response
}

/// A fetch cannot install a document's per-Page browser policies.
pub fn document_policy(headers: &HeaderMap) -> bool {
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

/// Mark an eligible Page after rendering. The adapter must also call
/// [finalize_headers] once route-specific middleware has finished.
pub fn mark_page<B>(response: &mut Response<B>) {
    if response.status() == StatusCode::OK && !document_policy(response.headers()) {
        response
            .headers_mut()
            .insert("x-proa-navigation", HeaderValue::from_static("1"));
    }
}

/// Call once per response after route middleware. Server-Timing reaches the
/// initial module even while the document is streaming. The browser requires
/// an affirmative signal on both sides of every transition.
pub fn finalize_headers(kind: VisitKind, headers: &mut HeaderMap) {
    if headers.contains_key("x-proa-navigation") {
        if document_policy(headers) {
            headers.remove("x-proa-navigation");
        } else if kind != VisitKind::Layout {
            headers.append("server-timing", HeaderValue::from_static("proa-layout"));
        }
    }
    if kind == VisitKind::Layout {
        set_downstream_cache_policy(headers, "private, no-store");
        headers.append(
            header::VARY,
            HeaderValue::from_static("X-Proa-Layout, X-Proa-Static"),
        );
    }
}

/// Browser module before adapter-specific compression and stream marker injection.
pub const BROWSER_SOURCE: &str = include_str!("navigation.js");

/// Assemble the browser module from [BROWSER_SOURCE] or its minified form.
/// Fingerprint the returned bytes and serve them beside the `visit` endpoint.
pub fn browser_module(body: &str) -> String {
    let tag = serde_json::to_string(proa_stream::inline_runtime_tag())
        .expect("a static script tag is JSON serializable");
    format!("const streamRuntimeTag = {tag};\n{body}")
}

/// Surround one child with the paired markers recognized by the browser.
pub fn outlet<L: DataLoader>(key: usize, child: impl WebRender<L>) -> impl WebRender<L> {
    Boundary { key, child }
}

struct Boundary<C> {
    key: usize,
    child: C,
}

impl<L: DataLoader, C: WebRender<L>> WebRender<L> for Boundary<C> {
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

/// Append the navigation module after the outermost layout. The path is
/// relative to the site's mount and is supplied by the publishing adapter.
pub fn with_runtime<L: DataLoader>(
    document: usize,
    path: impl AsRef<str>,
    child: impl WebRender<L>,
) -> impl WebRender<L> {
    WithRuntime {
        document,
        path,
        child,
    }
}

struct WithRuntime<C, P> {
    document: usize,
    path: P,
    child: C,
}

impl<L: DataLoader, C: WebRender<L>, P: AsRef<str>> WebRender<L> for WithRuntime<C, P> {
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
                        src={cx.url(self.path.as_ref())}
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_exact_layout_requests_can_retain_static_content() {
        for (value, expected) in [
            (None, VisitKind::Document),
            (Some(&b"\xff"[..]), VisitKind::Document),
            (Some(b""), VisitKind::Client),
            (Some(b"true"), VisitKind::Client),
            (Some(b"docs-article"), VisitKind::Client),
            (Some(b"Layout"), VisitKind::Client),
            (Some(b"layout"), VisitKind::Layout),
        ] {
            let mut request = RequestContext::default();
            let headers = request.headers_mut();
            if let Some(value) = value {
                headers.insert("x-proa-client", HeaderValue::from_bytes(value).unwrap());
            }
            headers.insert(
                "x-proa-static",
                HeaderValue::from_static("first, /docs , last"),
            );
            assert_eq!(VisitKind::from_headers(headers), expected);
            assert_eq!(
                is_layout_navigation(&request),
                expected == VisitKind::Layout
            );
            assert_eq!(
                retains_layout_content(&request, "/docs"),
                expected == VisitKind::Layout
            );
            assert!(!retains_layout_content(&request, "docs"));
            assert!(!retains_layout_content(&request, ""));
        }
    }

    #[test]
    fn missing_shell_is_compatible_but_mismatches_fail_before_rendering() {
        let mut headers = HeaderMap::new();
        assert!(matches_shell(&headers, 4, 9));
        for value in ["4.9", "3.9", "4.8", "4.9.5", "4", ".", "4.-1"] {
            headers.insert("x-proa-layout", HeaderValue::from_static(value));
            assert_eq!(matches_shell(&headers, 4, 9), value == "4.9");
        }
        headers.insert("x-proa-layout", HeaderValue::from_bytes(b"\xff").unwrap());
        assert!(!matches_shell(&headers, 4, 9));
        let response = document_visit::<()>();
        assert_eq!(response.status(), StatusCode::NOT_ACCEPTABLE);
        assert_eq!(
            response.headers()[header::CACHE_CONTROL],
            "private, no-store"
        );
        assert_eq!(
            response.headers()[header::VARY],
            "X-Proa-Client, X-Proa-Layout"
        );
        assert!(!response.headers().contains_key("x-proa-navigation"));
    }

    #[test]
    fn probe_and_page_responses_have_different_cache_keys() {
        for page in [true, false] {
            let probe = probe_response::<()>(page);
            assert_eq!(probe.status(), StatusCode::NO_CONTENT);
            assert_eq!(probe.headers().contains_key("x-proa-navigation"), page);
            assert_eq!(probe.headers()[header::VARY], "X-Proa-Path");
            assert_eq!(probe.headers()[header::CACHE_CONTROL], "private, no-store");
        }
        let mut response = Response::new(());
        mark_page(&mut response);
        let headers = response.headers_mut();
        headers.insert(header::VARY, HeaderValue::from_static("X-Proa-Client"));
        headers.insert(header::AGE, HeaderValue::from_static("300"));
        headers.insert("surrogate-control", HeaderValue::from_static("max-age=600"));
        headers.insert("cdn-cache-control", HeaderValue::from_static("public"));
        finalize_headers(VisitKind::Layout, headers);
        assert_eq!(headers["x-proa-navigation"], "1");
        assert_eq!(headers[header::CACHE_CONTROL], "private, no-store");
        assert_eq!(headers["cdn-cache-control"], "private, no-store");
        assert!(!headers.contains_key(header::AGE));
        assert!(!headers.contains_key("surrogate-control"));
        assert!(!headers.contains_key("server-timing"));
        let mut vary = headers.get_all(header::VARY).iter();
        assert_eq!(vary.next().unwrap(), "X-Proa-Client");
        assert_eq!(vary.next().unwrap(), "X-Proa-Layout, X-Proa-Static");
        assert!(vary.next().is_none());
    }

    #[test]
    fn a_legacy_client_keeps_its_own_cache_policy_and_vary_fields() {
        let mut response = Response::new(());
        mark_page(&mut response);
        let headers = response.headers_mut();
        headers.insert(header::VARY, HeaderValue::from_static("X-Proa-Client"));
        headers.insert(
            header::CACHE_CONTROL,
            HeaderValue::from_static("private, no-cache"),
        );
        headers.insert("server-timing", HeaderValue::from_static("read;dur=1"));
        finalize_headers(VisitKind::Client, headers);
        assert_eq!(headers[header::CACHE_CONTROL], "private, no-cache");
        assert_eq!(headers.get_all(header::VARY).iter().count(), 1);
        assert_eq!(headers[header::VARY], "X-Proa-Client");
        let mut timing = headers.get_all("server-timing").iter();
        assert_eq!(timing.next().unwrap(), "read;dur=1");
        assert_eq!(timing.next().unwrap(), "proa-layout");
    }

    #[test]
    fn a_policy_added_after_rendering_revokes_navigation() {
        for kind in [VisitKind::Document, VisitKind::Layout] {
            for name in [
                "content-security-policy",
                "content-security-policy-report-only",
                "permissions-policy",
                "cross-origin-opener-policy",
                "cross-origin-opener-policy-report-only",
                "cross-origin-embedder-policy",
                "cross-origin-embedder-policy-report-only",
                "referrer-policy",
                "refresh",
                "content-disposition",
            ] {
                let mut response = Response::new(());
                response.headers_mut().insert(
                    header::REFERRER_POLICY,
                    HeaderValue::from_static("strict-origin-when-cross-origin"),
                );
                mark_page(&mut response);
                let headers = response.headers_mut();
                assert!(headers.contains_key("x-proa-navigation"));
                headers.append(name, HeaderValue::from_static("changed"));
                finalize_headers(kind, headers);
                assert!(!headers.contains_key("x-proa-navigation"), "{name}");
                assert!(!headers.contains_key("server-timing"), "{name}");
            }
        }
        for status in [StatusCode::OK, StatusCode::FOUND, StatusCode::NOT_FOUND] {
            let mut response = Response::new(());
            *response.status_mut() = status;
            mark_page(&mut response);
            finalize_headers(VisitKind::Document, response.headers_mut());
            assert_eq!(
                response.headers().contains_key("server-timing"),
                status == StatusCode::OK
            );
        }
    }
}
