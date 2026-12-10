// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

use crate::data::{routes, site};

use proa_core::{DataLoader, WebContext, WebRenderSync, WriteBuf, WriteError};
use proa_docs::{Docs, DocsNav, DocsSectionMenu, NavItem};
use proa_macros::html_sync;

use crate::components::{
    brand::ProaLogoMark, search_trigger::SearchTrigger, social_link::SocialLink,
    theme_toggle::ThemeToggle,
};

#[derive(Clone, Copy)]
pub(super) struct DocsSidebar {
    pub(super) docs: &'static Docs,
    pub(super) items: &'static [NavItem],
    pub(super) active_path: &'static str,
    pub(super) label: &'static str,
}

impl<L: DataLoader, B: WriteBuf> WebRenderSync<L, B> for DocsSidebar {
    fn render(self, cx: &mut WebContext<L, B>) -> Result<(), WriteError> {
        let active_path = self.active_path;
        html_sync! {
            <div data-component="docs-sidebar" class="docs-sidebar-inner">
                <div class="docs-sidebar-header">
                    {DocsBrand { label: self.label }}
                    {SearchTrigger { class: Some("docs-sidebar-search") }}
                    {DocsSectionMenu { docs: self.docs, active_path }}
                </div>
                <div class="docs-sidebar-content">{DocsNav { items: self.items, active_path }}</div>
                {ReadingSidebarFooter}
            </div>
        }
        .render(cx)
    }
}

pub(super) struct DocsBrand {
    pub(super) label: &'static str,
}

impl<L: DataLoader, B: WriteBuf> WebRenderSync<L, B> for DocsBrand {
    fn render(self, cx: &mut WebContext<L, B>) -> Result<(), WriteError> {
        html_sync! {
            <a class="docs-sidebar-brand" href={routes::HOME} aria-label="Proa home">
                {ProaLogoMark { class: "docs-sidebar-logo-svg" }}
                <strong>{site::NAME}</strong>
                <span>{self.label}</span>
            </a>
        }
        .render(cx)
    }
}

struct ReadingSidebarFooter;

impl<L: DataLoader, B: WriteBuf> WebRenderSync<L, B> for ReadingSidebarFooter {
    fn render(self, cx: &mut WebContext<L, B>) -> Result<(), WriteError> {
        html_sync! {
            <div class="docs-sidebar-footer" data-component="reading-sidebar-footer">
                <nav aria-label="Social links" class="flex items-center gap-2">
                    {SocialLink::GitHub}
                    {SocialLink::YouTube}
                </nav>
                {ThemeToggle::new()}
            </div>
        }
        .render(cx)
    }
}
