// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

use axum::{
    body::{to_bytes, Body},
    http::{header, HeaderMap, Method, Request, StatusCode},
    Router,
};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use tower::ServiceExt;

async fn fetch(app: &Router, path: &str, accept: &str) -> (StatusCode, HeaderMap, String) {
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(path)
                .header(header::ACCEPT, accept)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let status = response.status();
    let headers = response.headers().clone();
    let body = to_bytes(response.into_body(), 4 * 1024 * 1024)
        .await
        .unwrap();
    (status, headers, String::from_utf8(body.to_vec()).unwrap())
}

#[tokio::test]
async fn legacy_docs_redirects_preserve_normalized_paths() {
    let app = super::app();
    let base = crate::data::site::UI_DOCS_URL;
    for (path, suffix) in [
        ("/docs/ui/", ""),
        ("/docs/ui/components/button/", "/components/button"),
        ("/docs/ui/components/button?tab=api", "/components/button"),
    ] {
        let (status, headers, _) = fetch(&app, path, "text/html").await;
        assert_eq!(status, StatusCode::PERMANENT_REDIRECT, "{path}");
        assert_eq!(headers[header::LOCATION], format!("{base}{suffix}"));
    }
    for path in ["/docs/ui/button%0A", "/docs/ui/button%3Ftab=api"] {
        let (status, headers, _) = fetch(&app, path, "text/html").await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{path}");
        assert!(!headers.contains_key(header::LOCATION));
    }
}

#[tokio::test]
async fn legacy_search_limits_get_and_post_by_unicode_characters() {
    let app = super::app();
    for (length, expected) in [(256, StatusCode::OK), (257, StatusCode::BAD_REQUEST)] {
        let query = "é".repeat(length);
        let mut url = reqwest::Url::parse("http://localhost/api/search").unwrap();
        url.query_pairs_mut().append_pair("q", &query);
        let path = format!("/api/search?{}", url.query().unwrap());
        assert_eq!(fetch(&app, &path, "application/json").await.0, expected);
        let response = app
            .clone()
            .oneshot(
                Request::post("/api/search")
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(serde_json::to_vec(&query).unwrap()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), expected);
    }
}

#[tokio::test]
async fn documentation_corpus_has_plain_text_and_public_caching() {
    let app = super::app();
    let (status, headers, body) = fetch(&app, "/llms-full.txt", "text/plain").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(headers[header::CONTENT_TYPE], "text/plain; charset=utf-8");
    assert_eq!(headers[header::CACHE_CONTROL], "public, max-age=300");
    let (status, _, docs_index) = fetch(&app, "/docs/llms.txt", "text/plain").await;
    assert_eq!(status, StatusCode::OK);
    let (status, _, sitemap) = fetch(&app, "/sitemap.xml", "*/*").await;
    assert_eq!(status, StatusCode::OK);
    let pages = super::app::docs::docs().pages;
    let public = pages.iter().filter(|page| !page.frontmatter.hidden);
    let mut indexed = 0;
    let mut retired = 0;
    let records: std::collections::HashSet<_> = body
        .lines()
        .filter_map(|line| line.strip_prefix("URL: "))
        .collect();
    for page in public {
        let listed = page.frontmatter.search != Some(false);
        assert_eq!(
            records.contains(page.route_path),
            listed,
            "corpus {}",
            page.route_path
        );
        assert_eq!(
            docs_index.contains(&format!("{})", page.markdown_path)),
            listed,
            "index {}",
            page.markdown_path
        );
        assert_eq!(
            sitemap.contains(&format!("{}</loc>", page.route_path)),
            listed,
            "sitemap {}",
            page.route_path
        );
        if listed {
            indexed += 1;
        } else {
            retired += 1;
            assert_eq!(
                fetch(&app, page.markdown_path, "*/*").await.0,
                StatusCode::OK,
                "direct {}",
                page.markdown_path
            );
        }
    }
    assert!(
        indexed > 0 && retired > 0,
        "exercise active and retired pages"
    );
}

#[tokio::test]
async fn collection_markdown_aliases_always_serve_the_markdown_index() {
    let app = super::app();
    for (alias, canonical) in [
        ("/docs.md", "/docs/index.md"),
        ("/blog.md", "/blog/index.md"),
    ] {
        let (canonical_status, _, canonical_body) = fetch(&app, canonical, "text/markdown").await;
        assert_eq!(canonical_status, StatusCode::OK, "{canonical}");
        assert!(!canonical_body.is_empty(), "{canonical}");
        for accept in ["text/html", "*/*", "text/markdown"] {
            let (alias_status, alias_headers, alias_body) = fetch(&app, alias, accept).await;
            assert_eq!(alias_status, StatusCode::OK, "{alias} ({accept})");
            assert!(
                alias_headers[header::CONTENT_TYPE]
                    .to_str()
                    .unwrap()
                    .starts_with("text/markdown"),
                "{alias} ({accept}) returned {:?}",
                alias_headers[header::CONTENT_TYPE]
            );
            assert_eq!(alias_body, canonical_body, "{alias} ({accept})");
        }
    }
}

