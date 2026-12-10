// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

use proa_core::{ClassList, DataLoader, WebContext, WebRenderSync, WriteBuf, WriteError};
use proa_docs::{DocPage, Docs, DocsPager, DocsToc, NavItemKind, NavRoot, TocItem};
use proa_macros::html_sync;

use crate::components::{
    icons::PanelLeftIcon,
    landing_shell::{MarketingNav, MarketingNavActive, MarketingNavVariant},
    search_trigger::SearchIconButton,
    theme_toggle::ThemeToggle,
};

use super::{
    article::{DocsArticleActions, DocsArticleContent, DocsPageDescription},
    sidebar::{DocsBrand, DocsSidebar},
};

pub(crate) struct DocsPageView {
    pub(crate) docs: &'static Docs,
    pub(crate) page: &'static DocPage,
    pub(crate) label: &'static str,
}

impl<L: DataLoader, B: WriteBuf> WebRenderSync<L, B> for DocsPageView {
    fn render(self, cx: &mut WebContext<L, B>) -> Result<(), WriteError> {
        let active_path = self.page.route_path;
        let root = self.docs.active_nav_root(active_path);
        let section = section_title(root, active_path);
        let sidebar = DocsSidebar {
            docs: self.docs,
            items: root.items,
            active_path,
            label: self.label,
        };
        html_sync! {
            <header class="docs-mobile-topbar" aria-label="Docs navigation">
                {DocsBrand { label: self.label }}
                <div class="docs-mobile-actions">
                    {SearchIconButton::new("Search docs").with_class("docs-mobile-icon-button")}
                    {ThemeToggle { class: Some("docs-mobile-icon-button") }}
                    <button
                        type="button"
                        popovertarget="docs-mobile-navigation"
                        class="docs-mobile-icon-button"
                        aria-label="Browse documentation"
                    >
                        {PanelLeftIcon::new(19)}
                    </button>
                </div>
            </header>
            <aside
                id="docs-mobile-navigation"
                popover="auto"
                class="docs-mobile-drawer"
                aria-label="Browse documentation"
            >
                <button
                    type="button"
                    class="docs-drawer-close docs-mobile-icon-button"
                    popovertarget="docs-mobile-navigation"
                    popovertargetaction="hide"
                    aria-label="Close navigation"
                >
                    "×"
                </button>
                {sidebar}
                {MarketingNav {
                    variant: MarketingNavVariant::Docs,
                    active: MarketingNavActive::Docs,
                }}
            </aside>
            <main
                id="main"
                class="docs-layout"
                data-component="docs-page"
                data-docs-collection={self.label}
                tabindex="-1"
            >
                <aside class="docs-sidebar" aria-label="Docs sidebar">{sidebar}</aside>
                {DocsHeader { active_path }}
                {ArticleOutline::new(self.page.toc)}
                <article class="docs-article prose" data-full="false">
                    <p class="docs-kicker">{section}</p>
                    <h1 class="docs-page-title">{self.page.title}</h1>
                    {DocsPageDescription { description: self.page.description }}
                    {DocsArticleActions { page: self.page, link_to_mcp: true }}
                    {DocsArticleContent { page: self.page }}
                    <div class="not-prose">{DocsPager { page: self.page }}</div>
                </article>
            </main>
        }
        .render(cx)
    }
}

fn section_title(root: NavRoot, path: &str) -> &'static str {
    let mut section = root.title;
    for item in root.items {
        if item.kind == NavItemKind::Separator {
            section = item.title;
        } else if item.contains_path(path) {
            return if item.children.is_empty() {
                section
            } else {
                item.title
            };
        }
    }
    root.title
}

struct DocsHeader {
    active_path: &'static str,
}

impl<L: DataLoader, B: WriteBuf> WebRenderSync<L, B> for DocsHeader {
    fn render(self, cx: &mut WebContext<L, B>) -> Result<(), WriteError> {
        html_sync! {
            <header data-component="docs-header" class="docs-header" aria-label="Site navigation">
                <div class="docs-header-inner">
                    {MarketingNav {
                        variant: MarketingNavVariant::Docs,
                        active: MarketingNavActive::for_path(self.active_path),
                    }}
                </div>
            </header>
        }
        .render(cx)
    }
}

pub(crate) struct ArticleOutline {
    pub(crate) items: &'static [TocItem],
    pub(crate) class: Option<&'static str>,
}

impl ArticleOutline {
    pub(crate) const fn new(items: &'static [TocItem]) -> Self {
        Self { items, class: None }
    }
}

impl<L: DataLoader, B: WriteBuf> WebRenderSync<L, B> for ArticleOutline {
    fn render(self, cx: &mut WebContext<L, B>) -> Result<(), WriteError> {
        if self.items.is_empty() {
            return Ok(());
        }
        let desktop = ClassList::<2>::new().add("docs-toc").add_opt(self.class);
        let mobile = ClassList::<2>::new()
            .add("docs-mobile-outline")
            .add_opt(self.class);
        html_sync! {
            <aside data-article-outline="desktop" class={desktop} aria-label="On this page">
                <div class="docs-toc-nav">{DocsToc { items: self.items }}</div>
            </aside>
            <details data-article-outline="mobile" class={mobile}>
                <summary>"On this page"</summary>
                <div class="docs-toc-nav">{DocsToc { items: self.items }}</div>
            </details>
        }
        .render(cx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_outline_roots_expose_their_layout_and_accept_custom_classes() {
        let outline = ArticleOutline {
            items: &[TocItem {
                depth: 2,
                id: "example",
                title: "Example",
            }],
            class: Some("custom-outline"),
        };
        let html = proa_core::render_to_string(outline);
        assert!(html.contains(r#"data-article-outline="desktop" class="docs-toc custom-outline""#));
        assert!(html.contains(
            r#"data-article-outline="mobile" class="docs-mobile-outline custom-outline""#
        ));
        assert_eq!(html.matches(r##"href="#example""##).count(), 2);
        assert!(proa_core::render_to_string(ArticleOutline::new(&[])).is_empty());
    }
}
