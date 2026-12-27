// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

use std::sync::Arc;

use axum::http::request::Parts;
use proa::{axum::PageState, DataResolver};

use crate::loader::AtlasLoader;

/// Shared application state: one RIPEstat-backed loader for the process.
#[derive(Clone)]
pub struct AppState {
    pub loader: Arc<AtlasLoader>,
}

impl PageState for AppState {
    type Loader = DataResolver<AtlasLoader>;
    fn loader(&self, _: &Parts) -> Arc<Self::Loader> {
        DataResolver::request_scope(self.loader.clone())
    }
}
