// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

mod api;
pub mod app;
pub mod components;
pub mod endpoints;
pub mod loader;
pub mod model;

mod __proa_fonts_generated {
    include!(concat!(env!("OUT_DIR"), "/proa_fonts.rs"));
}

use std::sync::{Arc, Mutex};

use axum::{
    http::{header, HeaderMap},
    Router,
};
use proa::{
    axum::{BasePath, FrameworkBuildError},
    DataResolver,
};

use api::RipeClient;
use app::{document::RootDocument, AppState};
use components::AtlasPage;
use loader::AtlasLoader;

pub use components::markdown_string;

/// Render the atlas document for one lookup through the given loader, exactly
/// as the `/` route serves it.
pub async fn render_atlas_page<L>(raw_query: Option<&str>, loader: Arc<L>) -> String
where
    L: proa::DataLoader + Send + Sync + 'static,
{
    render_atlas_page_with_base_path(raw_query, loader, BasePath::default()).await
}

/// Render with the same public mount and managed head used by the HTTP application.
// proa-perf-ok(scope): buffered document helper collects published pages into one owned response.
pub async fn render_atlas_page_with_base_path<L>(
    raw_query: Option<&str>,
    loader: Arc<L>,
    base_path: BasePath,
) -> String
where
    L: proa::DataLoader + Send + Sync + 'static,
{
    let resolver = DataResolver::request_scope(loader);
    let mut cx = proa::WebContext::with_loader(resolver);
    cx.request_mut().set_base_path(base_path);
    let published = Arc::new(Mutex::new(Vec::new()));
    let prefix = published.clone();
    cx.configure_head(
        proa::HeadConfig::default(),
        Arc::new(move |_, chunks| {
            let mut bytes = prefix.lock().unwrap();
            for chunk in chunks {
                bytes.extend_from_slice(&chunk);
            }
            Ok(())
        }),
    )
    .expect("configure managed document");
    proa::render_child(&mut cx, RootDocument(AtlasPage::resolve(raw_query)))
        .await
        .expect("render the atlas document");
    cx.require_managed_head()
        .unwrap()
        .final_check()
        .expect("complete managed document");
    let mut bytes = std::mem::take(&mut *published.lock().unwrap());
    bytes.extend_from_slice(cx.into_output().into_string().as_bytes());
    String::from_utf8(bytes).expect("UTF-8 document")
}

/// The request's Host header, for rendering copyable absolute URLs.
fn request_host(headers: &HeaderMap) -> Option<String> {
    headers
        .get(header::HOST)
        .and_then(|value| value.to_str().ok())
        .map(str::to_string)
}

pub fn app() -> Router {
    app_with_base_path(BasePath::default())
}

pub fn app_with_base_path(base_path: BasePath) -> Router {
    try_app_with_base_path(base_path).expect("build the ORIGIN router")
}

pub fn try_app_with_base_path(base_path: BasePath) -> Result<Router, FrameworkBuildError> {
    // Measure one full document render from canned data (pure CPU) so the
    // receipt can report this server's own share of a lookup separately from
    // upstream latency. Inside that render the receipt itself reads the
    // still-unset cell and prints a placeholder, so there is no recursion.
    // The render future is not Send, so it gets its own thread and runtime.
    std::thread::spawn(|| {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("build the render-measurement runtime");
        runtime.block_on(async {
            let started = std::time::Instant::now();
            let _ = render_atlas_page(None, Arc::new(loader::FixtureLoader::github())).await;
            components::receipt::record_page_render(started.elapsed());
        });
    });
    let client = RipeClient::new().expect("construct RIPEstat client");
    let state = AppState {
        loader: Arc::new(AtlasLoader::new(client)),
    };
    app::router(state, base_path)
}
