// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

pub(crate) mod document;
pub mod home;
mod state;

use axum::{routing::get, Router};
use proa::axum::{BasePath, FrameworkBuildError, FrameworkBuilder, PageRoutes};
use tower_http::{services::ServeDir, trace::TraceLayer};

use crate::endpoints;
pub use state::AppState;

pub fn router(state: AppState, base_path: BasePath) -> Result<Router, FrameworkBuildError> {
    let router = Router::new()
        // proa:pages:start
        .page("/", home::LookupPage)
        // proa:pages:end
        .document(document::RootDocument)
        // proa:endpoints:start
        .route("/site/{file}", get(endpoints::site::markdown))
        .route("/lab/rows", get(endpoints::lab::rows))
        .route("/healthz", get(endpoints::health::live))
        .route("/readyz", get(endpoints::health::ready))
        // proa:endpoints:end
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
        .with_dynamic_routes(router)
        .try_build()?;
    Ok(app.layer(TraceLayer::new_for_http()))
}
