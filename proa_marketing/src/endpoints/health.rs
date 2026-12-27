// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

use axum::http::{header, HeaderMap, HeaderValue};
use std::sync::OnceLock;

const REVISION_HEADER: &str = "x-proa-revision";

/// Check whether the site process is healthy.
///
/// Returns plain text when the HTTP process can respond. No credentials are required.
#[utoipa::path(get, path = "/healthz", operation_id = "getHealth",
    responses((status = 200, description = "Healthy process.", body = String, content_type = "text/plain")))]
pub async fn healthz() -> impl axum::response::IntoResponse {
    ([(header::CONTENT_TYPE, "text/plain; charset=utf-8")], "ok")
}

pub async fn readyz() -> impl axum::response::IntoResponse {
    let mut headers = HeaderMap::new();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("text/plain; charset=utf-8"),
    );
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    if let Some(revision) = build_revision() {
        headers.insert(REVISION_HEADER, HeaderValue::from_static(revision));
    }
    (headers, "ready")
}

/// The ready check and long-lived docs readers identify the same deployment.
pub(crate) fn build_revision() -> Option<&'static str> {
    static REVISION: OnceLock<Option<String>> = OnceLock::new();
    REVISION
        .get_or_init(|| {
            std::env::var("PROA_BUILD_REVISION")
                .ok()
                .filter(|revision| !revision.is_empty())
                .or_else(|| std::env::var("RAILWAY_GIT_COMMIT_SHA").ok())
                .filter(|revision| {
                    matches!(revision.len(), 40 | 64)
                        && revision.bytes().all(|byte| byte.is_ascii_hexdigit())
                })
        })
        .as_deref()
}
