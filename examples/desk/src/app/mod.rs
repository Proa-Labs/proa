// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

mod billing;
mod home;
mod site;
mod workspace;

use axum::Router;
use home::Home;
use proa::axum::PageRoutes;
pub use site::{Account, Site};

pub fn routes(site: Site) -> Router {
    Router::new()
        .page_html("/", Home::default())
        .nest("/w/{org}", workspace::routes())
        .with_state(site)
}
