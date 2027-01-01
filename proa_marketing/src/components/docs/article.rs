// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

use proa_core::{DataLoader, StaticRaw, WebContext, WebRenderSync, WriteBuf, WriteError};
use proa_docs::DocPage;
use proa_macros::html_sync;

use crate::components::icons::{CopyIcon, ExternalLinkIcon};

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
        // Cloudflare mistakes package versions like axum@0.8 for email addresses.
        // Limit its opt-out to the compiled article so readers need no decoder.
        // https://developers.cloudflare.com/waf/tools/scrape-shield/email-address-obfuscation/
        html_sync! {
            {StaticRaw("<!--email_off-->")}
            {StaticRaw(self.page.article_html)}
            {StaticRaw("<!--/email_off-->")}
        }
        .render(cx)
    }
}

pub(crate) struct DocsArticleActions {
    pub(crate) page: &'static DocPage,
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
            </div>
        }
        .render(cx)
    }
}
