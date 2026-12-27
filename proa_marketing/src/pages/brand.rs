// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

//! The brand kit uses the same published files for previews and downloads.

use axum::{
    http::{header, HeaderMap, HeaderValue},
    response::Response,
};
use const_format::concatcp;
use proa_core::{
    ComponentRole, DataLoader, HeadMetadata, MdRenderSync, WebContext, WebRenderSync, WriteBuf,
    WriteError,
};
use proa_macros::{html_sync, md_sync, omit};

use crate::{
    components::icons::{CopyIcon, ExternalLinkIcon},
    data::{routes, site},
    layout::render_editorial_page,
    utils::{
        document::{render_markdown, Url},
        http::accepts_markdown,
    },
};

pub(crate) const LABEL: &str = "Brand kit";
const TITLE: &str = concatcp!(site::NAME, " brand kit");
const INTRO: &str =
    "Logos, colors, and typefaces for articles, presentations, and product listings.";
const ARCHIVE: &str = "public/brand/proa-logos.zip";
const ARCHIVE_FORMAT: &str = "ZIP";
const DOWNLOAD: &str = "Download all logos";
const LOGOS: &str = "Logos";
const USAGE: &str = "All files have transparent backgrounds. Keep the original colors and proportions, and leave space around the logo.";
const COLORS: &str = "Colors";
const COLOR_NOTE: &str =
    "The sail stays orange. On dark backgrounds, the hull and lettering change from ink to white.";
const TYPOGRAPHY: &str = "Typography";
const FONT_LINK: &str = "Get the fonts from Vercel";
const FONT_URL: &str = "https://vercel.com/font";
const ABOUT: &str = concatcp!("About ", site::NAME);
const DESCRIPTION: &str = concatcp!(
    site::NAME,
    " is an open-source Rust framework for building websites and web applications. ",
    "It renders HTML on the server and adds JavaScript to the parts of a page that need it."
);
const NAMING: &str = concatcp!(
    "Write ",
    site::NAME,
    " with a capital P. Use ",
    site::ORGANIZATION_NAME,
    " for the company behind the framework."
);
const CONTACT: &str = concatcp!("Contact ", site::ORGANIZATION_NAME);

#[derive(Clone, Copy)]
struct Logo {
    name: &'static str,
    alt: &'static str,
    usage: &'static str,
    svg: &'static str,
    png: &'static str,
}

#[derive(Clone, Copy)]
struct LogoSet {
    surface: &'static str,
    background: &'static str,
    logos: [Logo; 2],
}

