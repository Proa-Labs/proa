// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

mod layout;
mod overview;

use super::{billing::Billing, Site};
use axum::Router;
use layout::Workspace;
use overview::Overview;
use proa::axum::PageRoutes;

pub fn routes() -> Router<Site> {
    Router::new()
        .page_html("/", Overview::default())
        .page("/billing", Billing::new)
        .layout(Workspace::new)
}