#[tokio::test]
async fn public_page_layouts_render_their_expected_header_and_footer() {
    use crate::components::landing_shell::SiteFooter;
    use crate::data::routes;

    let app = super::app();
    let search = crate::static_assets::get().url("search.mjs").unwrap();
    let footer = proa_core::render_to_string(SiteFooter::default());
    for path in [
        routes::HOME,
        routes::DOCS,
        "/docs/guides/tutorial",
        routes::BLOG,
        routes::APPS,
        routes::TEAM,
        routes::BRAND,
        "/missing-page",
    ] {
        let (status, _, html) = fetch(&app, path, "text/html").await;
        assert_eq!(
            status,
            if path == "/missing-page" {
                StatusCode::NOT_FOUND
            } else {
                StatusCode::OK
            }
        );
        let docs = path == routes::DOCS || path.starts_with(routes::DOCS_PREFIX);
        assert_eq!(html.matches("data-site-header").count(), 1, "{path}");
        assert_eq!(
            html.matches("data-site-footer").count(),
            usize::from(!docs),
            "{path}"
        );
        let (_, after_main) = html.rsplit_once("</main>").unwrap();
        assert_eq!(after_main.starts_with(&footer), !docs, "{path}");
        let (_, header) = html.split_once("data-site-header").unwrap();
        let (header, after_header) = header.split_once("</header>").unwrap();
        if docs {
            let social_link = r#"data-component="social-link""#;
            assert!(header.contains(social_link), "{path}");
            assert!(!after_header.contains(social_link), "{path}");
        }
        assert_eq!(header.matches("data-search-open").count(), 1, "{path}");
        assert_eq!(header.matches("data-theme-toggle").count(), 1, "{path}");
        for destination in [routes::HOME, routes::DOCS, routes::BLOG, routes::APPS] {
            assert!(
                header.contains(&format!(r#"href="{destination}""#)),
                "{path}"
            );
        }
        let drawer_id = if docs {
            "docs-mobile-navigation"
        } else {
            "site-mobile-navigation"
        };
        let target = format!(r#"popovertarget="{drawer_id}""#);
        let id = format!(r#"id="{drawer_id}""#);
        assert_eq!(header.matches(&target).count(), 1, "{path}");
        assert_eq!(html.matches("data-site-drawer").count(), 1, "{path}");
        assert_eq!(after_header.matches(&id).count(), 1, "{path}");
        let (_, drawer) = after_header.split_once(&id).unwrap();
        let (drawer, _) = drawer.split_once("</aside>").unwrap();
        assert!(drawer.contains(r#"popover="auto""#), "{path}");
        assert!(drawer.contains(&target), "{path}");
        assert!(drawer.contains(r#"popovertargetaction="hide""#), "{path}");
        assert_eq!(drawer.matches("data-theme-toggle").count(), 1, "{path}");
        assert!(!drawer.contains("data-search-open"), "{path}");
        assert_eq!(
            html.matches(&format!(r#"src="{search}""#)).count(),
            1,
            "{path}"
        );
    }
}

#[tokio::test]
async fn marketing_drawer_exposes_site_and_social_links_without_nested_menus() {
    use crate::data::{routes, site};

    let app = super::app();
    let post = crate::app::blog::docs()
        .pages
        .iter()
        .find(|page| !page.frontmatter.hidden)
        .unwrap();
    for (path, current) in [
        (routes::HOME, None),
        (post.route_path, Some(routes::BLOG)),
        (routes::ECOSYSTEM, Some(routes::APPS)),
        (routes::DEVELOPER_TOOLS, Some(routes::DEVELOPER_TOOLS)),
    ] {
        let (_, _, html) = fetch(&app, path, "text/html").await;
        let (_, drawer) = html.split_once(r#"id="site-mobile-navigation""#).unwrap();
        let (drawer, _) = drawer.split_once("</aside>").unwrap();
        assert!(
            !drawer.contains(r#"data-component="docs-sidebar""#),
            "{path}"
        );
        assert!(!drawer.contains("data-dropdown-trigger"), "{path}");
        assert_eq!(
            html.matches(r#"id="site-ecosystem-links""#).count(),
            1,
            "{path}"
        );
        for destination in [
            routes::HOME,
            routes::DOCS,
            routes::BLOG,
            site::UI_URL,
            routes::APPS,
            routes::DEVELOPER_TOOLS,
            site::GITHUB_URL,
            site::DISCORD_URL,
            site::REDDIT_URL,
        ] {
            let href = format!(r#"href="{destination}""#);
            assert_eq!(drawer.matches(&href).count(), 1, "{path} → {destination}");
            let link = drawer
                .split_once(&href)
                .unwrap()
                .1
                .split_once('>')
                .unwrap()
                .0;
            assert_eq!(
                link.contains(r#"aria-current="location""#),
                current == Some(destination),
                "{path} → {destination}"
            );
        }
    }
}

#[tokio::test]
async fn docs_drawer_links_to_documentation_and_actions_use_the_pages_markdown() {
    use crate::data::routes;

    let app = super::app();
    let page = crate::app::docs::docs()
        .page_for_path("/docs/guides/tutorial")
        .unwrap();
    let (status, _, html) = fetch(&app, page.route_path, "text/html").await;
    assert_eq!(status, StatusCode::OK);

    let (_, drawer) = html.split_once(r#"id="docs-mobile-navigation""#).unwrap();
    let (drawer, _) = drawer.split_once("</aside>").unwrap();
    assert!(drawer.contains(r#"aria-label="Documentation""#));
    assert!(drawer.contains(&format!(r#"href="{}""#, page.route_path)));
    for link in drawer.split(r#"href=""#).skip(1) {
        let (href, _) = link.split_once('"').unwrap();
        assert!(
            href == routes::DOCS || href.starts_with(routes::DOCS_PREFIX),
            "{href}"
        );
    }
    assert!(drawer.contains("data-theme-toggle"));
    assert_eq!(html.matches("data-search-open").count(), 1);

    let (_, actions) = html
        .split_once(r#"data-component="docs-article-actions""#)
        .unwrap();
    let (actions, _) = actions.split_once("</div>").unwrap();
    assert_eq!(actions.matches("<a ").count(), 1);
    assert!(actions.contains(&format!(r#"href="{}""#, page.markdown_path)));
    assert!(actions.contains(&format!(
        r#"data-docs-markdown-src="{}""#,
        page.markdown_path
    )));
}

#[tokio::test]
async fn brand_kit_previews_and_downloads_use_the_same_published_files() {
    use crate::data::routes;

    let app = super::app();
    let (status, headers, html) = fetch(&app, routes::BRAND, "text/html").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(headers[header::VARY], "Accept");
    assert!(headers[header::LINK]
        .to_str()
        .unwrap()
        .contains(routes::BRAND_MARKDOWN));
    let origin = crate::utils::site_url::public_site_url();
    assert!(html.contains(&format!(
        r#"rel="canonical" href="{origin}{}""#,
        routes::BRAND
    )));
    assert!(html.contains(&format!(
        r#"type="text/markdown" href="{}""#,
        routes::BRAND_MARKDOWN
    )));

    let (status, headers, md) = fetch(&app, routes::BRAND, "text/markdown").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(headers[header::VARY], "Accept");
    assert_eq!(
        headers[header::CONTENT_TYPE],
        "text/markdown; charset=utf-8"
    );
    assert_eq!(md, fetch(&app, routes::BRAND_MARKDOWN, "*/*").await.2);

    let assets = crate::static_assets::get();
    for (file, mime) in [
        ("proa-logos.zip", "application/zip"),
        ("proa-logo.svg", "image/svg+xml"),
        ("proa-logo-on-dark.svg", "image/svg+xml"),
        ("proa-sailboat.svg", "image/svg+xml"),
        ("proa-sailboat-on-dark.svg", "image/svg+xml"),
        ("proa-logo.png", "image/png"),
        ("proa-logo-on-dark.png", "image/png"),
        ("proa-sailboat.png", "image/png"),
        ("proa-sailboat-on-dark.png", "image/png"),
    ] {
        let url = assets.url(&format!("brand/{file}")).unwrap();
        assert!(
            html.contains(&format!(r#"href="{url}" download="{file}""#)),
            "{file}"
        );
        assert!(md.contains(&format!("]({url})")), "{file}");
        if file.ends_with(".svg") {
            assert!(html.contains(&format!(r#"<img src="{url}""#)), "{file}");
        }
        let response = app
            .clone()
            .oneshot(Request::head(url).body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK, "{file}");
        assert_eq!(response.headers()[header::CONTENT_TYPE], mime, "{file}");
    }
}

#[tokio::test]
async fn articles_link_directly_to_catalog_assets_in_html_and_markdown() {
    let app = super::app();
    let assets = crate::static_assets::get();
    let post = "/blog/proa-0-5-0";
    let (_, _, html) = fetch(&app, post, "text/html").await;
    let (_, _, md) = fetch(&app, post, "text/markdown").await;
    for body in [&html, &md] {
        assert!(!body.contains("/static/blog/"));
        assert!(!body.contains("public/blog/"));
    }
    for file in ["quickstart", "page-metadata"] {
        let poster = assets
            .url(&format!("blog/proa-0-5/{file}-poster.png"))
            .unwrap();
        let video = assets
            .url(&format!("blog/proa-0-5/videos/{file}.mp4"))
            .unwrap();
        for body in [&html, &md] {
            assert!(body.contains(&format!(r#"poster="{poster}""#)));
            assert!(body.contains(&format!(r#"src="{video}""#)));
        }
        assert!(html.contains(&format!(r#"href="{video}""#)));
        assert!(md.contains(&format!("]({video})")));
    }
    for file in [
        "github-pr-render.png",
        "quickstart-replay.html",
        "file-trees.mdx",
    ] {
        let url = assets.url(&format!("blog/proa-0-5/{file}")).unwrap();
        assert!(html.contains(&format!(r#"href="{url}""#)));
        assert!(md.contains(&format!("]({url})")));
    }
    let diagram = assets.url("images/docs/nested-layouts.svg").unwrap();
    let route = "/docs/framework/routing";
    let (_, _, html) = fetch(&app, route, "text/html").await;
    let (_, _, md) = fetch(&app, &format!("{route}.md"), "*/*").await;
    assert!(html.contains(&format!(r#"<img src="{diagram}""#)));
    assert!(md.contains(&format!("]({diagram})")));
}

#[tokio::test]
async fn blog_videos_keep_the_same_bytes_for_cdn_fills_and_safari_range_requests() {
    let app = super::app();
    for file in ["quickstart.mp4", "page-metadata.mp4"] {
        let source = format!("blog/proa-0-5/videos/{file}");
        let url = crate::static_assets::get().url(&source).unwrap();
        let old = format!("/static/blog/proa-0-5/{file}");
        let (status, legacy, _) = fetch(&app, &old, "video/mp4").await;
        assert_eq!(status, StatusCode::TEMPORARY_REDIRECT);
        assert_eq!(legacy[header::LOCATION], url);

        // A CDN can fetch the full file with compression enabled even when
        // the browser requested just the first two bytes.
        let request = || Request::get(url).header(header::ACCEPT_ENCODING, "br, gzip");
        let full = app
            .clone()
            .oneshot(request().body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(full.status(), StatusCode::OK);
        let headers = full.headers();
        assert_eq!(headers[header::CONTENT_TYPE], "video/mp4");
        assert_eq!(headers[header::ACCEPT_RANGES], "bytes");
        assert!(!headers.contains_key(header::CONTENT_ENCODING));
        assert!(headers
            .get_all(header::CACHE_CONTROL)
            .iter()
            .any(|h| h == "no-transform"));
        let size = headers[header::CONTENT_LENGTH]
            .to_str()
            .unwrap()
            .parse::<usize>()
            .unwrap();
        let bytes = to_bytes(full.into_body(), size).await.unwrap();
        assert_eq!(bytes.len(), size);

        let probe = request()
            .header(header::RANGE, "bytes=0-1")
            .body(Body::empty())
            .unwrap();
        let partial = app.clone().oneshot(probe).await.unwrap();
        assert_eq!(partial.status(), StatusCode::PARTIAL_CONTENT);
        assert_eq!(
            partial.headers()[header::CONTENT_RANGE],
            format!("bytes 0-1/{size}")
        );
        assert_eq!(partial.headers()[header::CONTENT_LENGTH], "2");
        assert_eq!(to_bytes(partial.into_body(), 2).await.unwrap(), &bytes[..2]);
    }
}

#[tokio::test]
async fn blog_links_compiled_posts_and_negotiates_their_representations() {
    let app = super::app();
    let collection = crate::app::blog::docs();
    assert!(collection.pages.iter().any(|page| !page.frontmatter.hidden));
    let (status, headers, archive) = fetch(&app, "/blog", "text/html").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(headers[header::VARY], "Accept");
    assert!(archive.contains("data-component=\"blog-archive\""));
    assert!(archive.contains("href=\"/blog\" aria-current=\"location\""));
    let (_, _, archive_markdown) = fetch(&app, "/blog", "text/markdown").await;
    assert_eq!(
        archive_markdown,
        fetch(&app, "/blog/index.md", "*/*").await.2
    );

    let (_, _, sitemap) = fetch(&app, "/sitemap.xml", "*/*").await;
    for page in collection
        .pages
        .iter()
        .filter(|page| !page.frontmatter.hidden)
    {
        let href = format!("href=\"{}\"", page.route_path);
        assert!(archive.contains(&href));
        assert!(archive_markdown.contains(&format!("]({})", page.route_path)));
        assert_eq!(
            sitemap.contains(&format!("{}</loc>", page.route_path)),
            page.frontmatter.search != Some(false)
        );

        let (status, headers, article) = fetch(&app, page.route_path, "text/html").await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(headers[header::VARY], "Accept");
        assert!(headers[header::LINK]
            .to_str()
            .unwrap()
            .contains(page.markdown_path));
        assert!(article.contains("href=\"/blog\" aria-current=\"location\""));
        for item in page.toc {
            assert!(article.contains(&format!("href=\"#{}\"", item.id)));
        }
        assert_eq!(article.matches("<h1").count(), 1);
        assert!(article.contains("rel=\"canonical\""));
        assert!(article.contains(page.article_html));
        let (_, after_header_start) = article
            .split_once("<header class=\"blog-article-header\">")
            .unwrap();
        let (article_header, _) = after_header_start.split_once("</header>").unwrap();
        assert!(article_header.contains("<time datetime="));
        assert!(article_header.contains(&format!(
            "data-docs-markdown-src=\"{}\"",
            page.markdown_path
        )));

        let (_, headers, markdown) = fetch(&app, page.route_path, "text/markdown").await;
        assert_eq!(
            headers[header::CONTENT_TYPE],
            "text/markdown; charset=utf-8"
        );
        assert_eq!(markdown, page.markdown);
        assert_eq!(markdown, fetch(&app, page.markdown_path, "*/*").await.2);
    }

    for accept in ["text/html", "text/markdown"] {
        assert_eq!(
            fetch(&app, "/blog/missing-post", accept).await.0,
            StatusCode::NOT_FOUND
        );
    }
}

#[tokio::test]
async fn agent_index_opens_with_links_to_the_docs_index_and_quickstart() {
    let app = super::app();
    for path in ["/llms.txt", "/.well-known/llms.txt"] {
        for accept in ["text/markdown", "text/plain", "*/*"] {
            let (status, headers, body) = fetch(&app, path, accept).await;
            assert_eq!(status, StatusCode::OK);
            assert_eq!(headers[header::CONTENT_TYPE], "text/plain; charset=utf-8");
            let first_paragraph = body.split("\n\n").nth(1).unwrap();
            for target in ["/docs/llms.txt", "/docs.md"] {
                assert!(
                    first_paragraph.contains(&format!("]({target})")),
                    "{path} with {accept} should link to {target} immediately below the title"
                );
            }
        }
    }
}

#[tokio::test]
async fn homepage_negotiates_markdown_and_keeps_html_for_browsers() {
    let app = super::app();
    let (_, headers, html) = fetch(&app, "/", "text/html").await;
    assert!(headers[header::CONTENT_TYPE]
        .to_str()
        .unwrap()
        .starts_with("text/html"));
    assert_eq!(headers[header::VARY], "Accept");
    let (status, headers, markdown) = fetch(&app, "/", "text/markdown").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        headers[header::CONTENT_TYPE],
        "text/markdown; charset=utf-8"
    );
    assert_eq!(headers[header::VARY], "Accept");
    assert!(markdown.starts_with("# "));
    let title = markdown.lines().next().unwrap();
    assert!(!title.contains(r"\.") && !title.contains(r"\-"), "{title}");
    assert!(markdown.lines().any(|line| line == "```rust"));
    assert!(!markdown.contains("<html"));
    assert_eq!(markdown, fetch(&app, "/index.md", "*/*").await.2);
    assert_eq!(markdown, fetch(&app, "/llms.txt", "*/*").await.2);
    assert_eq!(
        markdown,
        fetch(&app, "/.well-known/llms.txt", "*/*").await.2
    );
    assert_eq!(markdown, fetch(&app, "/?mode=agent", "text/html").await.2);
    assert_eq!(
        html,
        fetch(&app, "/", "text/markdown;q=0, text/html").await.2
    );
}

#[tokio::test]
async fn tool_openapi_advertises_only_typed_json_reads() {
    let app = super::app();
    let spec: Value =
        serde_json::from_str(&fetch(&app, "/openapi.json", "application/json").await.2).unwrap();
    let paths = spec["paths"].as_object().unwrap();
    assert_eq!(paths.len(), 4);
    let mut ids = std::collections::HashSet::new();
    for item in paths.values() {
        for (method, operation) in item.as_object().unwrap() {
            assert_eq!(method, "get");
            assert!(ids.insert(operation["operationId"].as_str().unwrap()));
            assert!(
                operation["responses"]["200"]["content"]["application/json"]["schema"].is_object()
            );
        }
    }
    assert_eq!(ids.len(), 4);
    assert!(paths.contains_key("/api/v1/search"));
    assert!(paths.contains_key("/api/v1/docs/page"));
    assert_eq!(
        fetch(&app, "/openapi/site.json", "*/*").await.0,
        StatusCode::OK
    );
}

#[tokio::test]
async fn section_indexes_only_link_their_public_documentation() {
    let app = super::app();
    for prefix in ["/docs/framework", "/docs/rsjs"] {
        let (status, _, index) = fetch(&app, &format!("{prefix}/llms.txt"), "text/plain").await;
        assert_eq!(status, StatusCode::OK);
        let expected = crate::app::docs::docs().pages.iter().filter(|page| {
            !page.frontmatter.hidden
                && page.frontmatter.search != Some(false)
                && (page.route_path == prefix
                    || page
                        .route_path
                        .strip_prefix(prefix)
                        .is_some_and(|tail| tail.starts_with('/')))
        });
        let mut count = 0;
        for page in expected {
            assert!(index.contains(page.markdown_path));
            count += 1;
        }
        assert!(count > 1);
        assert_eq!(index.matches("\n- [").count(), count);
    }
}

#[tokio::test]
async fn discovery_links_resolve_and_do_not_advertise_hidden_docs() {
    let app = super::app();
    let origin = super::utils::site_url::public_site_url();
    for path in ["/llms.txt", "/docs/llms.txt"] {
        let (status, headers, body) = fetch(&app, path, "*/*").await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(headers[header::CONTENT_TYPE], "text/plain; charset=utf-8");
        assert!(body.starts_with("# "));
        assert!(body.len() < 30_000);
        for link in body
            .split("](")
            .skip(1)
            .filter_map(|part| part.split_once(')').map(|p| p.0))
            .filter_map(|url| {
                url.strip_prefix(origin)
                    .or_else(|| url.starts_with('/').then_some(url))
            })
            .map(|path| path.split('#').next().unwrap())
        {
            assert_eq!(
                fetch(&app, link, "*/*").await.0,
                StatusCode::OK,
                "{path}: {link}"
            );
        }
        for hidden in super::app::docs::docs()
            .pages
            .iter()
            .filter(|page| page.frontmatter.hidden)
        {
            assert!(!body.contains(hidden.markdown_path));
        }
    }
    let catalog: Value =
        serde_json::from_str(&fetch(&app, "/.well-known/ard.json", "*/*").await.2).unwrap();
    assert_eq!(catalog["specVersion"], "1.0");
    for entry in catalog["entries"].as_array().unwrap() {
        assert!(entry["identifier"]
            .as_str()
            .unwrap()
            .starts_with("urn:air:proa.so:"));
        let path = entry["url"].as_str().unwrap().strip_prefix(origin).unwrap();
        assert_eq!(fetch(&app, path, "*/*").await.0, StatusCode::OK);
    }
    let skills: Value = serde_json::from_str(
        &fetch(&app, "/.well-known/agent-skills/index.json", "*/*")
            .await
            .2,
    )
    .unwrap();
    assert_eq!(
        skills["$schema"],
        "https://schemas.agentskills.io/discovery/0.2.0/schema.json"
    );
    for skill in skills["skills"].as_array().unwrap() {
        let path = skill["url"].as_str().unwrap().strip_prefix(origin).unwrap();
        let (status, _, body) = fetch(&app, path, "*/*").await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(skill["type"], "skill-md");
        let digest = skill["digest"]
            .as_str()
            .unwrap()
            .strip_prefix("sha256:")
            .unwrap();
        assert_eq!(digest.len(), 64);
        let decoded = (0..64)
            .step_by(2)
            .map(|i| u8::from_str_radix(&digest[i..i + 2], 16).unwrap())
            .collect::<Vec<_>>();
        assert_eq!(decoded, Sha256::digest(body.as_bytes()).to_vec());
        assert!(body.contains(&format!("name: {}", skill["name"].as_str().unwrap())));
    }
}

#[tokio::test]
async fn api_catalog_supports_head_discovery_and_links_to_a_working_api() {
    let app = super::app();
    let (status, headers, body) = fetch(&app, "/.well-known/api-catalog", "*/*").await;
    assert_eq!(status, StatusCode::OK);
    let link = headers[header::LINK].to_str().unwrap();
    assert!(link.contains("rel=\"api-catalog\""));
    assert!(link.contains("</.well-known/api-catalog>"));
    let catalog: Value = serde_json::from_str(&body).unwrap();
    let url = catalog["linkset"][0]["item"][0]["href"].as_str().unwrap();
    let path = url
        .strip_prefix(super::utils::site_url::public_site_url())
        .unwrap();
    assert_eq!(
        fetch(&app, path, "application/json").await.0,
        StatusCode::OK
    );

    let response = app
        .oneshot(
            Request::builder()
                .method(Method::HEAD)
                .uri("/.well-known/api-catalog")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers()[header::LINK], headers[header::LINK]);
    assert!(to_bytes(response.into_body(), 1024)
        .await
        .unwrap()
        .is_empty());
}

#[tokio::test]
async fn public_discovery_supports_browser_reads_and_conditional_request_preflights() {
    let app = super::app();
    for path in [
        "/index.md",
        "/.well-known/ard.json",
        "/.well-known/ai-catalog.json",
        "/.well-known/api-catalog",
        "/openapi.json",
        "/.well-known/agent-skills/index.json",
        "/.well-known/agent-skills/proa-component/SKILL.md",
        "/mcp/server-card",
    ] {
        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri(path)
                    .header(header::ORIGIN, "https://client.example")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK, "{path}");
        assert_eq!(response.headers()[header::ACCESS_CONTROL_ALLOW_ORIGIN], "*");
        assert!(!response
            .headers()
            .contains_key(header::ACCESS_CONTROL_ALLOW_CREDENTIALS));
        assert!(response.headers()[header::ACCESS_CONTROL_EXPOSE_HEADERS]
            .to_str()
            .unwrap()
            .split(',')
            .any(|name| name.trim().eq_ignore_ascii_case("link")));

        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::OPTIONS)
                    .uri(path)
                    .header(header::ORIGIN, "https://client.example")
                    .header(header::ACCESS_CONTROL_REQUEST_METHOD, "GET")
                    .header(header::ACCESS_CONTROL_REQUEST_HEADERS, "if-none-match")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK, "OPTIONS {path}");
        assert_eq!(response.headers()[header::ACCESS_CONTROL_ALLOW_ORIGIN], "*");
        assert!(response.headers()[header::ACCESS_CONTROL_ALLOW_HEADERS]
            .to_str()
            .unwrap()
            .contains("if-none-match"));
        assert_eq!(
            response.headers()[header::ACCESS_CONTROL_ALLOW_METHODS],
            "GET,HEAD"
        );
    }
}

#[tokio::test]
async fn generated_contracts_keep_operation_ids_errors_and_resolvable_schemas() {
    fn check_refs(value: &Value, root: &Value) {
        match value {
            Value::Object(object) => {
                if let Some(reference) = object.get("$ref").and_then(Value::as_str) {
                    let pointer = reference.strip_prefix('#').expect("local schema reference");
                    assert!(
                        root.pointer(pointer).is_some(),
                        "unresolved reference: {reference}"
                    );
                }
                for child in object.values() {
                    check_refs(child, root);
                }
            }
            Value::Array(array) => {
                for child in array {
                    check_refs(child, root);
                }
            }
            _ => {}
        }
    }

    let app = super::app();
    let spec: Value = serde_json::from_str(
        &fetch(&app, "/openapi/site.json", "application/json")
            .await
            .2,
    )
    .unwrap();
    assert_eq!(spec["openapi"], "3.1.0");
    assert!(spec["externalDocs"]["description"].is_string());
    for (path, tag, operation) in [
        ("/", "home", "getHomePage"),
        ("/team", "team", "getTeamPage"),
        ("/team.md", "team", "getTeamMarkdown"),
        ("/brand", "brand", "getBrandKit"),
        ("/brand.md", "brand", "getBrandKitMarkdown"),
    ] {
        let get = &spec["paths"][path]["get"];
        assert_eq!(get["operationId"], operation, "{path}");
        assert_eq!(get["tags"], serde_json::json!([tag]), "{path}");
        let types = &get["responses"]["200"]["content"];
        assert!(types.get("text/markdown").is_some(), "{path}");
        assert_eq!(
            types.get("text/html").is_some(),
            !path.ends_with(".md"),
            "{path}"
        );
    }
    for path in spec["paths"].as_object().unwrap().values() {
        for operation in path.as_object().unwrap().values() {
            if let Some(responses) = operation["responses"].as_object() {
                for response in responses.values() {
                    if response.get("$ref").is_none() {
                        assert!(
                            response["description"].is_string(),
                            "OpenAPI 3.1 requires response descriptions"
                        );
                    }
                }
            }
        }
    }
    assert_eq!(
        spec["paths"]["/api/search"]["post"]["requestBody"]["content"]["application/json"]
            ["schema"]["type"],
        "string"
    );
    let params = spec["paths"]["/api/search"]["get"]["parameters"]
        .as_array()
        .unwrap();
    let query = params.iter().find(|param| param["name"] == "q").unwrap();
    assert_eq!(query["schema"]["maxLength"], 256);
    check_refs(&spec, &spec);
    for (path, method, operation_id) in [
        ("/api/v1/search", "get", "searchDocs"),
        ("/api/v1/docs", "get", "listDocs"),
        ("/api/v1/docs/page", "get", "getDoc"),
        ("/api/search", "get", "searchProaDocumentation"),
        ("/api/search", "post", "searchProaDocumentationPost"),
    ] {
        let operation = &spec["paths"][path][method];
        assert_eq!(operation["operationId"], operation_id);
        assert!(operation["description"].is_string());
        for status in ["200", "400", "404", "405", "429"] {
            assert!(operation["responses"][status]["headers"]["RateLimit"].is_object());
        }
        assert!(operation["responses"]["429"]["headers"]["Retry-After"].is_object());
        assert!(operation["responses"]["429"]["content"]["application/problem+json"].is_object());
    }
    // Axum's legacy extractor errors differ from the typed v1 problem response.
    for (path, content_type) in [
        ("/api/v1/search", "application/problem+json"),
        ("/api/search", "text/plain"),
    ] {
        assert!(
            spec["paths"][path]["get"]["responses"]["400"]["content"][content_type].is_object()
        );
    }
    let tools = rpc(&app, "tools/list", json!({})).await;
    for tool in tools["result"]["tools"].as_array().unwrap() {
        let input = &tool["inputSchema"];
        assert_eq!(input["additionalProperties"], false);
        check_refs(input, input);
        check_refs(&tool["outputSchema"], &tool["outputSchema"]);
        if tool["name"] == "search_docs" {
            let required = |schema: &Value| {
                schema["required"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|field| field.as_str().unwrap().to_owned())
                    .collect::<std::collections::BTreeSet<_>>()
            };
            assert_eq!(
                required(&tool["outputSchema"]),
                required(&spec["components"]["schemas"]["DocumentList"])
            );
        }
    }
}

#[tokio::test]
async fn retired_documents_are_readable_but_not_searchable_over_http_or_mcp() {
    let app = super::app();
    let retired: Vec<_> = super::app::docs::docs()
        .pages
        .iter()
        .filter(|page| !page.frontmatter.hidden && page.frontmatter.search == Some(false))
        .collect();
    assert!(
        !retired.is_empty(),
        "exercise the compiled retired-guide fixtures"
    );
    for page in retired {
        let mut query = reqwest::Url::parse("http://localhost/").unwrap();
        query
            .query_pairs_mut()
            .append_pair("q", page.title)
            .append_pair("limit", "50");
        let response: Value = serde_json::from_str(
            &fetch(
                &app,
                &format!("/api/v1/search?{}", query.query().unwrap()),
                "application/json",
            )
            .await
            .2,
        )
        .unwrap();
        assert!(response["results"]
            .as_array()
            .unwrap()
            .iter()
            .all(|doc| doc["path"] != page.route_path));
        let tools = rpc(
            &app,
            "tools/call",
            json!({"name":"search_docs", "arguments":{"q":page.title,"limit":50}}),
        )
        .await;
        assert!(tools["result"]["structuredContent"]["results"]
            .as_array()
            .unwrap()
            .iter()
            .all(|doc| doc["path"] != page.route_path));
        let legacy: Value = serde_json::from_str(
            &fetch(
                &app,
                &format!("/api/search?{}", query.query().unwrap()),
                "application/json",
            )
            .await
            .2,
        )
        .unwrap();
        assert!(legacy["results"]
            .as_array()
            .unwrap()
            .iter()
            .all(|doc| doc["url"] != page.route_path));
        // Search exclusion is not access control: an existing link still works.
        assert_eq!(
            fetch(&app, page.markdown_path, "text/markdown").await.0,
            StatusCode::OK
        );
    }
}

#[tokio::test]
async fn rest_search_pagination_retrieval_and_errors_match_the_contract() {
    let app = super::app();
    let (status, headers, body) =
        fetch(&app, "/api/v1/search?q=render&limit=2", "application/json").await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(headers[header::CACHE_CONTROL], "no-store");
    assert!(headers.contains_key("ratelimit"));
    let first: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(first["results"].as_array().unwrap().len(), 2);
    let cursor = first["next_cursor"].as_str().unwrap();
    let next: Value = serde_json::from_str(
        &fetch(
            &app,
            &format!("/api/v1/search?q=render&limit=2&cursor={cursor}"),
            "application/json",
        )
        .await
        .2,
    )
    .unwrap();
    assert_ne!(first["results"][0]["path"], next["results"][0]["path"]);
    let path = first["results"][0]["path"].as_str().unwrap();
    let page: Value = serde_json::from_str(
        &fetch(
            &app,
            &format!("/api/v1/docs/page?path={path}"),
            "application/json",
        )
        .await
        .2,
    )
    .unwrap();
    let markdown_path = first["results"][0]["markdown_url"].as_str().unwrap();
    assert_eq!(
        page["markdown"],
        fetch(&app, markdown_path, "text/markdown").await.2
    );
    for (path, expected) in [
        ("/api/v1/search", StatusCode::BAD_REQUEST),
        ("/api/v1/search?q=%20", StatusCode::BAD_REQUEST),
        ("/api/v1/search?q=render&limit=0", StatusCode::BAD_REQUEST),
        ("/api/v1/search?q=render&limit=abc", StatusCode::BAD_REQUEST),
        ("/api/v1/docs?limit=51", StatusCode::BAD_REQUEST),
        ("/api/v1/docs?cursor=invalid", StatusCode::BAD_REQUEST),
        (
            "/api/v1/docs/page?path=https://example.org/",
            StatusCode::NOT_FOUND,
        ),
        ("/api/v1/docs/page?path=/etc/passwd", StatusCode::NOT_FOUND),
        ("/api/v1/missing", StatusCode::NOT_FOUND),
        ("/api/v1/exports", StatusCode::NOT_FOUND),
    ] {
        let (status, headers, body) = fetch(&app, path, "application/json").await;
        assert_eq!(status, expected, "{path}: {body}");
        assert_eq!(headers[header::CONTENT_TYPE], "application/problem+json");
        let problem: Value = serde_json::from_str(&body).unwrap();
        assert_eq!(problem["status"], expected.as_u16());
        assert!(problem["detail"].is_string());
    }
}

#[tokio::test]
async fn missing_pages_preserve_404_with_useful_markdown() {
    let app = super::app();
    for path in [
        "/does-not-exist",
        "/docs/does-not-exist",
        "/docs/does-not-exist.md",
        "/does-not-exist.md",
    ] {
        let (status, headers, body) = fetch(&app, path, "text/markdown").await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(
            headers[header::CONTENT_TYPE],
            "text/markdown; charset=utf-8"
        );
        assert!(body.contains("](/llms.txt)"));
        assert_eq!(headers[header::VARY], "Accept");

        let (status, headers, _) = fetch(&app, path, "text/html").await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(headers[header::VARY], "Accept");
        let expected_type = if path.ends_with(".md") {
            "text/markdown; charset=utf-8"
        } else {
            "text/html; charset=utf-8"
        };
        assert_eq!(headers[header::CONTENT_TYPE], expected_type);
    }
}

#[tokio::test]
async fn rest_method_errors_and_missing_routes_have_distinct_typed_responses() {
    let app = super::app();
    for (path, status) in [
        ("/api", StatusCode::METHOD_NOT_ALLOWED),
        ("/api/v1", StatusCode::METHOD_NOT_ALLOWED),
        ("/api/v1/search", StatusCode::METHOD_NOT_ALLOWED),
        ("/api/v1/docs", StatusCode::METHOD_NOT_ALLOWED),
        ("/api/v1/docs/page", StatusCode::METHOD_NOT_ALLOWED),
        ("/api/v1/missing", StatusCode::NOT_FOUND),
        ("/api/v1/exports", StatusCode::NOT_FOUND),
        ("/api/missing", StatusCode::NOT_FOUND),
    ] {
        for method in [Method::POST, Method::PUT, Method::DELETE] {
            let response = app
                .clone()
                .oneshot(
                    Request::builder()
                        .method(method.clone())
                        .uri(path)
                        .body(Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(response.status(), status, "{method} {path}");
            assert_eq!(
                response.headers()[header::CONTENT_TYPE],
                "application/problem+json"
            );
            if status == StatusCode::METHOD_NOT_ALLOWED {
                let allowed = response.headers()[header::ALLOW].to_str().unwrap();
                let methods: std::collections::HashSet<_> = allowed.split(',').collect();
                let expected: std::collections::HashSet<_> = ["GET", "HEAD"].into_iter().collect();
                assert_eq!(methods, expected);
            }
            let body = to_bytes(response.into_body(), 4096).await.unwrap();
            let problem: Value = serde_json::from_slice(&body).unwrap();
            assert_eq!(problem["status"], status.as_u16());
        }
    }
}

async fn rpc(app: &Router, method: &str, params: Value) -> Value {
    let origin = super::utils::site_url::public_site_url();
    let host = origin.split_once("://").unwrap().1;
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/mcp")
                .header(header::HOST, host)
                .header(header::CONTENT_TYPE, "application/json")
                .header(header::ACCEPT, "application/json, text/event-stream")
                .header("mcp-protocol-version", "2025-06-18")
                .body(Body::from(
                    json!({"jsonrpc":"2.0","id":1,"method":method,"params":params}).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    let bytes = to_bytes(response.into_body(), 4 * 1024 * 1024)
        .await
        .unwrap();
    serde_json::from_slice(&bytes)
        .unwrap_or_else(|_| panic!("Non-JSON MCP response: {}", String::from_utf8_lossy(&bytes)))
}

#[tokio::test]
async fn mcp_initializes_lists_searches_reads_and_rejects_invalid_inputs() {
    let app = super::app();
    let initialized = rpc(&app, "initialize", json!({"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"test","version":"1"}})).await;
    let (status, headers, card) =
        fetch(&app, "/mcp/server-card", "application/mcp-server-card+json").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        headers[header::CONTENT_TYPE],
        "application/mcp-server-card+json; charset=utf-8"
    );
    let card: Value = serde_json::from_str(&card).unwrap();
    let registry_manifest: Value = serde_json::from_str(include_str!("../server.json")).unwrap();
    assert_eq!(
        registry_manifest["version"], initialized["result"]["serverInfo"]["version"],
        "the published MCP manifest must describe the running server version"
    );
    for field in ["name", "version", "title", "description", "websiteUrl"] {
        assert!(card[field].is_string(), "{field}");
        assert_eq!(
            initialized["result"]["serverInfo"][field], card[field],
            "{field}: {initialized}"
        );
    }
    let tools = rpc(&app, "tools/list", json!({})).await;
    let tools = tools["result"]["tools"].as_array().unwrap();
    assert_eq!(tools.len(), 2);
    for tool in tools {
        assert_eq!(tool["annotations"]["readOnlyHint"], true);
        assert_eq!(tool["annotations"]["openWorldHint"], false);
        assert_eq!(tool["outputSchema"]["type"], "object");
    }
    let results = rpc(
        &app,
        "tools/call",
        json!({"name":"search_docs","arguments":{"q":"streaming","limit":2}}),
    )
    .await;
    let doc = &results["result"]["structuredContent"]["results"][0];
    assert!(doc["path"].is_string(), "{results}");
    let page = rpc(
        &app,
        "tools/call",
        json!({"name":"get_doc","arguments":{"path":doc["path"]}}),
    )
    .await;
    assert!(
        page["result"]["structuredContent"]["markdown"]
            .as_str()
            .unwrap()
            .len()
            > 100
    );
    let resources = rpc(&app, "resources/list", json!({})).await;
    assert_eq!(
        resources["result"]["resources"].as_array().unwrap().len(),
        50
    );
    let resource = &resources["result"]["resources"][0];
    assert_eq!(resource["mimeType"], "text/markdown");
    let read = rpc(&app, "resources/read", json!({"uri":resource["uri"]})).await;
    assert_eq!(read["result"]["contents"][0]["mimeType"], "text/markdown");
    for args in [
        json!({}),
        json!({"path":"/etc/passwd"}),
        json!({"path":"https://example.com/"}),
    ] {
        let error = rpc(
            &app,
            "tools/call",
            json!({"name":"get_doc","arguments":args}),
        )
        .await;
        assert_eq!(error["result"]["isError"], true, "{error}");
    }
    assert!(rpc(&app, "does/not/exist", json!({})).await["error"].is_object());
    assert!(rpc(
        &app,
        "resources/read",
        json!({"uri":"https://example.com/docs"})
    )
    .await["error"]
        .is_object());
}

#[tokio::test]
async fn mcp_enforces_host_origin_and_body_limits() {
    let app = super::app();
    let origin = super::utils::site_url::public_site_url();
    let host = origin.split_once("://").unwrap().1;
    let body = r#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#;
    let oversized = " ".repeat(16 * 1024 + 1);
    for (request_host, request_origin, body, status) in [
        (
            host,
            Some("https://untrusted.example"),
            body,
            StatusCode::FORBIDDEN,
        ),
        ("untrusted.example", None, body, StatusCode::FORBIDDEN),
        (host, Some(origin), body, StatusCode::OK),
        (host, None, body, StatusCode::OK),
        (
            host,
            None,
            oversized.as_str(),
            StatusCode::PAYLOAD_TOO_LARGE,
        ),
    ] {
        let mut request = Request::builder()
            .method(Method::POST)
            .uri("/mcp")
            .header(header::HOST, request_host)
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::ACCEPT, "application/json, text/event-stream")
            .header("mcp-protocol-version", "2025-06-18");
        if let Some(origin) = request_origin {
            request = request.header(header::ORIGIN, origin);
        }
        let response = app
            .clone()
            .oneshot(request.body(Body::from(body.to_owned())).unwrap())
            .await
            .unwrap();
        assert_eq!(
            response.status(),
            status,
            "host {request_host}, origin {request_origin:?}"
        );
    }
}
