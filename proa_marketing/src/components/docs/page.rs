// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

use proa_core::{ClassList, DataLoader, WebContext, WebRenderSync, WriteBuf, WriteError};
use proa_docs::{DocPage, Docs, DocsPager, DocsToc, NavItemKind, NavRoot, TocItem};
use proa_macros::html_sync;

use super::article::{DocsArticleActions, DocsArticleContent, DocsPageDescription};

#[derive(Clone, Copy)]
pub(crate) struct DocsArticle {
    page: &'static DocPage,
    section: &'static str,
    pub(crate) class: Option<&'static str>,
}

impl DocsArticle {
    pub(crate) fn new(docs: &'static Docs, page: &'static DocPage) -> Self {
        let root = docs.active_nav_root(page.route_path);
        Self {
            page,
            section: section_title(root, page.route_path),
            class: None,
        }
    }
}

impl<L: DataLoader, B: WriteBuf> WebRenderSync<L, B> for DocsArticle {
    fn render(self, cx: &mut WebContext<L, B>) -> Result<(), WriteError> {
        let class = ClassList::<2>::new()
            .add("docs-article prose")
            .add_opt(self.class);
        html_sync! {
            {ArticleOutline::new(self.page.toc)}
            <article class={class} data-component="docs-article" data-full="false">
                <p class="docs-kicker">{self.section}</p>
                <h1 id="main-content" class="docs-page-title" tabindex="-1">{self.page.title}</h1>
                {DocsPageDescription { description: self.page.description }}
                {DocsArticleActions { page: self.page }}
                {DocsArticleContent { page: self.page }}
                <div class="not-prose">{DocsPager { page: self.page }}</div>
            </article>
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
