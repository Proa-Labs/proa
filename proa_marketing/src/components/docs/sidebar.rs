// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

use crate::components::brand::ProaLogoMark;
use crate::data::{routes, site};

use proa_core::{ClassList, DataLoader, WebContext, WebRenderSync, WriteBuf, WriteError};
use proa_docs::{Docs, DocsNav, DocsSectionMenu, NavItem};
use proa_macros::html_sync;

#[derive(Clone, Copy)]
pub(super) struct DocsSidebar {
    pub(super) docs: &'static Docs,
    pub(super) items: &'static [NavItem],
    pub(super) active_path: &'static str,
}

impl<L: DataLoader, B: WriteBuf> WebRenderSync<L, B> for DocsSidebar {
    fn render(self, cx: &mut WebContext<L, B>) -> Result<(), WriteError> {
        let active_path = self.active_path;
        html_sync! {
            <div data-component="docs-sidebar" class="docs-sidebar-inner">
                <div class="docs-sidebar-header">
                    {DocsSectionMenu { docs: self.docs, active_path }}
                </div>
                <div class="docs-sidebar-content">{DocsNav { items: self.items, active_path }}</div>
            </div>
        }
        .render(cx)
    }
}

pub(super) struct DocsBrand {
    pub(super) label: &'static str,
    pub(super) class: Option<&'static str>,
}

impl DocsBrand {
    pub(super) const fn new(label: &'static str) -> Self {
        Self { label, class: None }
    }
}

impl<L: DataLoader, B: WriteBuf> WebRenderSync<L, B> for DocsBrand {
    fn render(self, cx: &mut WebContext<L, B>) -> Result<(), WriteError> {
        let classes = ClassList::<2>::new()
            .add("docs-sidebar-brand")
            .add_opt(self.class);
        html_sync! {
            <a data-docs-brand class={classes} href={routes::HOME} aria-label="Proa home">
                {ProaLogoMark { class: "docs-sidebar-logo-svg" }}
                <strong>{site::NAME}</strong>
                <span>{self.label}</span>
            </a>
        }
        .render(cx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn brand_link_keeps_its_base_class_and_exposes_a_stable_marker() {
        let html = proa_core::render_to_string(DocsBrand {
            class: Some("custom-brand"),
            ..DocsBrand::new("Reference")
        });
        let root = html.split_once('>').unwrap().0;
        assert!(root.contains("data-docs-brand"));
        assert!(root.contains(r#"class="docs-sidebar-brand custom-brand""#));
        assert!(root.contains(&format!(r#"href="{}""#, routes::HOME)));
    }
}
