// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

use crate::data::routes;

use crate::utils::http::accepts_markdown;
use axum::{
    http::{header, HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use proa_core::{
    ComponentRole, DataLoader, MdRenderSync, WebContext, WebRenderSync, WriteBuf, WriteError,
};
use proa_macros::{html_sync, md_sync};

const TITLE: &str = "Page not found";

struct NotFoundPage {
    title: &'static str,
    message: &'static str,
    docs_label: &'static str,
    docs_url: &'static str,
    home_label: &'static str,
    home_url: &'static str,
    conjunction: &'static str,
}

impl NotFoundPage {
    const fn new() -> Self {
        Self {
            title: TITLE,
            message: "This URL does not identify a public Proa page. Visit the ",
            docs_label: "documentation",
            docs_url: routes::DOCS,
            home_label: "homepage",
            home_url: routes::HOME,
            conjunction: " or ",
        }
    }
}

impl<L: DataLoader, B: WriteBuf> WebRenderSync<L, B> for NotFoundPage {
    const ROLE: ComponentRole = ComponentRole::PAGE;

    fn render_head(&self, cx: &mut WebContext<L, B>) -> impl proa_core::SyncHeadOperation {
        cx.head_mut()
            .title(const_format::concatcp!(TITLE, " - Proa"))
    }

    fn render(self, cx: &mut WebContext<L, B>) -> Result<(), WriteError> {
        html_sync! {
            <section data-not-found-page class="mx-auto max-w-3xl px-6 py-24">
                <h1 class="text-4xl font-semibold tracking-tight">{self.title}</h1>
                <p class="mt-4">
                    {self.message}
                    <a href={self.docs_url} class="underline">{self.docs_label}</a>
                    {self.conjunction}
                    <a href={self.home_url} class="underline">{self.home_label}</a>
                    "."
                </p>
            </section>
        }
        .render(cx)
    }
}

impl<L: DataLoader, B: WriteBuf> MdRenderSync<L, B> for NotFoundPage {
    fn render_md(self, cx: &mut WebContext<L, B>) -> Result<(), WriteError> {
        use crate::utils::document::Url;
        md_sync! { r###"
            # {self.title}

            {self.message}[{self.docs_label}]({Url(self.docs_url)}){self.conjunction}[{self.home_label}]({Url(self.home_url)}).

            Find machine-readable resources in the [agent index](/llms.txt), or browse the [sitemap](/sitemap.xml).
            "###
        }.render_md(cx)
    }
}

pub fn markdown() -> Response {
    (
        StatusCode::NOT_FOUND,
        [
            (header::CONTENT_TYPE, "text/markdown; charset=utf-8"),
            (header::VARY, "Accept"),
        ],
        crate::utils::document::render_markdown(NotFoundPage::new()),
    )
        .into_response()
}

pub fn html() -> Response {
    (
        StatusCode::NOT_FOUND,
        [
            (header::CONTENT_TYPE, "text/html; charset=utf-8"),
            (header::VARY, "Accept"),
        ],
        crate::layout::render_managed_page("/404", NotFoundPage::new()),
    )
        .into_response()
}

pub async fn handler(uri: axum::http::Uri, headers: HeaderMap) -> Response {
    if uri.path().starts_with("/api/") {
        super::api::ApiError::not_found().into_response()
    } else if accepts_markdown(&headers) || uri.path().ends_with(".md") {
        markdown()
    } else {
        html()
    }
}
