// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

mod layout;
mod overview;

use super::billing::Billing;
use axum::Router;
use layout::Workspace;
use overview::Overview;
use proa::axum::PageRoutes;

pub fn routes() -> Router {
    Router::new()
        .page_html("/", Overview)
        .page("/billing", Billing::load)
        .layout(Workspace)
}
