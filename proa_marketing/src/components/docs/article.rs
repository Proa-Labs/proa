// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

use std::{collections::BTreeMap, ops::Range, sync::LazyLock};

use proa_core::shared::attr_value::AttrValue;
use proa_core::{DataLoader, StaticRaw, WebContext, WebRenderSync, WriteBuf, WriteError};
use proa_docs::DocPage;
use proa_macros::html_sync;

use crate::{
    components::icons::{CopyIcon, ExternalLinkIcon},
    data::routes,
};

pub(super) struct DocsPageDescription {
    pub(super) description: Option<&'static str>,
}

impl<L: DataLoader, B: WriteBuf> WebRenderSync<L, B> for DocsPageDescription {
    fn render(self, cx: &mut WebContext<L, B>) -> Result<(), WriteError> {
        if let Some(description) = self.description {
            html_sync! {
                <p class="docs-page-description">{description}</p>
            }
            .render(cx)
        } else {
            html_sync! {}.render(cx)
        }
    }
}

pub(super) struct DocsArticleContent {
    pub(super) page: &'static DocPage,
}

impl<L: DataLoader, B: WriteBuf> WebRenderSync<L, B> for DocsArticleContent {
    fn render(self, cx: &mut WebContext<L, B>) -> Result<(), WriteError> {
        let html = self.page.article_html;
        let images = DOCS_IMAGES
            .get(self.page.route_path)
            .map(Vec::as_slice)
            .unwrap_or_default();
        // Only published image URLs vary within the trusted, build-time HTML.
        let mut offset = 0;
        for image in images {
            StaticRaw(&html[offset..image.value.start]).render(cx)?;
            cx.url(&image.logical_path).render_attr_value(cx)?;
            offset = image.value.end;
        }
        StaticRaw(&html[offset..]).render(cx)
    }
}

pub(crate) struct DocsArticleActions {
    pub(crate) page: &'static DocPage,
    pub(crate) link_to_mcp: bool,
}

impl<L: DataLoader, B: WriteBuf> WebRenderSync<L, B> for DocsArticleActions {
    fn render(self, cx: &mut WebContext<L, B>) -> Result<(), WriteError> {
        html_sync! {
            <div data-component="docs-article-actions" class="docs-article-actions not-prose">
                <button
                    type="button"
                    class="docs-article-action"
                    data-docs-copy-markdown=""
                    data-docs-markdown-src={self.page.markdown_path}
                >
                    {CopyIcon::new(14)}
                    <span>"Copy Markdown"</span>
                </button>
                <a class="docs-article-action" href={self.page.markdown_path}>
                    {ExternalLinkIcon::new(14)}
                    <span>"Open .md"</span>
                </a>
                {if self.link_to_mcp {
                    html_sync! {
                        <a class="docs-article-action" href={const_format::concatcp!(routes::API_GUIDE, "#connect-through-mcp")}>
                            "Connect via MCP"
                        </a>
                    }
                }}
            </div>
        }
        .render(cx)
    }
}

struct DocsImage {
    value: Range<usize>,
    logical_path: String,
}

// The Markdown sources name each diagram by its stable `/static/` address,
// which the site redirects to the published file, so the Markdown a reader
// copies keeps working. Compiled image tags have this source-attribute shape.
// Index the diagrams once so serving an article writes the compiled HTML in
// slices, with each image linked straight to its published URL.
static DOCS_IMAGES: LazyLock<BTreeMap<&'static str, Vec<DocsImage>>> = LazyLock::new(|| {
    const IMAGE_PREFIX: &str = r#"<img src="/static/images/docs/"#;
    crate::pages::docs::docs()
        .pages
        .iter()
        .filter_map(|page| {
            let html = page.article_html;
            let images: Vec<_> = html
                .match_indices(IMAGE_PREFIX)
                .filter_map(|(offset, _)| {
                    let start = offset + r#"<img src=""#.len();
                    let end = start + html[start..].find('"')?;
                    let path = html[start..end].strip_prefix("/static/")?;
                    Some(DocsImage {
                        value: start..end,
                        logical_path: format!("public/{path}"),
                    })
                })
                .collect();
            (!images.is_empty()).then_some((page.route_path, images))
        })
        .collect()
});
