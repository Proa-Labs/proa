// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

//! Marketing site server binary deployed through Railway.

use crate::data::routes;

use std::env;
use std::net::{IpAddr, SocketAddr};
use std::sync::{Arc, Mutex};

use axum::http::header::{HeaderValue, LINK};
use axum::routing::{get, post};
use axum::Router;
use tower_http::compression::predicate::{DefaultPredicate, NotForContentType, Predicate};
use tower_http::compression::CompressionLayer;
use tower_http::set_header::SetResponseHeaderLayer;
use tower_http::trace::TraceLayer;
use tracing_subscriber::EnvFilter;

mod agent;
mod analytics;
mod components;
mod data;
mod endpoints;
mod layout;
mod pages;
mod static_assets;
mod utils;

mod __proa_fonts_generated {
    include!(concat!(env!("OUT_DIR"), "/proa_fonts.rs"));
}

#[cfg(test)]
mod agent_tests;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()))
        .init();

    static_assets::load()?;
    let app = app();

    let host = env::var("HOST").unwrap_or_else(|_| "0.0.0.0".to_string());
    let port = env::var("PORT")
        .ok()
        .and_then(|value| value.parse::<u16>().ok())
        .unwrap_or(5555);
    let addr = listen_addr(&host, port)?;
    let listener = tokio::net::TcpListener::bind(addr).await?;

    tracing::info!(
        "proa_marketing listening on http://{}",
        listener.local_addr()?
    );
    axum::serve(listener, app).await?;
    Ok(())
}

fn listen_addr(host: &str, port: u16) -> anyhow::Result<SocketAddr> {
    Ok(SocketAddr::new(host.parse::<IpAddr>()?, port))
}

fn app() -> Router {
    let budget = Arc::new(Mutex::new(endpoints::api::RequestBudget::default()));
    let agent_api = Router::new()
        .route(
            routes::API,
            get(endpoints::agent_discovery::site_metadata)
                .fallback(endpoints::api::method_not_allowed),
        )
        .route(
            routes::API_V1,
            get(endpoints::agent_discovery::site_metadata)
                .fallback(endpoints::api::method_not_allowed),
        )
        .merge(endpoints::api::router())
        .route(
            routes::LEGACY_SEARCH,
            get(endpoints::search::handler).post(endpoints::search::post_handler),
        )
        .route_service(routes::MCP, endpoints::mcp::service())
        .layer(axum::middleware::from_fn_with_state(
            budget,
            endpoints::api::rate_limit,
        ));
    Router::new()
        .route(
            routes::HOME,
            get(pages::home::handler).layer(SetResponseHeaderLayer::if_not_present(
                LINK,
                HeaderValue::from_static(endpoints::agent_discovery::DISCOVERY_LINKS),
            )),
        )
        .route("/showcase", get(pages::showcase::handler))
        .route(routes::ECOSYSTEM, get(pages::ecosystem::handler))
        .route(routes::APPS, get(pages::ecosystem::apps_handler))
        .route(
            routes::DEVELOPER_TOOLS,
            get(pages::ecosystem::developer_tools_handler),
        )
        .route(routes::REGISTRY, get(pages::ecosystem::registry_handler))
        .route(routes::PRIVACY, get(pages::legal::privacy_handler))
        .route(routes::TERMS, get(pages::legal::terms_handler))
        .route(routes::TEAM, get(pages::team::handler))
        .route(routes::TEAM_MARKDOWN, get(pages::team::markdown_handler))
        .route(routes::BRAND, get(pages::brand::handler))
        .route(routes::BRAND_MARKDOWN, get(pages::brand::markdown_handler))
        .route(routes::CONTACT, get(pages::info::contact))
        .route(routes::CONTACT_MARKDOWN, get(pages::info::contact_markdown))
        .route(
            "/demos/quantity-stepper",
            get(pages::demos::quantity_stepper_handler),
        )
        .route(
            "/demos/quantity-stepper/cart",
            post(pages::demos::quantity_stepper_cart_handler),
        )
        .route(routes::DOCS, get(pages::docs::handler))
        .route(routes::DOCS_PATTERN, get(pages::docs::path_handler))
        .route(routes::BLOG, get(pages::blog::handler))
        .route(routes::BLOG_MARKDOWN, get(pages::blog::markdown_handler))
        .route(routes::BLOG_PATTERN, get(pages::blog::path_handler))
        .route(routes::DOCS_CORPUS, get(endpoints::llms::site_handler))
        .merge(endpoints::agent_discovery::router())
        .merge(agent_api)
        .route("/healthz", get(endpoints::health::healthz))
        .route("/readyz", get(endpoints::health::readyz))
        .route("/robots.txt", get(endpoints::robots::handler))
        .route(routes::INDEXNOW_KEY, get(endpoints::indexnow::key))
        .route(routes::SITEMAP, get(endpoints::sitemap::handler))
        .route(
            "/schema/proa.lock.json",
            get(endpoints::schemas::component_lock),
        )
        .route(
            "/schema/ui-component-manifest-v1.json",
            get(endpoints::schemas::ui_component_manifest),
        )
        .route("/install.sh", get(endpoints::install::shell_handler))
        .route("/install.ps1", get(endpoints::install::powershell_handler))
        // Carries its own state (release cache and HTTP client), so it arrives
        // as a router rather than as two bare handlers.
        .merge(endpoints::downloads::router())
        .merge(proa_demo::playground::marketing_router())
        .merge(proa_showcase_web::router_with_config(
            proa_showcase_web::ShowcaseWebConfig::default()
                .with_managed_images(static_assets::get().render_urls()),
        ))
        .merge(static_assets::router())
        .route("/static/{*path}", get(static_assets::legacy_url))
        .fallback(endpoints::not_found::handler)
        .layer(CompressionLayer::new().compress_when(compression_predicate()))
        .layer(TraceLayer::new_for_http())
}

