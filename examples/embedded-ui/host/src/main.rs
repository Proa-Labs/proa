// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

use axum::{
    http::{header, StatusCode, Uri},
    response::{Html, IntoResponse, Response},
    routing::get,
    Router,
};
use include_dir::{include_dir, Dir};

static INDEX: &str = include_str!("../ui/index.html");
static MODULES: Dir<'_> = include_dir!("$CARGO_MANIFEST_DIR/ui/_proa/immutable/rsjs");

async fn module(uri: Uri) -> Response {
    // Deferred imports can have a query string. Only the path identifies the file.
    let Some(file) = uri
        .path()
        .strip_prefix("/_proa/immutable/rsjs/")
        .and_then(|name| MODULES.get_file(name))
    else {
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
    let app = Router::new()
        .route("/", get(|| async { Html(INDEX) }))
        .route("/_proa/immutable/rsjs/{*path}", get(module));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:5563").await?;
    println!("Open http://{}/", listener.local_addr()?);
    axum::serve(listener, app).await
}
