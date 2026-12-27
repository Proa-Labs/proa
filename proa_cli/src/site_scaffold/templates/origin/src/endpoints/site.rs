// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

use std::sync::Arc;

use axum::{
    extract::{Path, State},
    http::{header, HeaderMap, HeaderName, StatusCode},
    response::IntoResponse,
};
use proa::axum::explicit_markdown;

use crate::{
    app::AppState,
    components::{AtlasMd, AtlasPage},
    model, request_host,
};

/// A failed lookup, answered with a bare status code.
type Failure = (StatusCode, [(HeaderName, &'static str); 1]);

/// A failure describes one request at one moment, so no cache may store it.
fn failure(status: StatusCode) -> Failure {
    (status, [(header::CACHE_CONTROL, "no-store")])
}

/// The overlay advertises `GET /site/<host>.md`; serve exactly that.
pub async fn markdown(
    State(state): State<AppState>,
    Path(file): Path<String>,
    headers: HeaderMap,
) -> Result<impl IntoResponse, Failure> {
    let host = file
        .strip_suffix(".md")
        .ok_or_else(|| failure(StatusCode::NOT_FOUND))?;
    let page = AtlasPage::resolve(Some(host));
    let (dossier, upstream_down) = match state.loader.cached_dossier(&page.query).await {
        Ok(dossier) => (Some(Arc::new(dossier)), false),
        Err(error) => (None, !error.is_query_problem()),
    };
    if dossier.is_none() && model::site_for(host).is_none() {
        // A name that does not resolve is 404; an unreachable upstream is
        // 503, so agents can tell "does not exist" from "try again".
        return Err(failure(if upstream_down {
            StatusCode::SERVICE_UNAVAILABLE
        } else {
            StatusCode::NOT_FOUND
        }));
    }
    explicit_markdown(AtlasMd {
        query: page.query,
        host: request_host(&headers),
        dossier,
    })
    .map_err(|_| failure(StatusCode::INTERNAL_SERVER_ERROR))
}
