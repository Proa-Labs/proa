// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

//! Export the server output and the exact modules registered by the linked binary.

use std::fs;

pub fn write(cx: proa_core::WebContext) {
    if let Some(seeds) = cx.rsjs_query_seed_table_json() {
        fs::write("seeds.json", seeds).unwrap();
    }
    fs::write("body.html", cx.into_output().into_string()).unwrap();
    fs::write("rsjs-runtime.js", rsjs::runtime_assets::CORE_JS).unwrap();
    fs::write("rsjs-runtime-query.js", rsjs::runtime_assets::QUERY_JS).unwrap();
    let manifest = rsjs::manifest();
    for fragment in manifest.component_fragments {
        fs::write(
            format!("component_{}.js", fragment.asset_id),
            fragment.js_source,
        )
        .unwrap();
    }
    for owner in manifest.islands {
        fs::write(format!("{}.js", owner.asset_id), owner.js_source).unwrap();
    }
}
