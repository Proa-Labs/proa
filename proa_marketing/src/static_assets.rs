// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

use std::{env, path::PathBuf, sync::LazyLock};

use anyhow::Context;
use axum::{
    extract::Path,
    http::{
        header::{CACHE_CONTROL, CONTENT_TYPE},
        HeaderValue, StatusCode,
    },
    response::{IntoResponse, Redirect, Response},
    Router,
};
use proa_assets::build::OutputStore;
use proa_core::{BasePath, RequestContext};
use proa_framework_axum::{PublicAssets, RsjsAssets};
use tower_http::set_header::SetResponseHeaderLayer;

static ASSETS: LazyLock<anyhow::Result<PublicAssets>> = LazyLock::new(|| {
    let base_path = BasePath::default();
    // The CLI names the catalog it published, and a release build carries one
    // beside the executable. The site holds one fixed generation either way.
    if let Some(assets) =
        PublicAssets::from_env(&base_path).context("load marketing public assets")?
    {
        return Ok(assets.current());
    }
    // Workspace-root invocations and plain Cargo tests can start without a
    // CLI-published catalog. Publish from the same files the app serves.
    let target = env::var_os("CARGO_TARGET_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../target"));
    let directory = target.join("marketing-public-assets");
    OutputStore::open(&directory)?
        .publish(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("public"))
        .context("publish marketing public assets")?;
    PublicAssets::load(&directory, &base_path)
        .with_context(|| format!("load marketing public assets from {}", directory.display()))
});

// Resolve the linked asset graph once for this generation. Both the HTML
// renderer and the HTTP router must use precisely the same publication.
static RSJS: LazyLock<anyhow::Result<RsjsAssets>> =
    LazyLock::new(|| RsjsAssets::load(Some(public()?)).context("load marketing RSJS assets"));

pub(super) fn load() -> anyhow::Result<&'static RsjsAssets> {
    RSJS.as_ref().map_err(|error| anyhow::anyhow!("{error:#}"))
}

pub(super) fn rsjs() -> &'static RsjsAssets {
    load().expect("the marketing RSJS asset catalog must be available")
}

fn public() -> anyhow::Result<&'static PublicAssets> {
    ASSETS
        .as_ref()
        .map_err(|error| anyhow::anyhow!("{error:#}"))
}

pub(super) fn get() -> &'static PublicAssets {
    public().expect("the marketing public asset catalog must be available")
}

pub(super) fn router() -> Router {
    // Preserve the catalog's cache lifetime while asking intermediaries to
    // keep the same byte offsets as the uncompressed origin response.
    get()
        .router()
        .merge(rsjs().router())
        .layer(SetResponseHeaderLayer::appending(
            CACHE_CONTROL,
            |response: &Response| {
                response
                    .headers()
                    .get(CONTENT_TYPE)
                    .filter(|mime| mime.as_bytes().starts_with(b"video/"))
                    .map(|_| HeaderValue::from_static("no-transform"))
            },
        ))
}

pub(super) fn request() -> RequestContext {
    let mut request = RequestContext::new();
    request.set_public_asset_urls(Some(get().render_urls()));
    request
}

pub(super) async fn legacy_url(Path(path): Path<String>) -> Response {
    // Keep the original article links working. Both MP4s moved to fresh CDN
    // paths because the previous immutable URLs cached compressed responses.
    let logical = match path.as_str() {
        "blog/proa-0-5/quickstart.mp4" => "blog/proa-0-5/videos/quickstart.mp4",
        "blog/proa-0-5/page-metadata.mp4" => "blog/proa-0-5/videos/page-metadata.mp4",
        other => other,
    };
    let Some(url) = get().url(logical) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    ([(CACHE_CONTROL, "no-cache")], Redirect::temporary(url)).into_response()
}
