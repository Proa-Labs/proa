// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

use proa_core::{DataLoader, WebContext, WebRenderSync, WriteBuf, WriteError};
use proa_docs::{Docs, DocsNav, DocsSectionMenu, NavItem};
use proa_macros::html_sync;

#[derive(Clone, Copy)]
pub(super) struct DocsSidebar<'a> {
    pub(super) docs: &'static Docs,
    pub(super) root: &'static str,
    pub(super) items: &'static [NavItem],
    pub(super) active_path: &'a str,
}

impl<L: DataLoader, B: WriteBuf> WebRenderSync<L, B> for DocsSidebar<'_> {
    fn render(self, cx: &mut WebContext<L, B>) -> Result<(), WriteError> {
        let active_path = self.active_path;
        // The layout identifies both the navigation root and deployment.
        // Reuse this tree only while both still match the active document.
        let retained = proa_framework_axum::retains_layout_content(cx.request(), self.root);
        html_sync! {
            <div
                data-component="docs-sidebar"
                data-proa-static={self.root}
                data-proa-pages={crate::endpoints::health::build_revision()}
                data-proa-prefetch
                class="docs-sidebar-inner"
            >
                {if !retained {
                    html_sync! {
                        <div class="docs-sidebar-header">
                            {DocsSectionMenu { docs: self.docs, active_path }}
                        </div>
                        <div class="docs-sidebar-content">{DocsNav { items: self.items, active_path }}</div>
                    }
                }}
            </div>
        }
        .render(cx)
    }
}
