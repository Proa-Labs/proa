// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

use std::{borrow::Cow, collections::BTreeMap, sync::OnceLock};

use axum::{
    http::{header::CONTENT_TYPE, header::LINK, header::VARY, HeaderMap, HeaderValue, StatusCode},
    response::{IntoResponse, Response},
};
use proa_core::{shared::attr_value::AttrValue, StaticRaw, WebContext, WebRenderSync, WriteError};
use proa_docs::{DocPage, Docs, DocsResponse};
use pulldown_cmark::{Event, Options, Parser, Tag};

use crate::{
    components::docs::DocsPageView,
    layout::{render_docs_page, PageMeta},
    static_assets,
    utils::http::{accepts_markdown, insert_estimated_token_headers},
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

pub(crate) fn response_for_collection_path(
    docs: &'static Docs,
    path: &str,
    label: &'static str,
    request_headers: &HeaderMap,
) -> Response {
    collection_response(docs, path, request_headers, |page| {
        render_docs_page(
            PageMeta {
                title: page.title,
                description: page.description.unwrap_or(docs.config.site_name),
                path: page.route_path,
            },
            DocsPageView { docs, page, label },
        )
        .into_response()
    })
}

pub(crate) fn collection_response(
    docs: &'static Docs,
    path: &str,
    request_headers: &HeaderMap,
    render_html: impl FnOnce(&'static DocPage) -> Response,
) -> Response {
    if let Some(response) = proa_docs::render_static(docs, path) {
        let mut response = docs_response_to_axum(response);
        if let Some(page) = page_for_markdown_path(docs, path) {
            insert_page_token_headers(&mut response, page);
        }
        return response;
    }

    let Some(page) = docs.page_for_path(path) else {
        if accepts_markdown(request_headers) || path.ends_with(".md") {
            return crate::endpoints::not_found::markdown();
        }
        return crate::endpoints::not_found::html();
    };

    if accepts_markdown(request_headers) {
        return negotiated_markdown_response(page);
    }

    let mut response = render_html(page);
    response
        .headers_mut()
        .insert(VARY, HeaderValue::from_static("Accept"));
    insert_alternate_markdown_link(&mut response, page.markdown_path);
    insert_page_token_headers(&mut response, page);
    response
}

/// Advertise the Markdown representation of an HTML docs page.
///
/// Style guide 11.2: the site already emits `rel="service-desc"` for OpenAPI,
/// so an agent can discover the API but not the readable source of the page it
/// just fetched. `rel="alternate"` closes that gap without a second request.
pub(crate) fn insert_alternate_markdown_link(response: &mut Response, markdown_path: &str) {
    let value = format!("<{markdown_path}>; rel=\"alternate\"; type=\"text/markdown\"");
    if let Ok(value) = HeaderValue::from_str(&value) {
        response.headers_mut().append(LINK, value);
    }
}

fn page_for_markdown_path(docs: &'static Docs, path: &str) -> Option<&'static DocPage> {
    docs.pages.iter().find(|page| page.markdown_path == path)
}

fn docs_response_to_axum(response: DocsResponse) -> Response {
    (
        StatusCode::from_u16(response.status).unwrap_or(StatusCode::OK),
        [(CONTENT_TYPE, response.content_type)],
        response.body.into_owned(),
    )
        .into_response()
}

fn negotiated_markdown_response(page: &'static DocPage) -> Response {
    let mut response = (
        StatusCode::OK,
        [
            (CONTENT_TYPE, "text/markdown; charset=utf-8"),
            (VARY, "Accept"),
        ],
        page.markdown,
    )
        .into_response();

    insert_page_token_headers(&mut response, page);
    response
}

fn insert_page_token_headers(response: &mut Response, page: &DocPage) {
    insert_estimated_token_headers(response.headers_mut(), page.markdown, page.article_html);
}

#[cfg(test)]
mod tests {
    use super::{response_for_collection_path, Article};
    use crate::pages::docs::docs;
    use axum::http::{header::ACCEPT, header::CONTENT_TYPE, HeaderMap, HeaderValue};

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

    #[test]
    fn page_representations_include_negotiation_and_token_metadata() {
        let html = response_for_collection_path(docs(), "/docs", "Docs", &HeaderMap::new());
        assert_eq!(html.headers()[CONTENT_TYPE], "text/html; charset=utf-8");
        assert_eq!(html.headers()["vary"], "Accept");
        assert!(html.headers().contains_key("x-markdown-tokens"));
        assert!(html.headers().contains_key("x-original-tokens"));

        let mut request_headers = HeaderMap::new();
        request_headers.insert(ACCEPT, HeaderValue::from_static("text/markdown"));
        let markdown = response_for_collection_path(docs(), "/docs", "Docs", &request_headers);
        assert_eq!(
            markdown.headers()[CONTENT_TYPE],
            "text/markdown; charset=utf-8"
        );
        assert!(markdown.headers().contains_key("x-markdown-tokens"));
        assert!(markdown.headers().contains_key("x-original-tokens"));

        let page = docs().find_page("").expect("docs index");
        let direct_markdown =
            response_for_collection_path(docs(), page.markdown_path, "Docs", &HeaderMap::new());
        assert_eq!(
            direct_markdown.headers()[CONTENT_TYPE],
            "text/markdown; charset=utf-8"
        );
        assert!(direct_markdown.headers().contains_key("x-markdown-tokens"));
        assert!(direct_markdown.headers().contains_key("x-original-tokens"));
    }
}
