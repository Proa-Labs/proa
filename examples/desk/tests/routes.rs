// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

use axum::{
    body::{to_bytes, Body},
    http::{header, Request},
};
use proa::{axum::FrameworkBuilder, HeadConfig};
use proa_desk::app::{routes, Site};
use tower::ServiceExt as _;

#[tokio::test]
async fn every_route_has_its_status_title_layout_and_one_account_lookup() {
    let site = Site::demo();
    let head = HeadConfig::default()
        .with_defaults(|head| head.title_template("%s | Desk"))
        .unwrap();
    let app = FrameworkBuilder::new()
        .with_head(head)
        .with_dynamic_routes(routes(site.clone()))
        .build();
    let (html, markdown) = ("text/html", "text/markdown");
    for (path, accept, status, lookups, expected) in [
        ("/", html, 200, 0, "<title>Home | Desk</title>"),
        (
            "/w/acme",
            html,
            200,
            1,
            "<title>Overview | Workspace</title>",
        ),
        ("/w/a%26b", html, 200, 1, "href=\"/w/a%26b/billing\""),
        (
            "/w/acme/billing",
            html,
            200,
            1,
            "<title>Billing for Acme | Workspace</title>",
        ),
        ("/w/acme/billing", markdown, 200, 1, "# Billing for Acme"),
        ("/w/acme/billing.md", html, 200, 1, "Current plan Pro"),
        ("/w/missing", html, 404, 1, ""),
        ("/w/missing/billing", html, 404, 1, ""),
        ("/w/missing/billing.md", html, 404, 1, ""),
        ("/w/acme/unknown", html, 404, 0, ""),
    ] {
        let before = site.reads();
        let request = Request::builder().uri(path).header(header::ACCEPT, accept);
        let response = app
            .clone()
            .oneshot(request.body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(response.status().as_u16(), status, "{path} {accept}");
        let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        let body = String::from_utf8(body.to_vec()).unwrap();
        if status == 404 && lookups == 1 {
            assert!(
                !body.is_empty(),
                "missing workspace should display a message"
            );
            assert!(!body.contains("data-workspace"), "{path} {accept}: {body}");
        } else if !expected.is_empty() {
            assert!(body.contains(expected), "{path} {accept}: {body}");
        }
        assert_eq!(site.reads() - before, lookups, "{path} {accept}");
    }
}
