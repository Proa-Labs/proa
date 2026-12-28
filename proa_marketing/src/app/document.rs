// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

use crate::data::{routes, site};

mod structured_data;

use axum::extract::OriginalUri;
use proa_core::{
    raw_text_ok, DataLoader, HeadConfig, HeadMedia, HeadMetadata, HeadUrlPolicy, OpenGraph,
    RenderOutcome, StaticRaw, Twitter, TwitterCard, WebContext, WebRender, WebRenderSync, WriteBuf,
    WriteError,
};
use proa_fonts::Font;
use proa_fonts_macros::local_font;
use proa_framework_axum::Outlet;
use proa_macros::{html, html_sync};

use crate::{analytics::google_analytics, static_assets, utils::site_url::public_site_url};

#[derive(Debug, Clone, Copy)]
pub(super) struct PageMeta {
    pub title: &'static str,
    pub description: &'static str,
    pub path: &'static str,
}

impl PageMeta {
    pub(super) fn apply<L: DataLoader, B: WriteBuf>(
        self,
        cx: &mut WebContext<L, B>,
    ) -> Result<(), WriteError> {
        cx.head_mut().metadata(HeadMetadata {
            title: self.title.into(),
            description: self.description.into(),
            canonical: self.path.into(),
            ..Default::default()
        })
    }
}

/// Set the origin and social defaults once when the application is built.
pub(super) fn head_config() -> HeadConfig {
    let origin = public_site_url();
    let image_url = static_assets::request()
        .url(SOCIAL_IMAGE_PATH)
        .try_to_string()
        .expect("published social image");
    HeadConfig::default()
        .with_urls(HeadUrlPolicy::new(origin, "/").expect("valid public site origin"))
        .with_defaults(|head| {
            let mut image = HeadMedia::new(image_url.clone())
                .mime_type("image/jpeg")
                .alt(SOCIAL_IMAGE_ALT)
                .dimensions(1536, 1024);
            if origin.starts_with("https://") {
                image = image.secure_url(image_url);
            }
            head.open_graph(
                OpenGraph::new()
                    .site_name(site::NAME)
                    .locale("en_US")
                    .kind("website")
                    .images([image]),
            )?;
            head.twitter(
                Twitter::new()
                    .card(TwitterCard::SummaryLargeImage)
                    .site(site::SOCIAL_HANDLE),
            )
        })
        .expect("valid shared marketing metadata")
}

/// Editorial pages use the marketing navigation and the same typography as the docs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Style {
    Marketing,
    Editorial,
    Docs,
}

impl Style {
    const fn body_class(self) -> &'static str {
        match self {
            Self::Marketing => {
                "flex min-h-screen flex-col bg-[#f7f4ee] text-zinc-950 antialiased dark:bg-[#0b0b0d] dark:text-zinc-100"
            }
            Self::Editorial => "docs-body flex min-h-screen flex-col antialiased",
            Self::Docs => "docs-body docs-shell min-h-screen antialiased",
        }
    }
}

/// Resolve the theme before first paint.
///
/// This one has to stay a blocking inline script. It must run before the
/// first paint or the page flashes the wrong theme, and an rsjs island ships
/// as `<script type="module">`, which is deferred by definition. It also
/// needs `matchMedia`, which the rsjs browser registry does not expose.
/// The same resolver keeps open documents, including embedded demos, in sync
/// when a user changes their saved theme or system preference.
///
/// The flip side (the toggle button) is an rsjs island: see
/// [`crate::components::theme_toggle::ThemeToggle`]. Both agree on the same
/// contract, the `dark` class on `<html>`, and `color-scheme` follows from
/// that class in CSS rather than being set here as an inline style.
pub(crate) const THEME_BOOT: &str = include_str!("../theme.js");

pub(crate) const STYLESHEET_PATH: &str = "public/styles.css";
static SITE_SANS: Font = local_font!(
    "Geist",
    files = ["fonts/geist-latin.woff2"],
    variable_font = true,
    variable = "--font-geist",
    license = "OFL-1.1"
);
static READING_MONO: Font = local_font!(
    "Geist Mono",
    files = ["fonts/geist-mono-latin.woff2"],
    variable_font = true,
    generic = mono,
    variable = "--font-mono",
    license = "OFL-1.1"
);
const SOCIAL_IMAGE_ALT: &str = "Proa: a person and a robot in a boat with an orange sail, traveling through streams of HTML and Markdown.";
const SOCIAL_IMAGE_PATH: &str = "public/og.jpg";
/// iOS fills transparent touch icons with black, so this PNG is opaque.
const APPLE_TOUCH_ICON_PATH: &str = "public/apple-touch-icon.png";

