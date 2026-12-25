// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

use super::attr_value;
use crate::markdown::escape_attr;

/// A native video with local media. Its fallback is ordinary authored Markdown.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Video {
    src: String,
    poster: Option<String>,
    label: String,
    autoplay_when_visible: bool,
}

impl Video {
    pub(super) fn parse(attrs: &str) -> Option<Self> {
        let src = attr_value(attrs, "src").filter(|url| local_path(url))?;
        let label = attr_value(attrs, "aria-label").filter(|label| !label.trim().is_empty())?;
        let poster = attr_value(attrs, "poster").filter(|url| local_path(url));
        let autoplay_when_visible =
            attr_value(attrs, "data-autoplay").as_deref() == Some("visible");
        Some(Self {
            src,
            poster,
            label,
            autoplay_when_visible,
        })
    }

    // proa-perf-ok(scope): videos are lowered and their attributes escaped at build time
    pub(super) fn open(&self, html: &mut String) {
        html.push_str("<video controls playsinline preload=\"none\"");
        if self.autoplay_when_visible {
            html.push_str(" muted data-autoplay=\"visible\"");
        }
        html.push_str(" src=\"");
        escape_attr(&self.src, html);
        html.push_str("\" aria-label=\"");
        escape_attr(&self.label, html);
        if let Some(poster) = &self.poster {
            html.push_str("\" poster=\"");
            escape_attr(poster, html);
        }
        html.push_str("\">");
    }
}

fn local_path(url: &str) -> bool {
    // Like Markdown images, a video may name a logical public asset that
    // the host resolves against its catalog when it serves the article.
    ((url.starts_with('/') && !url.starts_with("//")) || url.starts_with("public/"))
        && !url.contains(|ch: char| ch == '\\' || ch.is_ascii_control())
}
