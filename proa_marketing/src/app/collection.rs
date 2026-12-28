// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

use std::{borrow::Cow, collections::BTreeMap, sync::OnceLock};

use axum::{
    body::Body,
    extract::{Path, Request},
    http::{header::CONTENT_TYPE, request::Parts, HeaderName, HeaderValue, StatusCode, Uri},
    response::{IntoResponse, Redirect, Response},
    routing::get,
    Extension, Router,
};
use proa_core::{
    shared::attr_value::AttrValue, DataLoader, MdRenderSync, StaticRaw, WebContext, WebRenderSync,
    WriteBuf, WriteError,
};
use proa_docs::{DocPage, Docs, DocsResponse};
use proa_framework_axum::Shell;
use pulldown_cmark::{Event, Options, Parser, Tag};
use tower::ServiceExt;

use super::{blog, docs, document::PageMeta, not_found};
use crate::{
    data::routes,
    static_assets,
    utils::{http::token_count_header_value, routes::collection_route_path},
};

/// The marketing server holds one catalog for its lifetime. Bind compiled
/// articles to that catalog once, so HTML, Markdown, the API and MCP all see
/// the same URLs. Pages without assets keep their original static slices.
pub(super) struct Collection {
    source: Docs,
    articles: OnceLock<Vec<Article>>,
    pages: OnceLock<Vec<DocPage>>,
    published: OnceLock<Docs>,
}

struct Article {
    html: Cow<'static, str>,
    markdown: Cow<'static, str>,
}

impl Collection {
    pub(super) const fn new(source: Docs) -> Self {
        Self {
            source,
            articles: OnceLock::new(),
            pages: OnceLock::new(),
            published: OnceLock::new(),
        }
    }

