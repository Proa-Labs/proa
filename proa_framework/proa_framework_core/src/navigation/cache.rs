// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

use http::{header, HeaderMap, HeaderValue, Method, Response, StatusCode};

use super::{document_policy, finalize_headers, VisitKind};

const CONTROL: &str = "private, max-age=15";
const CACHE: &str = "x-proa-cache";

/// Opt a group of anonymous, side-effect-free Pages into intent prefetch and
/// short-lived tab-local reuse. Change the revision whenever any content,
/// layout, language, metadata, or linked assets change. The whole response
/// must be public and invariant for a given URL and revision. Never apply to
/// an authenticated or personalized route, even behind an access check.
///
/// In Axum put `axum::Extension(cache)` on the public routes only. Mark
/// corresponding groups of ordinary links with `data-proa-pages` set to the
/// same revision and `data-proa-prefetch`. Each side requires the other.
#[derive(Clone, Copy, Debug)]
pub struct PublicLayoutCache(&'static str);

impl PublicLayoutCache {
    /// An absent or invalid revision disables reuse.
    pub fn new(revision: &'static str) -> Option<Self> {
        ((1..=128).contains(&revision.len())
            && revision
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b)))
        .then_some(Self(revision))
    }

    /// Check the route's opt-in before loading any data. An unrecognized
    /// tagged request must get a document fallback, never an ordinary GET.
    pub fn accepts(self, method: &Method, headers: &HeaderMap) -> bool {
        method == Method::GET
            && single(headers, CACHE, self.0)
            && single(headers, "x-proa-client", "layout")
            && ![
                header::COOKIE,
                header::AUTHORIZATION,
                header::PROXY_AUTHORIZATION,
                header::RANGE,
            ]
            .iter()
            .any(|name| headers.contains_key(name))
            && headers.get_all(header::CACHE_CONTROL).iter().all(|value| {
                // fetch(cache: 'no-store') can send 'no-cache' on the wire.
                value.to_str().is_ok_and(|value| {
                    value
                        .split(',')
                        .all(|part| part.trim().eq_ignore_ascii_case("no-cache"))
                })
            })
    }

    pub(crate) fn for_request(self, request: &crate::FrameworkRequestContext) -> bool {
        let headers = request.request.headers();
        request.csp_nonce.is_none()
            && request
                .request
                .method()
                .is_some_and(|method| self.accepts(method, headers))
    }

    pub(crate) fn revision(self) -> &'static str {
        self.0
    }

    pub(crate) fn permits(self, headers: &HeaderMap) -> bool {
        !headers.contains_key(header::CACHE_CONTROL)
            && !headers.contains_key(CACHE)
            && reusable(headers)
    }

    // Called after merging the complete render's decisions, before supplying
    // the default no-store for ordinary client payloads.
    pub(crate) fn apply(self, headers: &mut HeaderMap) {
        if self.permits(headers) {
            headers.insert(header::CACHE_CONTROL, HeaderValue::from_static(CONTROL));
            headers.insert(CACHE, HeaderValue::from_static(self.0));
        }
    }
}

fn single(headers: &HeaderMap, name: &str, expected: &str) -> bool {
    let mut values = headers.get_all(name).iter();
    values.next().is_some_and(|v| v == expected) && values.next().is_none()
}

fn reusable(headers: &HeaderMap) -> bool {
    !document_policy(headers)
        && ![
            "set-cookie",
            "location",
            "www-authenticate",
            "clear-site-data",
            "content-range",
            "cdn-cache-control",
            "cloudflare-cdn-cache-control",
            "vercel-cdn-cache-control",
            "surrogate-control",
            "age",
            "expires",
            "pragma",
        ]
        .iter()
        .any(|name| headers.contains_key(*name))
        && headers.get_all(header::VARY).iter().all(|value| {
            value.to_str().is_ok_and(|value| {
                value.split(',').all(|field| {
                    [
                        "accept",
                        "accept-encoding",
                        "x-proa-client",
                        "x-proa-layout",
                        "x-proa-static",
                        "x-proa-outlet",
                        CACHE,
                    ]
                    .iter()
                    .any(|name| field.trim().eq_ignore_ascii_case(name))
                })
            })
        })
}

/// Recheck the route grant and the final headers after route middleware.
/// The adapter puts the accepted [PublicLayoutCache] in the registered
/// Page's response extensions. All other layout payloads remain no-store.
/// Call this instead of [finalize_headers] in adapters supporting reuse.
pub fn finalize_response<B>(kind: VisitKind, response: &mut Response<B>) {
    let grant = response.extensions_mut().remove::<PublicLayoutCache>();
    let headers = response.headers();
    let allow = kind == VisitKind::Layout
        && response.status() == StatusCode::OK
        && grant.is_some_and(|cache| single(headers, CACHE, cache.0))
        && single(headers, "x-proa-navigation", "1")
        && single(headers, "cache-control", CONTROL)
        && reusable(headers);
    let headers = response.headers_mut();
    finalize_headers(kind, headers);
    if kind == VisitKind::Layout {
        // Targeted CDN directives stay no-store, including for opted-in
        // Pages. The browser fetch always bypasses the HTTP cache.
        if allow {
            headers.insert(header::CACHE_CONTROL, HeaderValue::from_static(CONTROL));
            headers.append(header::VARY, HeaderValue::from_static("X-Proa-Cache"));
            // Old JSON clients reject unexpected Vary fields. Only a
            // framed response requires an outlet-aware reader.
            if single(headers, "content-type", super::wire::MEDIA) {
                headers.append(header::VARY, HeaderValue::from_static("X-Proa-Outlet"));
            }
        } else {
            headers.remove(CACHE);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokens_must_be_unambiguous_and_requests_anonymous() {
        for invalid in ["", " ", "v1,v2", "v1/2", "v1\rv2", "français"] {
            assert!(PublicLayoutCache::new(invalid).is_none());
        }
        let cache = PublicLayoutCache::new("v2.en-US_1").unwrap();
        let mut headers = HeaderMap::new();
        headers.insert("x-proa-client", HeaderValue::from_static("layout"));
        headers.insert(CACHE, HeaderValue::from_static("v2.en-US_1"));
        assert!(cache.accepts(&Method::GET, &headers));
        assert!(!cache.accepts(&Method::POST, &headers));
        for name in [
            header::RANGE,
            header::PROXY_AUTHORIZATION,
            header::HeaderName::from_static("x-proa-client"),
        ] {
            let mut changed = headers.clone();
            changed.append(name, HeaderValue::from_static("layout"));
            assert!(!cache.accepts(&Method::GET, &changed));
        }
    }

    #[test]
    fn late_status_or_missing_route_grant_cannot_authorize_storage() {
        let cache = PublicLayoutCache::new("guide.1").unwrap();
        for (status, grant, allowed) in [
            (StatusCode::OK, true, true),
            (StatusCode::OK, false, false),
            (StatusCode::FOUND, true, false),
        ] {
            let mut response = Response::new(());
            super::super::mark_page(&mut response);
            cache.apply(response.headers_mut());
            if grant {
                response.extensions_mut().insert(cache);
            }
            *response.status_mut() = status;
            finalize_response(VisitKind::Layout, &mut response);
            assert_eq!(response.headers().contains_key(CACHE), allowed);
            assert_eq!(
                response.headers()[header::CACHE_CONTROL] == CONTROL,
                allowed
            );
            assert_eq!(response.headers()["cdn-cache-control"], "private, no-store");
        }
    }
}
