// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

use axum::{
    body::{to_bytes, Body},
    http::{header, HeaderMap, Request, StatusCode},
    response::Response,
    Router,
};
use tower::ServiceExt;

use super::{blog, docs};
use crate::data::routes;

async fn get(app: &Router, path: &str, accept: &str, user_agent: &str) -> Response {
    let request = Request::get(path)
        .header(header::ACCEPT, accept)
        .header(header::USER_AGENT, user_agent)
        .body(Body::empty())
        .unwrap();
    app.clone().oneshot(request).await.unwrap()
}

async fn text(response: Response) -> String {
    let body = to_bytes(response.into_body(), 4 * 1024 * 1024)
        .await
        .unwrap();
    String::from_utf8(body.to_vec()).unwrap()
}

fn check_estimates(headers: &HeaderMap, page: &proa_docs::DocPage) {
    for (key, source) in [
        ("x-markdown-tokens", page.markdown),
        ("x-original-tokens", page.article_html),
    ] {
        let count = source
            .chars()
            .filter(|c| !c.is_whitespace())
            .count()
            .div_ceil(4);
        assert_eq!(headers[key], count.to_string(), "{}", page.route_path);
    }
}

fn check_article_boundary(html: &str, page: &proa_docs::DocPage) {
    let path = page.route_path;
    let start = "<!--email_off-->";
    let end = "<!--/email_off-->";
    assert_eq!(html.matches(start).count(), 1, "{path}");
    assert_eq!(html.matches(end).count(), 1, "{path}");
    let (_, rest) = html.split_once(start).unwrap();
    let (article, _) = rest.split_once(end).unwrap();
    assert_eq!(article, page.article_html, "{path}");
}

#[tokio::test]
async fn install_commands_are_protected_in_html_for_clients_without_javascript() {
    let app = crate::app();
    for path in [
        "/docs/framework/page-router",
        "/docs/framework/data-loading",
        "/docs/api",
    ] {
        let page = docs::docs().page_for_path(path).unwrap();
        for agent in ["curl/8.0", "GPTBot/1.4"] {
            let response = get(&app, path, "*/*", agent).await;
            assert_eq!(response.status(), StatusCode::OK, "{path} {agent}");
            assert_eq!(
                response.headers()[header::CONTENT_TYPE],
                "text/html; charset=utf-8"
            );
            check_article_boundary(&text(response).await, page);
        }
    }
}

#[tokio::test]
async fn every_compiled_page_keeps_its_public_urls_body_and_token_counts() {
    let app = crate::app();
    for page in docs::docs().pages.iter().chain(blog::docs().pages) {
        let response = get(&app, page.route_path, "text/html", "Browser").await;
        assert_eq!(response.status(), StatusCode::OK, "{}", page.route_path);
        assert_eq!(response.headers()[header::VARY], "Accept");
        assert!(response.headers()[header::LINK]
            .to_str()
            .unwrap()
            .starts_with(&format!("<{}>;", page.markdown_path)));
        check_estimates(response.headers(), page);
        let html = text(response).await;
        if docs::docs().page_for_path(page.route_path).is_some() {
            check_article_boundary(&html, page);
        } else {
            assert!(!html.contains("<!--email_off-->"), "{}", page.route_path);
            assert!(!html.contains("<!--/email_off-->"), "{}", page.route_path);
        }
        assert_eq!(html.matches("<title>").count(), 1, "{}", page.route_path);
        assert_eq!(
            html.matches("rel=\"canonical\"").count(),
            1,
            "{}",
            page.route_path
        );
        assert!(html.contains(&format!(
            "name=\"proa-route\" content=\"{}\"",
            page.route_path
        )));

        for (path, accept) in [
            (page.markdown_path, "*/*"),
            (page.route_path, "text/markdown"),
        ] {
            let response = get(&app, path, accept, "Browser").await;
            assert_eq!(response.status(), StatusCode::OK, "{path}");
            assert_eq!(
                response.headers()[header::CONTENT_TYPE],
                "text/markdown; charset=utf-8"
            );
            check_estimates(response.headers(), page);
            assert_eq!(text(response).await, page.markdown, "{path}");
        }
    }
}