/// CLI archives are already compressed. Compression also strips Content-Length
/// and Accept-Ranges from full videos, so a CDN cannot reliably serve Safari's
/// initial `bytes=0-1` request from its cached copy.
fn compression_predicate() -> impl Predicate {
    DefaultPredicate::new()
        .and(NotForContentType::const_new("application/octet-stream"))
        .and(NotForContentType::const_new("video/"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::{to_bytes, Body};
    use axum::http::{Request, StatusCode};
    use tower_test::ServiceExt;

    #[test]
    fn listen_address_accepts_ipv4_and_ipv6_hosts() {
        assert_eq!(
            listen_addr("0.0.0.0", 5555).unwrap(),
            "0.0.0.0:5555".parse().unwrap()
        );
        assert_eq!(
            listen_addr("::", 5555).unwrap(),
            "[::]:5555".parse().unwrap()
        );
    }

    /// A deployed binary has no source tree beside it: the showcase routes
    /// answer from the copies embedded in the binary, with nothing staged.
    #[tokio::test]
    async fn showcase_files_are_served_without_a_directory_on_disk() {
        let app = proa_showcase_web::router_with_config(proa_showcase_web::ShowcaseWebConfig::new(
            "/nonexistent/showcase/public",
        ));
        for (path, content_type) in [
            ("/assets/airbnb-showcase.js", "application/javascript"),
            ("/images/espn/dodger-stadium.jpg", "image/jpeg"),
        ] {
            let response = app
                .clone()
                .oneshot(Request::builder().uri(path).body(Body::empty()).unwrap())
                .await
                .unwrap();
            assert_eq!(response.status(), StatusCode::OK, "{path}");
            assert!(
                response.headers()["content-type"]
                    .to_str()
                    .unwrap()
                    .starts_with(content_type),
                "{path}"
            );
        }
        let missing = app
            .oneshot(
                Request::builder()
                    .uri("/assets/missing.js")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(missing.status(), StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn generated_project_schema_urls_are_served() {
        for path in [
            "/schema/proa.lock.json",
            "/schema/ui-component-manifest-v1.json",
        ] {
            // Schema IDs remain canonical even when served from a preview.
            let expected_id = format!("{}{path}", data::site::CANONICAL_ORIGIN);
            let response = app()
                .oneshot(Request::builder().uri(path).body(Body::empty()).unwrap())
                .await
                .unwrap();
            assert_eq!(response.status(), StatusCode::OK, "{path}");
            assert_eq!(
                response
                    .headers()
                    .get(axum::http::header::CONTENT_TYPE)
                    .unwrap(),
                "application/schema+json; charset=utf-8"
            );
            let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
            let schema: serde_json::Value = serde_json::from_slice(&body).unwrap();
            assert_eq!(schema["$id"], expected_id, "{path}");
        }
    }

    /// A `.tar.gz` is already compressed. Re-compressing it burns CPU on every
    /// download and, for gzip, produces a body larger than the input, so the
    /// predicate must leave `application/octet-stream` alone while still
    /// compressing the HTML pages.
    #[tokio::test]
    async fn archives_are_not_recompressed_but_html_still_is() {
        use tower_http::compression::predicate::Predicate;

        let predicate = compression_predicate();
        // A real body, so the size floor in the default predicate is cleared
        // and the content type is what actually decides.
        let body = || Body::from(vec![b'x'; 64 * 1024]);

        let archive = axum::http::Response::builder()
            .header(axum::http::header::CONTENT_TYPE, "application/octet-stream")
            .body(body())
            .unwrap();
        assert!(
            !predicate.should_compress(&archive),
            "the CLI archives must be streamed through untouched"
        );

        let page = axum::http::Response::builder()
            .header(axum::http::header::CONTENT_TYPE, "text/html; charset=utf-8")
            .body(body())
            .unwrap();
        assert!(
            predicate.should_compress(&page),
            "pages must still be compressed"
        );
    }

    #[tokio::test]
    async fn installer_scripts_are_routed_with_their_own_content_types() {
        let shell = app()
            .oneshot(
                Request::builder()
                    .uri("/install.sh")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(shell.status(), StatusCode::OK);
        assert_eq!(
            shell
                .headers()
                .get(axum::http::header::CONTENT_TYPE)
                .unwrap(),
            "text/x-shellscript; charset=utf-8"
        );

        let powershell = app()
            .oneshot(
                Request::builder()
                    .uri("/install.ps1")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(powershell.status(), StatusCode::OK);
        assert_eq!(
            powershell
                .headers()
                .get(axum::http::header::CONTENT_TYPE)
                .unwrap(),
            "text/plain; charset=utf-8"
        );
    }

    /// The malformed version is deliberate: the bridge rejects it before it
    /// would talk to GitHub, so this asserts the routes are registered without
    /// the test making a network call.
    #[tokio::test]
    async fn cli_download_routes_are_registered() {
        let response = app()
            .oneshot(
                Request::builder()
                    .uri("/downloads/cli/not-a-version/proa-cli.tar.gz")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
        assert_eq!(
            response
                .headers()
                .get(axum::http::header::CONTENT_TYPE)
                .unwrap(),
            "application/json; charset=utf-8"
        );
        let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        let body: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(body["error"], "not_found");
    }
}
