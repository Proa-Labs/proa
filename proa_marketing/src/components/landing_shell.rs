// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

use crate::data::{routes, site};

use proa_core::{
    ClassList, DataLoader, MdRenderSync, WebContext, WebRenderSync, WriteBuf, WriteError,
};
use proa_macros::{html_sync, md_sync};

use crate::utils::document::Url;

use super::brand::ProaBrand;
use super::icons::PanelLeftIcon;
use super::search_trigger::SearchTrigger;
use super::social_link::SocialLink;
use super::theme_toggle::ThemeToggle;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MarketingNavActive {
    None,
    Docs,
    Blog,
    Ecosystem,
}

impl MarketingNavActive {
    fn for_path(path: &str) -> Self {
        if path == routes::DOCS || path.starts_with(routes::DOCS_PREFIX) {
            Self::Docs
        } else if path == routes::BLOG || path.starts_with(routes::BLOG_PREFIX) {
            Self::Blog
        } else if path == routes::ECOSYSTEM || path.starts_with(routes::ECOSYSTEM_PREFIX) {
            Self::Ecosystem
        } else {
            Self::None
        }
    }
}

struct MarketingNav {
    active: MarketingNavActive,
}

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
        html_sync! {
            <nav data-marketing-header-nav class="marketing-nav" aria-label="Main navigation">
                {MarketingNavLink {
                    href: routes::DOCS,
                    label: "Docs",
                    active: self.active == MarketingNavActive::Docs,
                }}
                {MarketingNavLink {
                    href: routes::BLOG,
                    label: crate::pages::blog::LABEL,
                    active: self.active == MarketingNavActive::Blog,
                }}
                {MarketingEcosystemNav {
                    active: self.active == MarketingNavActive::Ecosystem,
                }}
                {MarketingNavLink {
                    href: site::UI_URL,
                    label: "Proa UI",
                    active: false,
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
                    <span>"Ecosystem"</span>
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
        html_sync! {
            <header data-site-header data-marketing-header class={classes}>
                <div data-marketing-header-inner class="site-container site-header-inner">
                    <a href={routes::HOME} class="site-header-brand" aria-label="Proa home">
                        {ProaBrand}
                    </a>
                    {MarketingNav { active: self.active }}
                    <div data-marketing-header-actions class="site-header-actions">
                        {if self.active == MarketingNavActive::Docs {
                            html_sync! {
                                <button
                                    type="button"
                                    class="site-header-docs-menu"
                                    popovertarget="docs-mobile-navigation"
                                    aria-label="Browse documentation"
                                >
                                    {PanelLeftIcon::new(19)}
                                </button>
                            }
                        }}
                        {SearchTrigger::new()}
                        {ThemeToggle::new()}
                        {SocialLink::GitHub}
                        {SocialLink::Discord}
                        {SocialLink::Reddit}
                    </div>
                </div>
            </header>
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
        ("Contact", routes::CONTACT),
        ("LinkedIn", site::LINKEDIN_URL),
    ],
};

pub(crate) const RESOURCE_LINKS: FooterLinks = FooterLinks {
    title: "Resources",
    links: &[
        ("Docs", routes::DOCS),
        (crate::pages::blog::LABEL, routes::BLOG),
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
                <p class="font-medium text-zinc-950 dark:text-zinc-100">{self.title}</p>
                <ul class="mt-4 space-y-3 text-zinc-600 dark:text-zinc-400">
                    {for &(label, href) in self.links {
                        html_sync! {
                            <li><a href={href} class="transition-colors hover:text-zinc-950 dark:hover:text-zinc-50">{label}</a></li>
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

pub struct LandingFooter;

impl<L: DataLoader, B: WriteBuf> WebRenderSync<L, B> for LandingFooter {
    fn render(self, cx: &mut WebContext<L, B>) -> Result<(), WriteError> {
        html_sync! {
            <footer
                data-marketing-footer
                class="border-t border-black/10 bg-[#fdfcfc]/70 dark:border-white/10 dark:bg-zinc-950/55"
            >
                <div class="mx-auto grid max-w-[1400px] gap-10 px-4 py-12 sm:px-6 lg:grid-cols-[minmax(0,1fr)_auto] lg:px-8">
                    <div class="max-w-md">
                        <a href={routes::HOME} class="inline-flex text-zinc-950 dark:text-zinc-100">
                            {ProaBrand}
                        </a>
                        <p class="mt-4 text-sm leading-7 text-zinc-600 dark:text-zinc-300">
                            {site::TAGLINE}
                        </p>
                        <nav
                            data-footer-socials
                            aria-label="Social links"
                            class="mt-5 flex items-center gap-2"
                        >
                            {SocialLink::GitHub}
                            {SocialLink::Discord}
                            {SocialLink::X}
                            {SocialLink::Reddit}
                            {SocialLink::YouTube}
                        </nav>
                        // Temporarily hidden until the legal pages are ready.
                        /* <div class="mt-6 flex flex-col items-start gap-2 text-sm text-zinc-600 dark:text-zinc-400">
                            <a
                                href={routes::PRIVACY}
                                class="transition-colors hover:text-zinc-950 dark:hover:text-zinc-50"
                            >
                                "Privacy Policy"
                            </a>
                            <a
                                href={routes::TERMS}
                                class="transition-colors hover:text-zinc-950 dark:hover:text-zinc-50"
                            >
                                "Terms and Conditions"
                            </a>
                        </div> */
                    </div>
                    <nav aria-label="Footer navigation" class="grid grid-cols-2 gap-8 text-sm">
                        {EXPLORE_LINKS}
                        {RESOURCE_LINKS}
                    </nav>
                </div>
                <div class="border-t border-black/10 dark:border-white/10">
                    <div data-footer-fine-print class="mx-auto flex max-w-[1400px] flex-col gap-3 px-4 py-5 text-xs text-zinc-500 dark:text-zinc-500 sm:flex-row sm:items-center sm:justify-between sm:px-6 lg:px-8">
                        <p>"© "{site::ORGANIZATION}" All rights reserved."</p>
                        <p>"Rendered by Proa."</p>
                    </div>
                </div>
            </footer>
        }
        .render(cx)
    }
}
