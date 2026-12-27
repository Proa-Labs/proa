// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

use axum::{extract::Query, response::Json};
use serde::Deserialize;

use crate::components;

#[derive(Debug, Deserialize)]
pub(crate) struct LabRowCount {
    n: Option<usize>,
}

/// The lab's server half: render the same synthetic rows the browser builds
/// and report the measured wall-clock time, so the "server render" tile is an
/// observation rather than a model.
pub(crate) async fn rows(Query(query): Query<LabRowCount>) -> Json<serde_json::Value> {
    let count = query.n.unwrap_or(1_000).clamp(1, 200_000);
    let started = std::time::Instant::now();
    let mut cx = proa::WebContext::new();
    proa::WebRenderSync::render(components::LabRows { count }, &mut cx).expect("render lab rows");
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