const fn logos(
    surface: &'static str,
    background: &'static str,
    logo: [&'static str; 2],
    mark: [&'static str; 2],
) -> LogoSet {
    LogoSet {
        surface,
        background,
        logos: [
            Logo {
                name: "Full logo",
                alt: "Orange sailboat with the Proa wordmark",
                usage: "Use when introducing Proa.",
                svg: logo[0],
                png: logo[1],
            },
            Logo {
                name: "Sailboat mark",
                alt: "Proa sailboat without lettering",
                usage: "Use when the name is nearby.",
                svg: mark[0],
                png: mark[1],
            },
        ],
    }
}

const LIGHT: LogoSet = logos(
    "light",
    "On light",
    ["public/brand/proa-logo.svg", "public/brand/proa-logo.png"],
    [
        "public/brand/proa-sailboat.svg",
        "public/brand/proa-sailboat.png",
    ],
);
const DARK: LogoSet = logos(
    "dark",
    "On dark",
    [
        "public/brand/proa-logo-on-dark.svg",
        "public/brand/proa-logo-on-dark.png",
    ],
    [
        "public/brand/proa-sailboat-on-dark.svg",
        "public/brand/proa-sailboat-on-dark.png",
    ],
);

#[derive(Clone, Copy)]
struct Palette(&'static [(&'static str, &'static str)]);

const PALETTE: Palette = Palette(&[
    ("Proa orange", "#FF6A13"),
    ("Ink", "#0D0D0D"),
    ("Panel", "#F6F6F6"),
    ("White", "#FFFFFF"),
]);

struct BrandKit;
struct Downloads;
struct DownloadIcon;
struct CopyHex(&'static str);
struct HexCode(&'static str);

impl<L: DataLoader, B: WriteBuf> WebRenderSync<L, B> for BrandKit {
    const ROLE: ComponentRole = ComponentRole::PAGE;

    fn render_head(&self, cx: &mut WebContext<L, B>) -> impl proa_core::SyncHeadOperation {
        cx.head_mut().metadata(HeadMetadata {
            title: TITLE.into(),
            description: concatcp!(
                "Download the ",
                site::NAME,
                " sailboat and full logo in SVG and PNG for light or dark backgrounds. ",
                "Find brand colors, typefaces, and a short description for the press."
            )
            .into(),
            canonical: routes::BRAND.into(),
            ..Default::default()
        })
    }

    fn render(self, cx: &mut WebContext<L, B>) -> Result<(), WriteError> {
        html_sync! {
            <article data-component="brand-kit" class="brand-kit">
                <header class="brand-cover">
                    <div>
                        <p class="brand-label">"Press & media"</p>
                        <h1>{TITLE}</h1>
                        <p class="brand-intro">{INTRO}</p>
                    </div>
                    <a class="brand-archive" href={cx.url(ARCHIVE)} download={filename(ARCHIVE)}>
                        {DownloadIcon}
                        {DOWNLOAD}
                        <span>{ARCHIVE_FORMAT}</span>
                    </a>
                </header>
                {Downloads}
                {PALETTE}
                <section class="brand-split" aria-labelledby="brand-type">
                    <div>
                        <p class="brand-label">"03 · Foundations"</p>
                        <h2 id="brand-type">{TYPOGRAPHY}</h2>
                        <a class="brand-link" href={FONT_URL}>
                            {FONT_LINK}
                            {ExternalLinkIcon::new(15)}
                        </a>
                    </div>
                    <dl class="brand-specimens">
                        {for &(name, usage, sample) in TYPEFACES {
                            html_sync! {
                                <div>
                                    <dt>{name}</dt>
                                    <dd>{usage}</dd>
                                    <dd aria-hidden="true">{sample}</dd>
                                </div>
                            }
                        }}
                    </dl>
                </section>
                <section class="brand-split" aria-labelledby="brand-about">
                    <div>
                        <p class="brand-label">"04 · For the press"</p>
                        <h2 id="brand-about">{ABOUT}</h2>
                    </div>
                    <div class="brand-about">
                        <p>{DESCRIPTION}</p>
                        <p>{NAMING}</p>
                        <a class="brand-link" href={routes::CONTACT}>
                            {CONTACT}
                            <span aria-hidden="true">"→"</span>
                        </a>
                    </div>
                </section>
            </article>
        }
        .render(cx)
    }
}

const TYPEFACES: &[(&str, &str, &str)] = &[
    ("Geist", "Headings and body text", "Aa Bb Cc Dd Ee"),
    ("Geist Mono", "Numbers, labels, and code", "0123456789"),
];

// The browser sees fingerprinted URLs, but a saved logo should keep its familiar filename.
fn filename(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

impl<L: DataLoader, B: WriteBuf> WebRenderSync<L, B> for DownloadIcon {
    fn render(self, cx: &mut WebContext<L, B>) -> Result<(), WriteError> {
        html_sync! {
            <svg
                width="18"
                height="18"
                viewBox="0 0 24 24"
                fill="none"
                stroke="currentColor"
                stroke-width="1.75"
                stroke-linecap="round"
                stroke-linejoin="round"
                aria-hidden="true"
            >
                <path d="M12 3v12m-5-5 5 5 5-5M4 16v3a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2v-3" />
            </svg>
        }
        .render(cx)
    }
}

impl<L: DataLoader, B: WriteBuf> WebRenderSync<L, B> for Downloads {
    fn render(self, cx: &mut WebContext<L, B>) -> Result<(), WriteError> {
        html_sync! {
            <section aria-labelledby="brand-logos" data-component="brand-downloads">
                <fieldset class="brand-chooser">
                    <legend class="sr-only">"Choose a background for the logos"</legend>
                    <div>
                        <p class="brand-label">"01 · Downloads"</p>
                        <h2 id="brand-logos">{LOGOS}</h2>
                    </div>
                    <label for="brand-light">
                        <input
                            type="radio"
                            name="brand-surface"
                            value={LIGHT.surface}
                            id="brand-light"
                            checked
                        />
                        {LIGHT.background}
                    </label>
                    <label for="brand-dark">
                        <input
                            type="radio"
                            name="brand-surface"
                            value={DARK.surface}
                            id="brand-dark"
                        />
                        {DARK.background}
                    </label>
                    {LIGHT}
                    {DARK}
                </fieldset>
                <p class="brand-guidance">{USAGE}</p>
            </section>
        }
        .render(cx)
    }
}

impl<L: DataLoader, B: WriteBuf> WebRenderSync<L, B> for LogoSet {
    fn render(self, cx: &mut WebContext<L, B>) -> Result<(), WriteError> {
        html_sync! {
            <div class="brand-pair" data-background={self.surface}>
                {for logo in self.logos {
                    html_sync! {
                        <figure>
                            <div class="brand-art">
                                <img src={cx.url(logo.svg)} alt={logo.alt} />
                            </div>
                            <figcaption>
                                <h3>{logo.name}</h3>
                                <p>{logo.usage}</p>
                                <div class="brand-formats">
                                    {for (format, path) in [("SVG", logo.svg), ("PNG", logo.png)] {
                                        html_sync! {
                                            <a href={cx.url(path)} download={filename(path)}>
                                                {DownloadIcon}
                                                <span class="sr-only">"Download "{logo.name}" · "{self.background}" · "</span>
                                                {format}
                                            </a>
                                        }
                                    }}
                                </div>
                            </figcaption>
                        </figure>
                    }
                }}
            </div>
        }
        .render(cx)
    }
}

impl<L: DataLoader, B: WriteBuf> WebRenderSync<L, B> for Palette {
    fn render(self, cx: &mut WebContext<L, B>) -> Result<(), WriteError> {
        html_sync! {
            <section aria-labelledby="brand-colors" data-component="brand-palette">
                <p class="brand-label">"02 · Foundations"</p>
                <h2 id="brand-colors">{COLORS}</h2>
                <p class="brand-color-note">{COLOR_NOTE}</p>
                <ul class="brand-swatches">
                    {for &(name, hex) in self.0 {
                        html_sync! {
                            <li data-code-block>
                                <svg aria-hidden="true" width="100%" height="96">
                                    <rect width="100%" height="100%" fill={hex} />
                                </svg>
                                <h3>{name}</h3>
                                <pre><code>{hex}</code></pre>
                                {CopyHex(name)}
                            </li>
                        }
                    }}
                </ul>
            </section>
        }
        .render(cx)
    }
}

// Reuse the site's code-block clipboard behavior, including its success feedback.
impl<L: DataLoader, B: WriteBuf> WebRenderSync<L, B> for CopyHex {
    fn render(self, cx: &mut WebContext<L, B>) -> Result<(), WriteError> {
        html_sync! {
            <button type="button" data-code-copy aria-live="polite">
                <span class="sr-only">"Copy "{self.0}" hex code"</span>
                {CopyIcon::new(16)}
            </button>
        }
        .render(cx)
    }
}

impl<L: DataLoader, B: WriteBuf> MdRenderSync<L, B> for BrandKit {
    fn render_md(self, cx: &mut WebContext<L, B>) -> Result<(), WriteError> {
        omit!("Press & media", "Visual label above the page title");
        omit!(DownloadIcon, "Decorative download icon");
        omit!("03 · Foundations", "Visual section number");
        omit!(ExternalLinkIcon, "Decorative external-link icon");
        omit!("04 · For the press", "Visual section number");
        md_sync! { r###"
            # {TITLE}

            {INTRO}

            [{DOWNLOAD} ({ARCHIVE_FORMAT})]({cx.url(ARCHIVE)})

            {Downloads}
            {PALETTE}
            ## {TYPOGRAPHY}

            {for &(name, usage, sample) in TYPEFACES {
                md_sync! { "- **{name}** — {usage} ({sample})\n" }
            }}

            [{FONT_LINK}]({Url(FONT_URL)})

            ## {ABOUT}

            {DESCRIPTION}

            {NAMING}

            [{CONTACT}]({Url(routes::CONTACT)})
            "###
        }
        .render_md(cx)
    }
}

impl<L: DataLoader, B: WriteBuf> MdRenderSync<L, B> for Downloads {
    fn render_md(self, cx: &mut WebContext<L, B>) -> Result<(), WriteError> {
        omit!(
            "Choose a background for the logos",
            "Markdown shows both backgrounds together"
        );
        omit!("01 · Downloads", "Visual section number");
        md_sync! { r###"
            ## {LOGOS}

            {USAGE}

            {LIGHT}
            {DARK}
            "###
        }
        .render_md(cx)
    }
}

impl<L: DataLoader, B: WriteBuf> MdRenderSync<L, B> for LogoSet {
    fn render_md(self, cx: &mut WebContext<L, B>) -> Result<(), WriteError> {
        md_sync! { r###"
            ### {self.background}

            {for logo in self.logos { logo }}"###
        }
        .render_md(cx)
    }
}

impl<L: DataLoader, B: WriteBuf> MdRenderSync<L, B> for Logo {
    fn render_md(self, cx: &mut WebContext<L, B>) -> Result<(), WriteError> {
        md_sync! { "- **{self.name}** — {self.usage} [SVG]({cx.url(self.svg)}) · [PNG]({cx.url(self.png)})\n" }
            .render_md(cx)
    }
}

impl<L: DataLoader, B: WriteBuf> MdRenderSync<L, B> for Palette {
    fn render_md(self, cx: &mut WebContext<L, B>) -> Result<(), WriteError> {
        omit!("02 · Foundations", "Visual section number");
        omit!(CopyHex, "Clipboard control");
        md_sync! { r###"
            ## {COLORS}

            {COLOR_NOTE}

            {for &(name, hex) in self.0 {
                md_sync! { "- {name} — {HexCode(hex)}\n" }
            }}"###
        }
        .render_md(cx)
    }
}

impl<L: DataLoader, B: WriteBuf> MdRenderSync<L, B> for HexCode {
    fn render_md(self, cx: &mut WebContext<L, B>) -> Result<(), WriteError> {
        cx.write_md_inline_code(self.0)
    }
}

/// Get the Proa brand kit in HTML or Markdown.
#[utoipa::path(get, path = routes::BRAND, operation_id = "getBrandKit",
    responses((status = 200, description = "Brand guidelines and logo downloads. Responses vary by Accept.", content((String = "text/html"), (String = "text/markdown")))))]
pub async fn handler(headers: HeaderMap) -> Response {
    let mut response = if accepts_markdown(&headers) {
        markdown_handler().await
    } else {
        let mut html = render_editorial_page(routes::BRAND, BrandKit);
        super::collection::insert_alternate_markdown_link(&mut html, routes::BRAND_MARKDOWN);
        html
    };
    response
        .headers_mut()
        .insert(header::VARY, HeaderValue::from_static("Accept"));
    response
}

/// Get the same brand kit at its explicit Markdown URL.
#[utoipa::path(get, path = routes::BRAND_MARKDOWN, operation_id = "getBrandKitMarkdown",
    responses((status = 200, description = "Brand guidelines and logo downloads as Markdown.", body = String, content_type = "text/markdown")))]
pub async fn markdown_handler() -> Response {
    crate::endpoints::agent_discovery::text_response(
        render_markdown(BrandKit),
        "text/markdown; charset=utf-8",
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_custom_swatch_drives_the_artwork_copy_value_and_markdown() {
        let palette = Palette(&[("Sea & sky", "#127E94")]);
        let html = proa_core::render_to_string(palette);
        let markdown = render_markdown(palette);
        assert!(html.contains(r##"fill="#127E94""##));
        assert!(html.contains("<code>#127E94</code>"));
        assert!(html.contains("Sea &amp; sky"));
        assert!(markdown.contains(r"Sea \& sky"));
        assert!(markdown.contains("`#127E94`"));
    }
}