struct SiteIcons;

impl<L: DataLoader, B: WriteBuf> WebRenderSync<L, B> for SiteIcons {
    fn render(self, cx: &mut WebContext<L, B>) -> Result<(), WriteError> {
        WebRenderSync::render(
            html_sync! {
                <link rel="icon" href={cx.url("public/favicon.ico")} />
                <link rel="icon" type="image/svg+xml" href={cx.url("public/favicon.svg")} />
                <link rel="apple-touch-icon" sizes="180x180" href={cx.url(APPLE_TOUCH_ICON_PATH)} />
            },
            cx,
        )
    }
}
struct SiteMetadata<'a> {
    path: &'a str,
}

impl<L: DataLoader, B: WriteBuf> WebRenderSync<L, B> for SiteMetadata<'_> {
    fn render(self, cx: &mut WebContext<L, B>) -> Result<(), WriteError> {
        let alternate = match self.path {
            routes::HOME => Some(routes::HOME_MARKDOWN),
            routes::TEAM => Some(routes::TEAM_MARKDOWN),
            routes::BRAND => Some(routes::BRAND_MARKDOWN),
            routes::BLOG => Some(routes::BLOG_MARKDOWN),
            routes::CONTACT => Some(routes::CONTACT_MARKDOWN),
            _ => None,
        };
        WebRenderSync::render(
            html_sync! {
                <meta name="proa-route" content={self.path} />
                <link rel="describedby" type="text/plain" href={routes::AGENT_INDEX} />
                <link
                    rel="service-desc"
                    type="application/vnd.oai.openapi+json"
                    href={routes::OPENAPI}
                />
                <link rel="ard" type="application/ai-catalog+json" href={routes::ARD_CATALOG} />
                {if let Some(markdown) = alternate {
                    html_sync! {
                        <link rel="alternate" type="text/markdown" href={markdown} />
                    }
                }}
                {if self.path == routes::HOME {
                        html_sync! {
                            <script type="application/ld+json">{raw_text_ok(structured_data::document(cx.request())?)}</script>
                        }
                    }}
                {if let Some(data) = structured_data::for_documentation(self.path) {
                        html_sync! {
                            <script type="application/ld+json">{raw_text_ok(data)}</script>
                        }
                    }}
                {google_analytics()}
            },
            cx,
        )
    }
}

/// Shared assets for the site header and the optional article reading tools.
struct PageHead<'a> {
    path: &'a str,
    style: Style,
}

impl<L: DataLoader, B: WriteBuf> WebRenderSync<L, B> for PageHead<'_> {
    fn render(self, cx: &mut WebContext<L, B>) -> Result<(), WriteError> {
        WebRenderSync::render(
            html_sync! {
            <meta charset="utf-8" />
            <meta name="viewport" content="width=device-width, initial-scale=1" />
            {cx.head()}
            {SiteMetadata { path: self.path }}
            {SiteIcons}
            <link rel="stylesheet" href={cx.url(STYLESHEET_PATH)} />
            <script type="module" src={cx.url("public/search.mjs")}></script>
            {SITE_SANS.head(cx)?}
            {if self.style != Style::Marketing {
                READING_MONO.head(cx)?;
                // Team profiles have no code blocks, copy buttons or article navigation.
                if self.path != routes::TEAM {
                    WebRenderSync::render(
                        html_sync! {
                            <script src={cx.url("public/docs.js")} defer></script>
                        },
                        cx,
                    )?;
                }
            }}
            // Must stay a blocking inline script in `<head>`: it decides the
            // theme before first paint, so a deferred module (an rsjs island)
            // would flash the wrong theme.
            <script>{StaticRaw(THEME_BOOT)}</script>
            },
            cx,
        )
    }
}

/// OriginalUri keeps the public path intact on nested routers. The Page itself
/// supplies the canonical URL, independent of the request's host and query.
pub(super) struct SiteDocument<C = ()> {
    style: Style,
    uri: axum::http::Uri,
    pub(super) class: Option<&'static str>,
    children: C,
}

