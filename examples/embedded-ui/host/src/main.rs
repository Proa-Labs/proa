// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

use std::{collections::BTreeMap, io, sync::Arc};

use axum::{
    extract::State,
    http::{header, StatusCode, Uri},
    response::{Html, IntoResponse, Response},
    routing::get,
    Router,
};
use include_dir::{include_dir, Dir};
use serde::Deserialize;

static UI: Dir<'_> = include_dir!("$CARGO_MANIFEST_DIR/ui");

#[derive(Deserialize)]
struct Manifest {
    routes: BTreeMap<String, Asset>,
}

#[derive(Deserialize)]
struct Asset {
    path: String,
    content_type: String,
    cache_control: String,
    #[serde(skip)]
    contents: &'static [u8],
}

fn embedded(path: &str) -> io::Result<&'static [u8]> {
    UI.get_file(path)
        .map(|file| file.contents())
        .ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::NotFound,
                format!("missing export file {path}"),
            )
        })
}

async fn asset(State(ui): State<Arc<Manifest>>, uri: Uri) -> Response {
    // Only serve published routes. Deferred imports can have query strings.
    let Some(entry) = ui.routes.get(uri.path()) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    (
        [
            (header::CONTENT_TYPE, entry.content_type.as_str()),
            (header::CACHE_CONTROL, entry.cache_control.as_str()),
        ],
        entry.contents,
    )
        .into_response()
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> io::Result<()> {
    let index = embedded("index.html")?;
    let mut manifest: Manifest = serde_json::from_slice(embedded("manifest.json")?)?;
    for entry in manifest.routes.values_mut() {
        entry.contents = embedded(&entry.path)?;
    }
    let app = Router::new()
        .route("/", get(move || async move { Html(index) }))
        .fallback(get(asset))
        .with_state(Arc::new(manifest));
    let port = std::env::var("COUNTER_PORT").unwrap_or_else(|_| "5563".into());
    let listener = tokio::net::TcpListener::bind(format!("127.0.0.1:{port}")).await?;
    println!("Open http://{}/", listener.local_addr()?);
    axum::serve(listener, app).await
}