#[tokio::test]
async fn page_negotiation_distinguishes_readers_crawlers_and_explicit_requests() {
    let app = crate::app();
    for (path, alias) in [
        (routes::HOME, routes::HOME_MARKDOWN),
        (routes::TEAM, routes::TEAM_MARKDOWN),
        (routes::BRAND, routes::BRAND_MARKDOWN),
        (routes::CONTACT, routes::CONTACT_MARKDOWN),
        (routes::BLOG, routes::BLOG_MARKDOWN),
        (routes::DOCS, "/docs/index.md"),
    ] {
        let html = get(&app, path, "*/*", "GPTBot").await;
        assert_eq!(
            html.headers()[header::CACHE_CONTROL],
            "public, no-cache",
            "{path}"
        );
        assert_eq!(
            html.headers()[header::CONTENT_TYPE],
            "text/html; charset=utf-8"
        );
        assert!(html.headers()[header::LINK]
            .to_str()
            .unwrap()
            .contains(&format!("<{alias}>")));
        let reader = get(&app, path, "*/*", "ChatGPT-User").await;
        assert_eq!(reader.headers()["cdn-cache-control"], "private, no-store");
        assert_eq!(
            reader.headers()[header::CACHE_CONTROL],
            "private, no-store",
            "{path}"
        );
        let explicit = get(&app, alias, "text/html", "Browser").await;
        let cache = match path {
            routes::HOME | routes::TEAM | routes::BRAND => "public, max-age=300",
            _ => "public, no-cache",
        };
        assert_eq!(explicit.headers()[header::CACHE_CONTROL], cache, "{alias}");
        assert_eq!(
            explicit.headers()[header::CONTENT_TYPE],
            "text/markdown; charset=utf-8"
        );
        let markdown = text(explicit).await;
        assert_eq!(text(reader).await, markdown, "{path}");
        let preferred = get(&app, path, "text/markdown, text/html", "Browser").await;
        assert_eq!(preferred.headers()[header::CACHE_CONTROL], cache, "{path}");
        assert_eq!(text(preferred).await, markdown, "{path}");
        let declined = get(&app, path, "text/html, text/markdown;q=0", "Claude-User").await;
        assert_eq!(
            declined.headers()[header::CONTENT_TYPE],
            "text/html; charset=utf-8"
        );
    }
}

#[tokio::test]
async fn every_hinted_menu_destination_is_a_registered_page() {
    let app = crate::app();
    let docs = docs::docs();
    let mut items = docs.nav.iter().collect::<Vec<_>>();
    let mut paths = std::collections::BTreeSet::from([docs.config.base_path]);
    while let Some(item) = items.pop() {
        if let Some(path) = item.path {
            paths.insert(path);
        }
        items.extend(item.children);
    }
    assert!(paths.len() > 1);
    for path in paths {
        let request = Request::head("/_proa/visit")
            .header("x-proa-path", path)
            .body(Body::empty())
            .unwrap();
        let response = app.clone().oneshot(request).await.unwrap();
        assert_eq!(response.status(), StatusCode::NO_CONTENT, "{path}");
        assert!(
            response
                .headers()
                .get("x-proa-navigation")
                .is_some_and(|v| v == "1"),
            "expected a Page for {path}"
        );
    }
}