impl Style {
    pub(super) fn document(self) -> impl Fn(OriginalUri, Outlet) -> SiteDocument<Outlet> {
        move |OriginalUri(uri), children| SiteDocument {
            style: self,
            uri,
            class: None,
            children,
        }
    }
}

pub(super) fn missing(children: Outlet) -> SiteDocument<Outlet> {
    SiteDocument {
        style: Style::Marketing,
        uri: axum::http::Uri::from_static("/404"),
        class: None,
        children,
    }
}

impl<C: WebRender> WebRender for SiteDocument<C> {
    fn render(
        self,
        cx: &mut WebContext,
    ) -> RenderOutcome<impl std::future::Future<Output = Result<(), WriteError>>> {
        RenderOutcome::pending(async move {
            html! {
                <!DOCTYPE html>
                <html lang="en" data-site-document data-proa-local-class="dark" class={self.class}>
                    // These scripts manage document-wide services. The reading
                    // tools listen for outlet changes on proa:render.
                    <head data-proa-once>
                        {proa_core::to_async(PageHead {
                            style: self.style,
                            path: self.uri.path(),
                        })}
                    </head>
                    <body class={self.style.body_class()}>{self.children}</body>
                </html>
            }
            .render(cx)
            .resolve()
            .await
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::search::SearchModal;
    use axum::{
        body::{to_bytes, Body},
        http::Request,
    };
    use tower::ServiceExt;

    #[tokio::test]
    async fn shells_load_the_published_fonts_and_search_islands_once() {
        let mut cx = WebContext::new();
        SearchModal.render(&mut cx).resolve().await.unwrap();
        let search_assets: Vec<_> = cx.rsjs_artifacts_snapshot().rendered_islands().collect();
        assert!(
            !search_assets.is_empty(),
            "search must register client work"
        );

        let app = crate::app::routes();
        let published = static_assets::rsjs().published();
        let runtime = published.get(rsjs::manifest::RUNTIME_PATH).unwrap();
        for (path, mono, article_tools) in [
            (routes::HOME, false, false),
            (routes::DOCS, true, true),
            (routes::BLOG, true, true),
            (routes::BRAND, true, true),
            (routes::TEAM, true, false),
        ] {
            let response = app
                .clone()
                .oneshot(Request::get(path).body(Body::empty()).unwrap())
                .await
                .unwrap();
            assert!(response.status().is_success(), "{path}");
            let bytes = to_bytes(response.into_body(), 2_000_000).await.unwrap();
            let html = std::str::from_utf8(&bytes).unwrap();
            assert_eq!(
                html.matches(&format!(
                    r#"<script src="{}" defer"#,
                    static_assets::get().url("docs.js").unwrap()
                ))
                .count(),
                usize::from(article_tools),
                "{path}"
            );
            for (font, expected) in [(&SITE_SANS, true), (&READING_MONO, mono)] {
                let face = &font.faces()[0];
                let name = face.url.rsplit('/').next().unwrap();
                assert_eq!(
                    static_assets::get().url(&format!("fonts/{name}")).unwrap(),
                    face.url
                );
                assert_eq!(
                    html.contains(&format!(r#"href="{}" crossorigin="anonymous""#, face.url)),
                    expected
                );
                assert_eq!(html.contains(font.family_stack()), expected);
            }
            assert_eq!(
                html.matches(&format!(
                    r#"<script type="module" src="/{}" integrity="{}""#,
                    runtime.path, runtime.integrity
                ))
                .count(),
                1,
                "{path}"
            );
            assert_eq!(
                html.matches(&format!(
                    r#"<script type="module" src="{}""#,
                    static_assets::get().url("search.mjs").unwrap()
                ))
                .count(),
                1,
                "{path}"
            );
            for asset in &search_assets {
                let logical = rsjs::RsjsAssetRef::Island { asset_id: asset }.canonical_path();
                let path = published
                    .get(&logical)
                    .map_or(logical.as_str(), |file| &file.path);
                assert_eq!(
                    html.matches(&format!(r#"<script type="module" src="/{path}""#))
                        .count(),
                    1,
                    "{path}"
                );
            }
        }
    }
}
