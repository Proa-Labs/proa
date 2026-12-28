// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

//! Public site Pages. The HTTP API, downloads, static assets and health probes
//! stay on the outer Axum router in main.rs.

pub(crate) mod blog;
pub(crate) mod brand;
mod collection;
mod demos;
pub(crate) mod docs;
mod document;
pub(crate) mod ecosystem;
pub(crate) mod home;
mod info;
mod layout;
mod legal;
pub(crate) mod not_found;
mod showcase;
mod team;

use axum::{
    extract::{Query, Request},
    http::{header, HeaderValue},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::get,
    Router,
};
use proa_framework_axum::{PageRoutes, RouteContextLayer};
use tower::{Layer, ServiceExt};
use tower_http::set_header::SetResponseHeaderLayer;

use crate::{data::routes, endpoints::agent_discovery, static_assets};
use document::Style;

const REVALIDATE: &str = "public, no-cache";
const DISCOVERY_MARKDOWN: &str = "public, max-age=300";

pub(crate) fn routes() -> Router {
    let marketing = Router::new()
        .page(routes::HOME, home::HomePage)
        .route_layer(middleware::from_fn(home_discovery))
        .layer(public_cache(DISCOVERY_MARKDOWN))
        .page(routes::CONTACT, info::CONTACT)
        .page_html(routes::PRIVACY, legal::PRIVACY)
        .page_html(routes::TERMS, legal::TERMS)
        .merge(ecosystem::routes())
        .layout(layout::marketing)
        .document(Style::Marketing.document());

    let editorial = Router::new()
        .page(routes::TEAM, team::TEAM)
        .page(routes::BRAND, brand::BrandKit)
        .layer(public_cache(DISCOVERY_MARKDOWN))
        .nest(routes::BLOG, blog::routes())
        .layout(layout::editorial)
        .document(Style::Editorial.document());

    let pages = Router::new()
        .nest(routes::DOCS, docs::routes())
        .document(Style::Docs.document())
        .merge(editorial)
        .merge(marketing)
        .layout(layout::Site::new)
        .layer(public_cache(REVALIDATE));

    let context = RouteContextLayer::new(Default::default())
        .with_public_assets(static_assets::get().clone())
        .with_rsjs_assets(static_assets::rsjs());

    // Dispatch aliases through the same Page stack as a canonical URL. The
    // outer catch-all is not itself a Page and must not supply its route.
    let site = context.clone().with_head(document::head_config());
    let pages = site.clone().wrap(pages);
    collection::other_paths(pages.clone())
        .fallback(not_found::handler)
        .layout(layout::marketing)
        .layout(layout::missing)
        .document(document::missing)
        .layer(site)
        .merge(pages)
        .merge(demos::routes().layer(context))
        .route("/showcase", get(showcase::handler))
}

// The homepage predates PageRoutes. Keep ?mode=agent and the discovery
// headers, including cross-origin reads of /index.md, on their existing URLs.
async fn home_discovery(mut request: Request, next: Next) -> Response {
    if request.uri().path() == routes::HOME_MARKDOWN {
        // Router::route_layer wraps the matched path, including its method
        // fallback, so CorsLayer also receives OPTIONS for /index.md.
        return agent_discovery::cors()
            .layer(next)
            .oneshot(request)
            .await
            .expect("infallible Axum router");
    }

    #[derive(serde::Deserialize)]
    struct HomeQuery {
        mode: Option<String>,
    }

    let mut response = match Query::<HomeQuery>::try_from_uri(request.uri()) {
        Ok(Query(query)) => {
            if query.mode.as_deref() == Some("agent") {
                request
                    .headers_mut()
                    .insert(header::ACCEPT, HeaderValue::from_static("text/markdown"));
            }
            next.run(request).await
        }
        Err(rejection) => rejection.into_response(),
    };
    // Includes the /index.md alternate the router would otherwise add.
    response.headers_mut().insert(
        header::LINK,
        HeaderValue::from_static(agent_discovery::DISCOVERY_LINKS),
    );
    response
}

// These Pages are public. Require revalidation except for the existing
// discovery Markdown lifetime. Reading-agent responses already carry a
// private policy, and RouteContextLayer keeps its private default for JSON.
fn public_cache(
    markdown: &'static str,
) -> SetResponseHeaderLayer<impl Fn(&Response) -> Option<HeaderValue> + Clone> {
    SetResponseHeaderLayer::if_not_present(header::CACHE_CONTROL, move |response: &Response| {
        let headers = response.headers();
        if !response.status().is_success() || headers.contains_key(header::SET_COOKIE) {
            return None;
        }
        match headers
            .get(header::CONTENT_TYPE)?
            .to_str()
            .ok()?
            .split(';')
            .next()?
        {
            "text/html" => Some(HeaderValue::from_static(REVALIDATE)),
            "text/markdown" => Some(HeaderValue::from_static(markdown)),
            _ => None,
        }
    })
}

#[cfg(test)]
mod tests;
