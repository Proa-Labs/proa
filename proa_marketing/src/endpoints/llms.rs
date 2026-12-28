// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

use std::sync::OnceLock;

use crate::data::routes;

use axum::http::header;
use proa_docs::{DocPage, Docs};

use crate::app::docs;

static LLMS_FULL_TEXT: OnceLock<String> = OnceLock::new();

/// Read the indexed public Proa documentation corpus.
///
/// Returns all indexed public documentation in one response. Use /docs/llms.txt to
/// find a focused page when the entire corpus is unnecessary.
#[utoipa::path(get, path = routes::DOCS_CORPUS, operation_id = "getDocumentationCorpus",
    responses((status = 200, description = "Indexed public documentation corpus.", body = String, content_type = "text/plain")))]
pub async fn site_handler() -> impl axum::response::IntoResponse {
    let body = corpus();
    (
        [
            (header::CONTENT_TYPE, "text/plain; charset=utf-8"),
            (header::CACHE_CONTROL, "public, max-age=300"),
        ],
        body,
    )
}

fn corpus() -> &'static str {
    LLMS_FULL_TEXT
        .get_or_init(|| build_llms_full_text(&[("Docs", docs::docs())]))
        .as_str()
}

fn build_llms_full_text(collections: &[(&str, &'static Docs)]) -> String {
    let mut body = String::new();

    body.push_str("# Proa documentation corpus\n\n");
    body.push_str(
        "This plain text endpoint concatenates the Markdown source used to build the Proa site.\n",
    );

    for (label, docs) in collections {
        for page in docs.pages {
            if !docs::is_indexed(page) {
                continue;
            }
            push_page(&mut body, label, page);
        }
    }

    body
}

fn push_page(body: &mut String, collection: &str, page: &DocPage) {
    body.push_str("\n\n---\n\n");
    body.push_str("# ");
    body.push_str(collection);
    body.push_str(": ");
    body.push_str(page.title);
    body.push_str("\n\nURL: ");
    body.push_str(page.route_path);
    body.push('\n');
    if let Some(description) = page.description {
        body.push_str("Description: ");
        body.push_str(description);
        body.push('\n');
    }
    body.push('\n');
    body.push_str(page.markdown.trim());
    body.push('\n');
}

#[test]
fn corpus_reuses_the_published_document_buffer() {
    let first = corpus();
    assert!(!first.is_empty());
    assert!(std::ptr::eq(first, corpus()));
}
