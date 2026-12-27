// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

use crate::data::routes;

use crate::utils::document::Url;
use axum::Router;
use proa_core::{DataLoader, MdRenderSync, WebContext, WriteBuf, WriteError};
use proa_framework_axum::PageRoutes;
use proa_macros::md_sync;

mod apps;
mod data;
mod developer_tools;
mod layout;
mod registry;

pub(super) fn routes() -> Router {
    Router::new()
        .page_html(routes::ECOSYSTEM, apps::page(routes::ECOSYSTEM))
        .page_html(routes::APPS, apps::page(routes::APPS))
        .page_html(routes::DEVELOPER_TOOLS, developer_tools::page())
        .page_html(routes::REGISTRY, registry::page())
        .layout(layout::Directory::new)
}

/// The index uses the same application and tool records as the HTML catalog.
pub(crate) struct EcosystemIndex;

impl<L: DataLoader, B: WriteBuf> MdRenderSync<L, B> for EcosystemIndex {
    fn render_md(self, cx: &mut WebContext<L, B>) -> Result<(), WriteError> {
        let data = data::ecosystem_data();
        md_sync! { r###"
            # Proa ecosystem

            > Applications, reference showcases, and developer tools built with Proa.

            ## Applications and showcases

            {for app in data.apps {
                md_sync! { "- [{app.name}]({Url(app.href)}): {app.product_kind}\n" }
            }}

            ## Developer tools

            {for tool in data.tools {
                md_sync! { "- [{tool.name}]({Url(tool.href)}): {tool.description}\n" }
            }}"###
        }
        .render_md(cx)
    }
}