#[tokio::test]
async fn layout_visits_reuse_only_the_contents_of_both_sidebar_wrappers() {
    let app = crate::app();
    let page = docs::docs().page_for_path("/docs/guides/billing").unwrap();
    for (client, held, wrappers, menus) in [
        ("true", "/docs", 2, 2),
        ("docs-article", "/docs", 0, 0),
        ("layout", "/docs/cli", 2, 2),
        ("layout", "/docs", 2, 0),
    ] {
        let request = Request::get(page.route_path)
            .header(header::ACCEPT, "text/html")
            .header("x-proa-client", client)
            .header("x-proa-static", held)
            .body(Body::empty())
            .unwrap();
        let response = app.clone().oneshot(request).await.unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(response.headers()["x-proa-navigation"], "1");
        assert_eq!(
            response.headers()[header::CONTENT_TYPE],
            "application/json; charset=utf-8"
        );
        assert_eq!(
            response.headers()[header::CACHE_CONTROL],
            "private, no-store"
        );
        let vary = response.headers().get_all(header::VARY);
        assert!(vary
            .iter()
            .flat_map(|value| value.to_str().unwrap().split(','))
            .any(|key| key.trim().eq_ignore_ascii_case("x-proa-client")));
        let payload: serde_json::Value = serde_json::from_str(&text(response).await).unwrap();
        assert_eq!(payload["title"], page.title);
        let html = payload["html"].as_str().unwrap();
        check_article_boundary(html, page);
        assert!(html.contains(&format!(
            r#"data-docs-markdown-src="{}""#,
            page.markdown_path
        )));
        assert_eq!(
            html.matches(r#"data-component="docs-sidebar""#).count(),
            wrappers
        );
        assert_eq!(html.matches("data-proa-static").count(), wrappers);
        assert_eq!(html.matches(r#"aria-current="page""#).count(), menus);
        assert_eq!(
            html.matches(r#"class="docs-sidebar-content""#).count(),
            menus
        );
        let runtime = crate::static_assets::rsjs()
            .published()
            .get(rsjs::manifest::RUNTIME_PATH)
            .unwrap();
        let has_runtime = |markup: &str| {
            markup
                .split(r#"<script type="module" src="/"#)
                .skip(1)
                .any(|src| {
                    src.split_once('"')
                        .is_some_and(|(url, _)| url == runtime.path.as_ref())
                })
        };
        if client == "layout" {
            let assets = payload["assets"].as_str().unwrap();
            assert!(has_runtime(assets));
            assert!(!has_runtime(html));
            assert!(!assets.contains("data-proa-navigation"));
            assert!(html.contains("data-proa-navigation"));
        } else {
            assert!(payload.get("assets").is_none());
            assert!(has_runtime(html));
        }
    }
}

#[tokio::test]
async fn bad_home_query_keeps_discovery_links_without_public_caching() {
    let app = crate::app();
    let bad_query = get(&app, "/?mode=agent&mode=other", "*/*", "Browser").await;
    assert_eq!(bad_query.status(), StatusCode::BAD_REQUEST);
    assert_eq!(
        bad_query.headers()[header::LINK],
        crate::endpoints::agent_discovery::DISCOVERY_LINKS
    );
    assert!(!bad_query.headers().contains_key(header::CACHE_CONTROL));
}

#[tokio::test]
async fn section_classes_extend_the_defaults_on_the_correct_elements() {
    use super::{document, layout, legal};
    use axum::extract::OriginalUri;
    use proa_framework_axum::{Outlet, PageRoutes, RouteContextLayer};

    let app = Router::new()
        .page_html(routes::PRIVACY, legal::PRIVACY)
        .layout(|children: Outlet| {
            let mut main = layout::marketing(children);
            main.class = Some("custom-main");
            main
        })
        .layout(|uri: OriginalUri, children: Outlet| {
            let mut site = layout::Site::new(uri, children);
            site.class = Some("custom-nav");
            site
        })
        .document(|uri: OriginalUri, children: Outlet| {
            let mut doc = document::Style::Marketing.document()(uri, children);
            doc.class = Some("custom-doc");
            doc
        })
        .layer(
            RouteContextLayer::new(Default::default())
                .with_public_assets(crate::static_assets::get().clone())
                .with_head(document::head_config()),
        );
    let html = text(get(&app, routes::PRIVACY, "text/html", "Browser").await).await;
    for (marker, class, base) in [
        ("data-site-document", "custom-doc", None),
        ("data-site-header", "custom-nav", Some("site-header")),
        ("data-site-main", "custom-main", Some("landing-shell")),
    ] {
        assert_eq!(html.matches(marker).count(), 1, "{marker}");
        let root = html
            .split('<')
            .find(|tag| tag.contains(marker))
            .unwrap()
            .split('>')
            .next()
            .unwrap();
        let classes = root
            .split_once(" class=\"")
            .unwrap()
            .1
            .split('"')
            .next()
            .unwrap();
        for name in [Some(class), base].into_iter().flatten() {
            assert!(
                classes.split_ascii_whitespace().any(|c| c == name),
                "{root}"
            );
        }
    }
}

#[tokio::test]
async fn html_only_sections_keep_their_layout_and_canonical_path() {
    let app = crate::app();
    for path in [
        routes::PRIVACY,
        routes::TERMS,
        routes::ECOSYSTEM,
        routes::APPS,
        routes::DEVELOPER_TOOLS,
        routes::REGISTRY,
    ] {
        let response = get(&app, path, "text/markdown", "Claude-User").await;
        assert_eq!(
            response.headers()[header::CACHE_CONTROL],
            "public, no-cache",
            "{path}"
        );
        assert_eq!(
            response.headers()[header::CONTENT_TYPE],
            "text/html; charset=utf-8"
        );
        let html = text(response).await;
        assert_eq!(html.matches("data-site-header").count(), 1);
        assert_eq!(html.matches("data-site-footer").count(), 1);
        assert_eq!(
            html.matches("data-ecosystem-page").count(),
            usize::from(path.starts_with(routes::ECOSYSTEM))
        );
        let origin = crate::utils::site_url::public_site_url();
        assert!(
            html.contains(&format!("rel=\"canonical\" href=\"{origin}{path}\"")),
            "{path}"
        );
        assert_eq!(
            get(&app, &format!("{path}.md"), "*/*", "Reader")
                .await
                .status(),
            StatusCode::NOT_FOUND
        );
    }
}

#[tokio::test]
async fn collection_aliases_use_the_same_page_and_unknown_urls_use_the_site_fallback() {
    let app = crate::app();
    for (canonical, path) in [
        ("/docs/framework/routing", "/docs/framework/routing/"),
        (
            "/docs/framework/routing",
            "/docs/framework/routing/index.html",
        ),
        ("/docs/framework/routing", "/docs/framework/%72outing"),
        ("/docs/cli", "/docs/cli/"),
        ("/docs/cli", "/docs/cli/index.html"),
    ] {
        for accept in ["text/html", "text/markdown"] {
            let response = get(&app, path, accept, "Browser").await;
            assert_eq!(response.status(), StatusCode::OK, "{path}");
            assert_eq!(
                response.headers()[header::CACHE_CONTROL],
                "public, no-cache",
                "{path}"
            );
            assert_eq!(
                text(response).await,
                text(get(&app, canonical, accept, "Browser").await).await,
                "{path}"
            );
        }
    }
    for path in ["/docs/missing", "/blog/missing", "/missing"] {
        let response = get(&app, path, "text/html", "Browser").await;
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
        assert_eq!(
            response.headers()[header::CACHE_CONTROL],
            "private, no-store"
        );
        let html = text(response).await;
        assert!(html.contains("data-not-found-page"));
        assert!(html.contains("data-site-footer"));
        assert!(!html.contains("data-docs-collection"));
    }
}

#[tokio::test]
async fn embedded_demo_and_form_result_share_the_same_frame_policy() {
    let app = crate::app();
    let page = get(&app, "/demos/quantity-stepper", "text/html", "Browser").await;
    let receipt = app
        .oneshot(
            Request::post("/demos/quantity-stepper/cart")
                .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
                .body(Body::from("sku=atlas-jacket&qty=3"))
                .unwrap(),
        )
        .await
        .unwrap();
    for (response, is_receipt) in [(page, false), (receipt, true)] {
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(response.headers()[header::X_FRAME_OPTIONS], "SAMEORIGIN");
        let html = text(response).await;
        assert_eq!(html.matches("data-demo-document").count(), 1);
        assert!(!html.contains("data-site-document"));
        assert_eq!(
            html.matches("name=\"robots\" content=\"noindex\"").count(),
            1
        );
        assert_eq!(html.matches("<title>").count(), 1);
        assert_eq!(html.contains("<dd>$744</dd>"), is_receipt);
        assert_eq!(
            html.contains(r#"src="/_proa/immutable/rsjs/runtime."#),
            !is_receipt
        );
        assert!(!html.contains("data-site-header"));
    }
}
