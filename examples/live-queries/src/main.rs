// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

//! A local cart per browser session. Open two tabs to see both update.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::Duration,
};

use axum::{
    extract::{Path, State},
    http::{header, HeaderMap, StatusCode},
    response::{IntoResponse, Redirect, Response},
    routing::{get, post},
    Router,
};
use futures::stream;
use proa::axum::{
    mutation_stream, query_json, FrameworkBuilder, MutationEvent, QueryEvents, RouteResponse,
};

mod count;
mod page;
use page::{Cart, Page};

type Session = u128;

#[derive(Clone)]
struct App {
    carts: Arc<Mutex<HashMap<Session, Cart>>>,
    events: QueryEvents<Session>,
}

impl App {
    // Only cookies issued by this server select a cart. In an application use
    // the authenticated session extractor shared by your regular API routes.
    fn session(&self, headers: &HeaderMap) -> Result<Session, StatusCode> {
        headers
            .get_all(header::COOKIE)
            .iter()
            .filter_map(|value| value.to_str().ok())
            .flat_map(|line| line.split(';'))
            .find_map(|cookie| cookie.trim().strip_prefix("cart=")?.parse().ok())
            .filter(|id| self.carts.lock().unwrap().contains_key(id))
            .ok_or(StatusCode::UNAUTHORIZED)
    }
}

async fn home(State(app): State<App>, headers: HeaderMap) -> Response {
    let Ok(id) = app.session(&headers) else {
        let id = rand::random::<Session>();
        let mut carts = app.carts.lock().unwrap();
        // The example is local and keeps a bounded number of carts in memory.
        if carts.len() >= 1024 {
            return StatusCode::SERVICE_UNAVAILABLE.into_response();
        }
        carts.insert(id, Cart::default());
        return (
            [(
                header::SET_COOKIE,
                format!("cart={id}; Path=/; HttpOnly; SameSite=Strict"),
            )],
            Redirect::to("/"),
        )
            .into_response();
    };
    let initial = app.carts.lock().unwrap()[&id];
    (
        [(header::CACHE_CONTROL, "private, no-store")],
        RouteResponse::ssr_stream(Page { initial }),
    )
        .into_response()
}

async fn events(State(app): State<App>, headers: HeaderMap) -> Result<Response, StatusCode> {
    Ok(app.events.subscribe(app.session(&headers)?))
}

async fn cart(State(app): State<App>, headers: HeaderMap) -> Result<Response, StatusCode> {
    let id = app.session(&headers)?;
    let cart = app.carts.lock().unwrap()[&id];
    Ok(query_json(cart.revision, cart))
}

async fn add(
    State(app): State<App>,
    headers: HeaderMap,
    Path(mode): Path<String>,
) -> Result<StatusCode, StatusCode> {
    let id = app.session(&headers)?;
    if !matches!(mode.as_str(), "invalidate" | "set") {
        return Err(StatusCode::BAD_REQUEST);
    }
    let cart = {
        let mut carts = app.carts.lock().unwrap();
        let cart = carts.get_mut(&id).ok_or(StatusCode::UNAUTHORIZED)?;
        cart.items = cart.items.checked_add(1).ok_or(StatusCode::CONFLICT)?;
        cart.revision += 1;
        *cart
    };
    // Publish after committing. Each revision and its data come from one snapshot.
    if mode == "invalidate" {
        app.events.invalidate(id, ("cart",))
    } else {
        app.events.set(id, ("cart", "summary"), cart.revision, cart)
    }
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(StatusCode::NO_CONTENT)
}

async fn receipt(State(app): State<App>, headers: HeaderMap) -> Result<Response, StatusCode> {
    let id = app.session(&headers)?;
    let items = app.carts.lock().unwrap()[&id].items;
    let steps = [
        MutationEvent::Delta("Receipt\n".into()),
        MutationEvent::Progress(50),
        MutationEvent::Delta(format!("{items} items\n")),
        MutationEvent::Done,
    ];
    Ok(mutation_stream(stream::unfold(
        steps.into_iter(),
        |mut steps| async move {
            let step = steps.next()?;
            tokio::time::sleep(Duration::from_millis(400)).await;
            Some((step, steps))
        },
    )))
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    tracing_subscriber::fmt().init();
    let routes = Router::new()
        .route("/", get(home))
        .route("/api/events", get(events))
        .route("/api/cart", get(cart))
        .route("/api/add/{mode}", post(add))
        .route("/api/receipt", post(receipt))
        .with_state(App {
            carts: Arc::default(),
            events: QueryEvents::new(32),
        });
    let app = FrameworkBuilder::new()
        .with_head(proa::HeadConfig::default())
        .with_dynamic_routes(routes)
        .try_build()?;
    let port = std::env::var("PORT").unwrap_or_else(|_| "5562".into());
    let listener = tokio::net::TcpListener::bind(format!("127.0.0.1:{port}")).await?;
    proa::axum::serve(listener, app, proa::axum::DEFAULT_GRACEFUL_SHUTDOWN_TIMEOUT).await?;
    Ok(())
}
