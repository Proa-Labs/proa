// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: MIT OR Apache-2.0

mod api;
mod app;
pub mod components;
mod layouts;
pub mod loader;
pub mod model;

mod __proa_fonts_generated {
    include!(concat!(env!("OUT_DIR"), "/proa_fonts.rs"));
}

use std::sync::{Arc, Mutex};

use axum::{
    extract::{Path, Query, State},
    http::{header, HeaderMap, HeaderName, StatusCode},
    response::{IntoResponse, Json},
    routing::get,
    Router,
};
use proa::axum::{
    explicit_markdown, negotiate, router_from_spec, BasePath, FrameworkBuildError,
    FrameworkBuilder, MarkdownAlternate, Route, RouteResponse,
};
use proa::stream::DataResolver;
use serde::Deserialize;
use tower_http::{services::ServeDir, trace::TraceLayer};

use api::RipeClient;
use app::AppState;
use components::{AtlasMd, AtlasPage};
use layouts::RootDocument;
use loader::AtlasLoader;
use model::Dossier;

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
    proa::render_child(
        &mut cx,
        RootDocument {
            content: AtlasPage::resolve(raw_query),
        },
    )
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

#[derive(Debug, Deserialize)]
struct Lookup {
    q: Option<String>,
}

/// A failed lookup, answered with a bare status code.
type Failure = (StatusCode, [(HeaderName, &'static str); 1]);

/// A failure describes one request at one moment, so no cache may store it.
fn failure(status: StatusCode) -> Failure {
    (status, [(header::CACHE_CONTROL, "no-store")])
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
    let (router, metadata) = router_from_spec(vec![Route::endpoint("/", get(index))]);
    let router = router
        .route("/index.md", get(markdown))
        .route("/site/{file}", get(site_markdown))
        .route("/lab/rows", get(lab_rows))
        .route("/healthz", get(health))
        .route("/readyz", get(ready))
        .nest_service(
            "/static",
            proa::axum::base_path_assets(
                // proa-perf-ok: direct launches without a catalog read the source tree
                Router::new().fallback_service(ServeDir::new(concat!(
                    env!("CARGO_MANIFEST_DIR"),
                    "/public"
                ))),
                base_path.clone(),
            ),
        )
        .with_state(state);
    // The asset catalog serves the vendored fonts. A direct launch has no
    // catalog, so the files are served from the source tree at the same URL.
    let router = if proa::axum::PublicAssets::configured() {
        router
    } else {
        router.nest_service(
            "/_proa/immutable/fonts",
            // proa-perf-ok: direct launches without a catalog read the source tree
            ServeDir::new(concat!(env!("CARGO_MANIFEST_DIR"), "/public/fonts")),
        )
    };
    let app = FrameworkBuilder::new()
        .with_base_path(base_path)
        .with_head(proa::HeadConfig::default())
        .with_dynamic_routes_and_metadata(router, metadata)
        .try_build()?;
    Ok(app.layer(TraceLayer::new_for_http()))
}

/// Markdown routes fetch through the same TTL cache as the page's loader,
/// so `/site/<host>.md` and the HTML dossier share one upstream fan-out and
/// one freshness window.
async fn fetch_dossier(state: &AppState, query: &str) -> Option<Arc<Dossier>> {
    state.loader.cached_dossier(query).await.ok().map(Arc::new)
}

async fn index(
    State(state): State<AppState>,
    Query(query): Query<Lookup>,
    headers: HeaderMap,
) -> Result<impl IntoResponse, Failure> {
    let host = request_host(&headers);
    let page = AtlasPage::resolve(query.q.as_deref()).with_host(host.clone());
    let lookup = page.query.clone();
    let resolver = DataResolver::request_scope(state.loader.clone());
    let html = RouteResponse::ssr_stream_with_loader(RootDocument { content: page }, resolver);
    // The markdown value must be sync-renderable inside negotiate, so its
    // dossier is prefetched, but only when the Accept header can actually
    // select markdown; the HTML path stays loader-driven.
    let wants_markdown = headers
        .get(header::ACCEPT)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| value.to_ascii_lowercase().contains("markdown"));
    let dossier = if wants_markdown {
        fetch_dossier(&state, &lookup).await
    } else {
        None
    };
    negotiate(
        &headers,
        html,
        AtlasMd {
            query: lookup,
            host,
            dossier,
        },
        MarkdownAlternate::new("/index.md"),
    )
    .map_err(|_| failure(StatusCode::INTERNAL_SERVER_ERROR))
}

async fn markdown(
    State(state): State<AppState>,
    Query(query): Query<Lookup>,
    headers: HeaderMap,
) -> Result<impl IntoResponse, Failure> {
    let page = AtlasPage::resolve(query.q.as_deref());
    let dossier = fetch_dossier(&state, &page.query).await;
    explicit_markdown(AtlasMd {
        query: page.query,
        host: request_host(&headers),
        dossier,
    })
    .map_err(|_| failure(StatusCode::INTERNAL_SERVER_ERROR))
}

/// The overlay advertises `GET /site/<host>.md`; serve exactly that.
async fn site_markdown(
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

#[derive(Debug, Deserialize)]
struct LabRowCount {
    n: Option<usize>,
}

/// The lab's server half: render the same synthetic rows the browser builds
/// and report the measured wall-clock time, so the "server render" tile is an
/// observation rather than a model.
async fn lab_rows(Query(query): Query<LabRowCount>) -> Json<serde_json::Value> {
    let count = query.n.unwrap_or(1_000).clamp(1, 200_000);
    let started = std::time::Instant::now();
    let mut cx = proa::WebContext::new();
    proa::WebRenderSync::render(components::LabRows { count }, &mut cx)
        .expect("render lab rows");
    // The clock stops before the buffer-to-String copy: the tile claims
    // render time, so only rendering is inside the window. The profile
    // travels along because a debug dev build is an order of magnitude
    // slower than the release binary this demo deploys as.
    let millis = started.elapsed().as_secs_f64() * 1000.0;
    let bytes = cx.into_output().into_string().len();
    let profile = if cfg!(debug_assertions) {
        "debug"
    } else {
        "release"
    };
    Json(serde_json::json!({ "rows": count, "millis": millis, "bytes": bytes, "profile": profile }))
}

// A probe must reach the process, never a stored answer.
async fn health() -> impl IntoResponse {
    (
        [(header::CACHE_CONTROL, "no-store")],
        Json(serde_json::json!({ "status": "ok" })),
    )
}

async fn ready() -> impl IntoResponse {
    (
        [(header::CACHE_CONTROL, "no-store")],
        Json(serde_json::json!({ "status": "ready" })),
    )
}