    pub(super) fn published(&'static self) -> &'static Docs {
        self.published.get_or_init(|| {
            // DocPage borrows both representations and Docs borrows the pages.
            let articles = self.articles.get_or_init(|| {
                self.source
                    .pages
                    .iter()
                    .map(|page| {
                        Article::publish(page).unwrap_or_else(|err| {
                            panic!("publish assets for {}: {err}", page.route_path)
                        })
                    })
                    .collect()
            });
            let pages = self.pages.get_or_init(|| {
                self.source
                    .pages
                    .iter()
                    .zip(articles)
                    .map(|(page, article)| DocPage {
                        article_html: &article.html,
                        markdown: &article.markdown,
                        ..*page
                    })
                    .collect()
            });
            Docs {
                pages,
                ..self.source
            }
        })
    }
}

impl Article {
    fn publish(page: &DocPage) -> Result<Self, WriteError> {
        let html = page.article_html;
        let assets: Vec<_> = html
            .match_indices("public/")
            .filter_map(|(start, _)| {
                let before = &html[..start];
                if !before.ends_with(r#"<a href=""#)
                    && !before.ends_with(r#"<img src=""#)
                    && !video_attribute(before)
                {
                    return None;
                }
                let (logical, _) = html[start..].split_once('"')?;
                Some((start, asset_path(logical)))
            })
            .collect();
        if assets.is_empty() {
            return Ok(Self {
                html: html.into(),
                markdown: page.markdown.into(),
            });
        }

        // Only the catalog URLs vary within the trusted, compiled HTML.
        let mut cx = WebContext::new();
        cx.set_request(static_assets::request());
        let mut offset = 0;
        for &(start, logical) in &assets {
            StaticRaw(&html[offset..start]).render(&mut cx)?;
            let path = decode_attribute(logical);
            cx.url(&path).render_attr_value(&mut cx)?;
            offset = start + logical.len();
        }
        StaticRaw(&html[offset..]).render(&mut cx)?;
        Ok(Self {
            html: cx.into_output().into_string().into(),
            markdown: published_markdown(page.markdown)?.into(),
        })
    }
}

fn video_attribute(before: &str) -> bool {
    (before.ends_with(r#" src=""#) || before.ends_with(r#" poster=""#))
        && before
            .rsplit_once('<')
            .is_some_and(|(_, tag)| tag.starts_with("video ") && !tag.contains('>'))
}

// Replace only the file path. Query strings and fragments are already escaped
// for their respective formats, so keep those source bytes exactly as authored.
fn asset_path(url: &str) -> &str {
    url.split(['?', '#']).next().unwrap_or(url)
}

// Reverse the four escapes emitted by proa_docs_build::markdown::escape_attr.
fn decode_attribute(path: &str) -> Cow<'_, str> {
    if !path.contains('&') {
        return Cow::Borrowed(path);
    }
    path.replace("&quot;", "\"")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
        .into()
}

fn published_markdown(md: &'static str) -> Result<String, WriteError> {
    // Borrowed destinations point into the original Markdown, including for
    // reference definitions. Put nested images in source order and replace a
    // shared definition only once. Code blocks and spans never yield links.
    let mut paths = BTreeMap::new();
    let options =
        Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS;
    let mut parser = Parser::new_ext(md, options).into_offset_iter();
    while let Some((event, span)) = parser.next() {
        match event {
            Event::Start(Tag::Image { dest_url, id, .. } | Tag::Link { dest_url, id, .. })
                if dest_url.starts_with("public/") =>
            {
                let path = asset_path(&dest_url);
                if let Some(range) = md.substr_range(path) {
                    paths.insert(range.start, (range.end, false));
                    continue;
                }
                // Entity decoding can make the parser own the URL. Locate
                // the original path inside this link or its definition.
                let span = parser
                    .reference_definitions()
                    .get(&id)
                    .map_or(span, |definition| definition.span.clone());
                let source = &md[span.clone()];
                if let Some((index, _)) = source.rmatch_indices(path).find(|(i, _)| {
                    let prefix = source[..*i].trim_end_matches('<').trim_end();
                    prefix.ends_with("](") || prefix.ends_with("]:")
                }) {
                    let start = span.start + index;
                    paths.insert(start, (start + path.len(), false));
                }
            }
            Event::Html(_) | Event::InlineHtml(_) => {
                let tag = &md[span.clone()];
                for (i, _) in tag.match_indices("public/") {
                    if !video_attribute(&tag[..i]) {
                        continue;
                    }
                    if let Some((url, _)) = tag[i..].split_once('"') {
                        let start = span.start + i;
                        paths.insert(start, (start + asset_path(url).len(), true));
                    }
                }
            }
            _ => {}
        }
    }

    let mut cx = WebContext::new();
    cx.set_request(static_assets::request());
    let mut offset = 0;
    for (start, (end, attr)) in paths {
        cx.write_md_prepared_static_str(&md[offset..start])?;
        let url = cx.url(&md[start..end]);
        if attr {
            url.render_attr_value(&mut cx)?;
        } else {
            cx.write_md_url(&url.try_to_string()?)?;
        }
        offset = end;
    }
    cx.write_md_prepared_static_str(&md[offset..])?;
    Ok(cx.into_output().into_string())
}

/// A compiled article has a section-specific HTML view and a published
/// Markdown body. Compute its token estimates once when registering the Page.
#[derive(Clone)]
pub(super) struct CompiledPage<C = ()> {
    page: &'static DocPage,
    description: &'static str,
    content: C,
    markdown_tokens: HeaderValue,
    original_tokens: HeaderValue,
}

impl<C> CompiledPage<C> {
    pub(super) fn new(page: &'static DocPage, fallback: &'static str, content: C) -> Self {
        Self {
            page,
            description: page.description.unwrap_or(fallback),
            content,
            markdown_tokens: token_count_header_value(page.markdown),
            original_tokens: token_count_header_value(page.article_html),
        }
    }

    pub(super) fn path_in(&self, section: &str) -> &'static str {
        match self.page.route_path.strip_prefix(section) {
            Some("") => "/",
            Some(path) if path.starts_with('/') => path,
            _ => panic!("article outside {section}: {}", self.page.route_path),
        }
    }
}

impl<L: DataLoader, B: WriteBuf, C: WebRenderSync<L, B>> WebRenderSync<L, B> for CompiledPage<C> {
    fn render_head(&self, cx: &mut WebContext<L, B>) -> impl proa_core::SyncHeadOperation {
        cx.response_mut().insert_header(
            HeaderName::from_static("x-markdown-tokens"),
            self.markdown_tokens.clone(),
        );
        cx.response_mut().insert_header(
            HeaderName::from_static("x-original-tokens"),
            self.original_tokens.clone(),
        );
        PageMeta {
            title: self.page.title,
            description: self.description,
            path: self.page.route_path,
        }
        .apply(cx)
    }

    fn render(self, cx: &mut WebContext<L, B>) -> Result<(), WriteError> {
        self.content.render(cx)
    }
}

impl<L: DataLoader, B: WriteBuf, C> MdRenderSync<L, B> for CompiledPage<C> {
    fn render_md(self, cx: &mut WebContext<L, B>) -> Result<(), WriteError> {
        // Already rendered and asset-resolved by the docs compiler and Collection.
        cx.write_md_prepared_static_str(self.page.markdown)
    }
}

/// Static paths win over these wildcards. Preserve the docs compiler's other
/// accepted spellings (trailing slashes, index.html and URL-encoded paths)
/// without duplicating the Page's HTML, Markdown or negotiation logic.
pub(super) fn other_paths(pages: Router) -> Router {
    Router::new()
        .route(routes::DOCS_ROOT_MARKDOWN, get(root_markdown))
        .route(routes::BLOG_ROOT_MARKDOWN, get(root_markdown))
        .route(routes::DOCS_PATTERN, get(other_path))
        .route(routes::BLOG_PATTERN, get(other_path))
        .layer(Extension(pages))
}

async fn root_markdown(Extension(pages): Extension<Router>, request: Request) -> Response {
    let (parts, _) = request.into_parts();
    let canonical = if parts.uri.path() == routes::DOCS_ROOT_MARKDOWN {
        routes::DOCS_MARKDOWN
    } else {
        routes::BLOG_MARKDOWN
    };
    dispatch_page(pages, canonical, parts).await
}

async fn other_path(
    Extension(pages): Extension<Router>,
    shell: Shell,
    Path(suffix): Path<String>,
    request: Request,
) -> Response {
    let (parts, _) = request.into_parts();
    let (docs, path) = if parts.uri.path().starts_with(routes::DOCS_PREFIX) {
        let path = collection_route_path(routes::DOCS, &suffix);
        if let Some(destination) = docs::proa_ui_redirect_url(&path) {
            return Redirect::permanent(&destination).into_response();
        }
        (docs::docs(), path)
    } else {
        (blog::docs(), collection_route_path(routes::BLOG, &suffix))
    };

    let canonical = if let Some(page) = docs.pages.iter().find(|page| page.markdown_path == path) {
        page.markdown_path
    } else if let Some(response) = proa_docs::render_static(docs, &path) {
        return docs_response_to_axum(response);
    } else if let Some(page) = docs.page_for_path(&path) {
        page.route_path
    } else {
        return not_found::handler(shell, parts.uri, parts.headers).await;
    };
    dispatch_page(pages, canonical, parts).await
}

// Only route constants or a path from the compiled catalog reach this router.
// It excludes the aliases and both wildcards, so dispatch cannot recurse.
async fn dispatch_page(pages: Router, canonical: &'static str, parts: Parts) -> Response {
    let mut request = Request::new(Body::empty());
    *request.uri_mut() = Uri::from_static(canonical);
    *request.method_mut() = parts.method;
    *request.headers_mut() = parts.headers;
    pages
        .oneshot(request)
        .await
        .expect("infallible Axum router")
}

fn docs_response_to_axum(response: DocsResponse) -> Response {
    (
        StatusCode::from_u16(response.status).unwrap_or(StatusCode::OK),
        [(CONTENT_TYPE, response.content_type)],
        response.body.into_owned(),
    )
        .into_response()
}

#[cfg(test)]
mod tests {
    use super::Article;
    use crate::app::docs::docs;
    #[test]
    fn article_assets_preserve_link_syntax_and_escape_queries_once() {
        let mut page = *docs().first_page().unwrap();
        page.article_html = r#"<a href="public/favicon.svg?a=1&amp;b=2#icon" title="Icon"><img src="public/favicon.svg" alt="Icon" /></a>"#;
        page.markdown = r##"[![Icon](<public/favicon.svg> "Icon")](public/favicon.svg?a=1&b=2#icon "View")
[First][logo] and [second][logo] and [query][with-query]

[logo]: <public/favicon.svg> "Brand"
[with-query]: <public/favicon.svg?a=1&amp;b=2> "public/favicon.svg"

`[Sample](public/favicon.svg)`

```md
![Sample](public/favicon.svg)
```
"##;
        let url = crate::static_assets::get().url("favicon.svg").unwrap();
        let article = Article::publish(&page).unwrap();
        assert!(article
            .html
            .contains(&format!(r#"href="{url}?a=1&amp;b=2#icon""#)));
        assert!(article.markdown.contains(&format!(
            r#"[![Icon](<{url}> "Icon")]({url}?a=1&b=2#icon "View")"#
        )));
        assert!(article
            .markdown
            .contains(&format!(r#"[logo]: <{url}> "Brand""#)));
        assert!(article.markdown.contains(&format!(
            r#"[with-query]: <{url}?a=1&amp;b=2> "public/favicon.svg""#
        )));
        assert_eq!(article.markdown.matches("public/favicon.svg").count(), 3);
        assert!(article.markdown.contains("`[Sample](public/favicon.svg)`"));
        assert!(article.markdown.contains("![Sample](public/favicon.svg)"));
    }
}
