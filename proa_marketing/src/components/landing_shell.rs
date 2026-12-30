// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

use crate::data::{routes, site};

use proa_core::{
    ClassList, DataLoader, MdRenderSync, WebContext, WebRenderSync, WriteBuf, WriteError,
};
use proa_macros::{html_sync, md_sync};

use crate::utils::document::Url;

use super::brand::ProaBrand;
use super::icons::MenuIcon;
use super::mobile_nav::{MobileDrawer, DOCS_MENU, SITE_MENU};
use super::search_trigger::SearchTrigger;
use super::social_link::SocialLink;
use super::theme_toggle::ThemeToggle;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MarketingNavActive {
    None,
    Docs,
    Blog,
    Ecosystem(&'static str),
}

impl MarketingNavActive {
    fn for_path(path: &str) -> Self {
        if path == routes::DOCS || path.starts_with(routes::DOCS_PREFIX) {
            Self::Docs
        } else if path == routes::BLOG || path.starts_with(routes::BLOG_PREFIX) {
            Self::Blog
        } else if path == routes::ECOSYSTEM {
            Self::Ecosystem(routes::APPS)
        } else if let Some(page) = [routes::APPS, routes::DEVELOPER_TOOLS, routes::REGISTRY]
            .into_iter()
            .find(|page| *page == path)
        {
            Self::Ecosystem(page)
        } else {
            Self::None
        }
    }
}

struct MarketingNav {
    active: MarketingNavActive,
    mobile: bool,
}

const ECOSYSTEM_LABEL: &str = "Ecosystem";
const HEADER_SOCIALS: [SocialLink; 3] =
    [SocialLink::GitHub, SocialLink::Discord, SocialLink::Reddit];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum EcosystemNavKind {
    Apps,
    DeveloperTools,
}

#[derive(Debug, Clone, Copy)]
struct EcosystemNavEntry {
    href: &'static str,
    title: &'static str,
    description: &'static str,
    kind: EcosystemNavKind,
}

const ECOSYSTEM_NAV_ITEMS: &[EcosystemNavEntry] = &[
    EcosystemNavEntry {
        href: routes::APPS,
        title: "Apps",
        description: "Products shipped on Proa",
        kind: EcosystemNavKind::Apps,
    },
    EcosystemNavEntry {
        href: routes::DEVELOPER_TOOLS,
        title: "Developer tools",
        description: "Components, adapters, and more",
        kind: EcosystemNavKind::DeveloperTools,
    },
    // Registry navigation stays hidden until the package list is ready.
];

impl<L: DataLoader, B: WriteBuf> WebRenderSync<L, B> for MarketingNav {
    fn render(self, cx: &mut WebContext<L, B>) -> Result<(), WriteError> {
        let header_nav = (!self.mobile).then_some("");
        let class = if self.mobile {
            "site-drawer-links"
        } else {
            "marketing-nav"
        };
        html_sync! {
            <nav data-marketing-header-nav={header_nav} class={class} aria-label="Main navigation">
                {MarketingNavLink {
                    href: routes::DOCS,
                    label: "Docs",
                    active: self.active == MarketingNavActive::Docs,
                }}
                {MarketingNavLink {
                    href: routes::BLOG,
                    label: crate::app::blog::LABEL,
                    active: self.active == MarketingNavActive::Blog,
                }}
                {if !self.mobile {
                    MarketingEcosystemNav {
                        active: matches!(self.active, MarketingNavActive::Ecosystem(_)),
                    }
                }}
                {MarketingNavLink {
                    href: site::UI_URL,
                    label: "Proa UI",
                    active: false,
                }}
                {if self.mobile {
                    html_sync! {
                        <div class="site-drawer-section">{ECOSYSTEM_LABEL}</div>
                        {for item in ECOSYSTEM_NAV_ITEMS {
                            MarketingNavLink {
                                href: item.href,
                                label: item.title,
                                active: self.active == MarketingNavActive::Ecosystem(item.href),
                            }
                        }}
                    }
                }}
            </nav>
        }
        .render(cx)
    }
}

struct MarketingNavLink {
    href: &'static str,
    label: &'static str,
    active: bool,
}

impl<L: DataLoader, B: WriteBuf> WebRenderSync<L, B> for MarketingNavLink {
    fn render(self, cx: &mut WebContext<L, B>) -> Result<(), WriteError> {
        let active = self.active.then_some("true");
        let current = self.active.then_some("location");
        html_sync! {
            <a
                href={self.href}
                aria-current={current}
                class="marketing-nav-link"
                data-active={active}
            >
                {self.label}
            </a>
        }
        .render(cx)
    }
}

struct MarketingEcosystemNav {
    active: bool,
}

impl<L: DataLoader, B: WriteBuf> WebRenderSync<L, B> for MarketingEcosystemNav {
    fn render(self, cx: &mut WebContext<L, B>) -> Result<(), WriteError> {
        let current = self.active.then_some("location");
        let active = self.active.then_some("true");
        html_sync! {
            <div
                data-dropdown-root
                data-component="marketing-ecosystem-menu"
                class="marketing-nav-dropdown"
            >
                <button
                    type="button"
                    data-dropdown-trigger
                    class="marketing-nav-link marketing-nav-trigger"
                    popovertarget="site-ecosystem-links"
                    data-active={active}
                    aria-current={current}
                >
                    <span>{ECOSYSTEM_LABEL}</span>
                    <svg
                        viewBox="0 0 20 20"
                        class="marketing-nav-chevron"
                        fill="none"
                        stroke="currentColor"
                        stroke-width="1.8"
                        stroke-linecap="round"
                        stroke-linejoin="round"
                        aria-hidden="true"
                    >
                        <path d="m6 8 4 4 4-4" />
                    </svg>
                </button>
                <div
                    id="site-ecosystem-links"
                    popover="auto"
                    data-dropdown-content
                    class="marketing-nav-dropdown-content"
                >
                    {MarketingEcosystemPanel}
                </div>
            </div>
        }
        .render(cx)
    }
}

struct MarketingEcosystemPanel;

impl<L: DataLoader, B: WriteBuf> WebRenderSync<L, B> for MarketingEcosystemPanel {
    fn render(self, cx: &mut WebContext<L, B>) -> Result<(), WriteError> {
        html_sync! {
            {for item in ECOSYSTEM_NAV_ITEMS {
                MarketingEcosystemItem {
                    item: *item,
                }
            }}
        }
        .render(cx)
    }
}

struct MarketingEcosystemItem {
    item: EcosystemNavEntry,
}

impl<L: DataLoader, B: WriteBuf> WebRenderSync<L, B> for MarketingEcosystemItem {
    fn render(self, cx: &mut WebContext<L, B>) -> Result<(), WriteError> {
        html_sync! {
            <div data-dropdown-item class="marketing-nav-dropdown-item">
                {MarketingEcosystemLink {
                    item: self.item,
                }}
            </div>
        }
        .render(cx)
    }
}

struct MarketingEcosystemLink {
    item: EcosystemNavEntry,
}

impl<L: DataLoader, B: WriteBuf> WebRenderSync<L, B> for MarketingEcosystemLink {
    fn render(self, cx: &mut WebContext<L, B>) -> Result<(), WriteError> {
        html_sync! {
            <a href={self.item.href} class="marketing-nav-dropdown-link">
                <span class="marketing-nav-dropdown-icon" aria-hidden="true">
                    {MarketingEcosystemBadge { kind: self.item.kind }}
                </span>
                <span class="marketing-nav-dropdown-copy">
                    <span class="marketing-nav-dropdown-title">{self.item.title}</span>
                    <span class="marketing-nav-dropdown-description">{self.item.description}</span>
                </span>
            </a>
        }
        .render(cx)
    }
}

struct MarketingEcosystemBadge {
    kind: EcosystemNavKind,
}

impl<L: DataLoader, B: WriteBuf> WebRenderSync<L, B> for MarketingEcosystemBadge {
    fn render(self, cx: &mut WebContext<L, B>) -> Result<(), WriteError> {
        let label = match self.kind {
            EcosystemNavKind::Apps => "app",
            EcosystemNavKind::DeveloperTools => "dev",
        };
        html_sync! {
            {label}
        }
        .render(cx)
    }
}

/// The first link bypasses repeated navigation per
/// [WCAG 2.4.1](https://www.w3.org/TR/WCAG22/#bypass-blocks) and
/// [Technique G1](https://www.w3.org/WAI/WCAG22/Techniques/general/G1).
/// Docs puts the sidebar inside `main`, so its target is the article heading.
pub(crate) struct SiteHeader {
    active: MarketingNavActive,
    pub(crate) class: Option<&'static str>,
}

impl SiteHeader {
    pub(crate) fn for_path(path: &str) -> Self {
        Self {
            active: MarketingNavActive::for_path(path),
            class: None,
        }
    }
}

impl<L: DataLoader, B: WriteBuf> WebRenderSync<L, B> for SiteHeader {
    fn render(self, cx: &mut WebContext<L, B>) -> Result<(), WriteError> {
        let classes = ClassList::<2>::new().add("site-header").add_opt(self.class);
        let docs = self.active == MarketingNavActive::Docs;
        let menu = if docs { DOCS_MENU } else { SITE_MENU };
        html_sync! {
            <header data-site-header data-marketing-header class={classes}>
                <a href="#main-content" class="site-skip-link">"Skip to main content"</a>
                <div data-marketing-header-inner class="site-container site-header-inner">
                    <a href={routes::HOME} class="site-header-brand" aria-label="Proa home">
                        {ProaBrand}
                    </a>
                    {MarketingNav { active: self.active, mobile: false }}
                    <div data-marketing-header-actions class="site-header-actions">
                        {SearchTrigger::new()}
                        <button
                            type="button"
                            class="site-header-menu"
                            popovertarget={menu.id}
                            aria-label={menu.label}
                        >
                            {MenuIcon::new(20)}
                        </button>
                        {ThemeToggle::new()}
                        {for link in HEADER_SOCIALS { link }}
                    </div>
                </div>
            </header>
            {if !docs {
                MobileDrawer {
                    menu,
                    class: None,
                    children: html_sync! {
                        <div class="site-drawer-content">
                            {MarketingNav { active: self.active, mobile: true }}
                            <div class="site-drawer-actions">
                                {ThemeToggle::new()}
                                <nav class="site-drawer-socials" aria-label="Social links">
                                    {for link in HEADER_SOCIALS { link }}
                                </nav>
                            </div>
                        </div>
                    },
                }
            }}
        }
        .render(cx)
    }
}

#[derive(Clone, Copy)]
pub(crate) struct FooterLinks {
    title: &'static str,
    links: &'static [(&'static str, &'static str)],
}

pub(crate) const EXPLORE_LINKS: FooterLinks = FooterLinks {
    title: "Explore",
    links: &[
        ("Apps", routes::APPS),
        ("Ecosystem", routes::ECOSYSTEM),
        ("Team", routes::TEAM),
        (crate::app::brand::LABEL, routes::BRAND),
        ("Contact", routes::CONTACT),
        ("LinkedIn", site::LINKEDIN_URL),
    ],
};

pub(crate) const RESOURCE_LINKS: FooterLinks = FooterLinks {
    title: "Resources",
    links: &[
        ("Docs", routes::DOCS),
        (crate::app::blog::LABEL, routes::BLOG),
        ("API & MCP", routes::API_GUIDE),
        ("Sitemap", routes::SITEMAP),
        ("For agents", routes::AGENT_INDEX),
        ("Privacy", routes::PRIVACY),
    ],
};

impl<L: DataLoader, B: WriteBuf> WebRenderSync<L, B> for FooterLinks {
    fn render(self, cx: &mut WebContext<L, B>) -> Result<(), WriteError> {
        html_sync! {
            <div data-footer-links>
                <p class="font-medium">{self.title}</p>
                <ul class="mt-3 space-y-1 text-[color:var(--docs-fg-muted)]">
                    {for &(label, href) in self.links {
                        html_sync! {
                            <li><a href={href} class="inline-block py-1 underline-offset-4 hover:text-[color:var(--docs-fg)] hover:underline">{label}</a></li>
                        }
                    }}
                </ul>
            </div>
        }.render(cx)
    }
}

impl<L: DataLoader, B: WriteBuf> MdRenderSync<L, B> for FooterLinks {
    fn render_md(self, cx: &mut WebContext<L, B>) -> Result<(), WriteError> {
        md_sync! { r###"
            ## {self.title}

            {for &(label, href) in self.links {
                md_sync! { "- [{label}]({Url(href)})\n" }
            }}"###
        }
        .render_md(cx)
    }
}

#[derive(Default)]
pub(crate) struct SiteFooter {
    pub(crate) class: Option<&'static str>,
}

impl<L: DataLoader, B: WriteBuf> WebRenderSync<L, B> for SiteFooter {
    fn render(self, cx: &mut WebContext<L, B>) -> Result<(), WriteError> {
        let class = ClassList::<2>::new().add("site-footer").add_opt(self.class);
        html_sync! {
            <footer id="site-footer" data-site-footer data-marketing-footer class={class}>
                <div class="site-container">
                    <div class="site-footer-panel">
                        <div class="grid gap-8 md:grid-cols-[minmax(0,1fr)_auto] md:gap-12">
                            <div class="max-w-sm">
                                <a
                                    href={routes::HOME}
                                    class="site-footer-brand inline-flex"
                                    aria-label="Proa home"
                                >
                                    {ProaBrand}
                                </a>
                                <p class="mt-3 text-[15px] leading-6 text-[color:var(--docs-fg-muted)]">
                                    {site::TAGLINE}
                                </p>
                                <nav
                                    data-footer-socials
                                    aria-label="Footer social links"
                                    class="mt-4 flex flex-wrap gap-2"
                                >
                                    {SocialLink::GitHub}
                                    {SocialLink::Discord}
                                    {SocialLink::X}
                                    {SocialLink::Reddit}
                                    {SocialLink::YouTube}
                                </nav>
                            </div>
                            <nav
                                aria-label="Footer navigation"
                                class="grid grid-cols-[repeat(auto-fit,minmax(min(100%,6rem),1fr))] gap-6 text-sm sm:gap-x-12 md:grid-cols-2 lg:gap-x-16"
                            >
                                {EXPLORE_LINKS}
                                {RESOURCE_LINKS}
                            </nav>
                        </div>
                        <div
                            data-footer-fine-print
                            class="mt-8 flex flex-wrap justify-between gap-x-6 gap-y-2 border-t border-[color:var(--docs-border)] pt-5 text-xs text-[color:var(--docs-fg-muted)] sm:mt-10"
                        >
                            <p>"© "{site::ORGANIZATION}" All rights reserved."</p>
                            <p>"Rendered by Proa."</p>
                        </div>
                    </div>
                </div>
            </footer>
        }
        .render(cx)
    }
}
