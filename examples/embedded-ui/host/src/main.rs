// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

use axum::{
    http::{header, StatusCode, Uri},
    response::{Html, IntoResponse, Response},
    routing::get,
    Router,
};
use include_dir::{include_dir, Dir};

static UI: Dir<'_> = include_dir!("$CARGO_MANIFEST_DIR/ui");

async fn module(uri: Uri) -> Response {
    // Deferred imports can have a query string. Only the path identifies the file.
    let Some(file) = UI.get_file(uri.path().trim_start_matches('/')) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    (
        [
            (header::CONTENT_TYPE, "text/javascript; charset=utf-8"),
            (header::CACHE_CONTROL, "public, max-age=31536000, immutable"),
        ],
        file.contents(),
    )
        .into_response()
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> std::io::Result<()> {
    let index = UI
        .get_file("index.html")
        .ok_or_else(|| std::io::Error::other("missing exported index.html"))?
        .contents();
    let app = Router::new()
        .route("/", get(move || async move { Html(index) }))
        .route("/_proa/immutable/rsjs/{*path}", get(module));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:5563").await?;
    println!("Open http://{}/", listener.local_addr()?);
    axum::serve(listener, app).await
}
