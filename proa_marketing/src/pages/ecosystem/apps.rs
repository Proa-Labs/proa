// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

use crate::data::{routes, site};

use axum::response::Html;
use proa_core::{DataLoader, WebContext, WebRenderSync, WriteBuf, WriteError};
use proa_macros::html_sync;

use crate::layout::{render_page, PageMeta};

use super::data::{ecosystem_data, AppStatus, AppVisual, EcosystemApp, EcosystemData};
use super::layout::{DirectoryControls, EcosystemPage};

pub(crate) fn render(path: &'static str) -> Html<String> {
    render_page(
        PageMeta {
            title: "Ecosystem Apps - Proa",
            description:
                "Production applications built on Proa: booking platforms, realtime dashboards, storefronts, and agent consoles.",
            path,
        },
        EcosystemPage {
            section: "Apps",
            title: "Apps and showcases built on Proa.",
            description: "Production surfaces and reference recreations rendered by Proa, from live sites to benchmarkable showcase pages.",
            content: EcosystemAppsPage { data: ecosystem_data() },
            class: None,
        },
    )
}

const REFERENCE_SHOWCASE_VIDEO_URL: &str =
    "https://pub-4b6fd181929c45ccb532e271c8671f26.r2.dev/showcase.mp4";
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PlatformDownloadKind {
    AppleSilicon,
    Linux,
    Windows,
    Docker,
}

#[derive(Debug, Clone, Copy)]
struct PlatformDownloadOption {
    kind: PlatformDownloadKind,
    href: &'static str,
    action: &'static str,
}

const PLATFORM_DOWNLOAD_OPTIONS: &[PlatformDownloadOption] = &[
    PlatformDownloadOption {
        kind: PlatformDownloadKind::AppleSilicon,
        href: "https://pub-cf0f833f7be646a38360802f5e0c7829.r2.dev/playground/proa-playground-aarch64-apple-darwin.tar.gz",
        action: "Download for Apple Silicon",
    },
    PlatformDownloadOption {
        kind: PlatformDownloadKind::Linux,
        href: "https://pub-cf0f833f7be646a38360802f5e0c7829.r2.dev/playground/proa-playground-x86_64-unknown-linux-gnu.tar.gz",
        action: "Download for Linux",
    },
    PlatformDownloadOption {
        kind: PlatformDownloadKind::Windows,
        href: "https://pub-cf0f833f7be646a38360802f5e0c7829.r2.dev/playground/proa-playground-x86_64-pc-windows-msvc.zip",
        action: "Download for Windows",
    },
    PlatformDownloadOption {
        kind: PlatformDownloadKind::Docker,
        href: "/docs/ffi#docker",
        action: "Run with Docker",
    },
];

struct EcosystemAppsPage<'a> {
    data: &'a EcosystemData<'a>,
}

struct EcosystemAppCard<'a> {
    app: &'a EcosystemApp<'a>,
}

struct EcosystemAppCardBody<'a> {
    app: &'a EcosystemApp<'a>,
}

struct AppVisualPreview<'a> {
    visual: AppVisual<'a>,
}

struct AppStatusBadge {
    status: AppStatus,
}

struct ReferenceShowcases;
struct PlatformDownloadCta;
struct PlatformDownloadMenuItem {
    option: PlatformDownloadOption,
}
struct PlatformDownloadBadge {
    kind: PlatformDownloadKind,
}
struct ShowcaseChevronDownIcon;
struct ShowcaseArrowUpRightIcon;

impl<L: DataLoader, B: WriteBuf> WebRenderSync<L, B> for ShowcaseChevronDownIcon {
    fn render(self, cx: &mut WebContext<L, B>) -> Result<(), WriteError> {
        html_sync! {
            <svg
                viewBox="0 0 20 20"
                class="size-3.5"
                fill="none"
                stroke="currentColor"
                stroke-width="1.8"
                stroke-linecap="round"
                stroke-linejoin="round"
                aria-hidden="true"
            >
                <path d="m6 8 4 4 4-4" />
            </svg>
        }
        .render(cx)
    }
}

impl<L: DataLoader, B: WriteBuf> WebRenderSync<L, B> for ShowcaseArrowUpRightIcon {
    fn render(self, cx: &mut WebContext<L, B>) -> Result<(), WriteError> {
        html_sync! {
            <svg
                viewBox="0 0 24 24"
                class="size-3.5"
                fill="none"
                stroke="currentColor"
                stroke-width="2"
                stroke-linecap="round"
                stroke-linejoin="round"
                aria-hidden="true"
            >
                <path d="M7 17 17 7" />
                <path d="M7 7h10v10" />
            </svg>
        }
        .render(cx)
    }
}

impl<L: DataLoader, B: WriteBuf> WebRenderSync<L, B> for PlatformDownloadBadge {
    fn render(self, cx: &mut WebContext<L, B>) -> Result<(), WriteError> {
        match self.kind {
            PlatformDownloadKind::AppleSilicon => html_sync! {
                <span
                    class="inline-flex size-7 shrink-0 items-center justify-center rounded-full bg-[var(--docs-bg-3)]"
                    aria-hidden="true"
                >
                    <svg viewBox="0 0 24 24" class="size-3.5" fill="currentColor">
                        <path d="M16.7 2.1c.1 1.1-.3 2.2-1.1 3.1-.8.9-1.9 1.4-2.9 1.3-.1-1.1.3-2.2 1.1-3 .8-.9 1.9-1.4 2.9-1.4Z" />
                        <path d="M20.3 17.2c-.4.9-.7 1.3-1.2 2.1-.8 1.2-1.9 2.8-3.3 2.8-1.2 0-1.6-.8-3.3-.8s-2.1.8-3.3.8c-1.4 0-2.5-1.5-3.3-2.7-2.3-3.4-2.5-7.4-1.1-9.5 1-1.5 2.5-2.4 3.9-2.4 1.5 0 2.4.8 3.6.8 1.2 0 1.9-.8 3.6-.8 1.3 0 2.7.7 3.7 2-3.2 1.8-2.7 6.2.1 7.7Z" />
                    </svg>
                </span>
            }
            .render(cx),
            PlatformDownloadKind::Linux => html_sync! {
                <span
                    class="inline-flex size-7 shrink-0 items-center justify-center rounded-full bg-[var(--docs-bg-3)]"
                    aria-hidden="true"
                >
                    <svg
                        viewBox="0 0 24 24"
                        class="size-3.5"
                        fill="none"
                        stroke="currentColor"
                        stroke-width="1.9"
                        stroke-linecap="round"
                        stroke-linejoin="round"
                    >
                        <path d="M4.8 6.2h14.4a1.8 1.8 0 0 1 1.8 1.8v8a1.8 1.8 0 0 1-1.8 1.8H4.8A1.8 1.8 0 0 1 3 16V8a1.8 1.8 0 0 1 1.8-1.8Z" />
                        <path d="m7.2 9.5 2.2 2.2-2.2 2.2" />
                        <path d="M11.3 14h4.8" />
                    </svg>
                </span>
            }
            .render(cx),
            PlatformDownloadKind::Windows => html_sync! {
                <span
                    class="inline-flex size-7 shrink-0 items-center justify-center rounded-full bg-[var(--docs-bg-3)]"
                    aria-hidden="true"
                >
                    <svg viewBox="0 0 24 24" class="size-3.5" fill="currentColor">
                        <path d="M3.5 5.6 10.4 4.7v6.6H3.5V5.6Z" />
                        <path d="M11.4 4.6 20.5 3.3v8h-9.1V4.6Z" />
                        <path d="M3.5 12.3h6.9v6.7l-6.9-.9v-5.8Z" />
                        <path d="M11.4 12.3h9.1v8.1l-9.1-1.3v-6.8Z" />
                    </svg>
                </span>
            }
            .render(cx),
            PlatformDownloadKind::Docker => html_sync! {
                <span
                    class="inline-flex size-7 shrink-0 items-center justify-center rounded-full bg-[var(--docs-bg-3)]"
                    aria-hidden="true"
                >
                    <svg
                        viewBox="0 0 24 24"
                        class="size-3.5"
                        fill="none"
                        stroke="currentColor"
                        stroke-width="1.9"
                        stroke-linecap="round"
                        stroke-linejoin="round"
                    >
                        <path d="M5 10.5h14v5.8a2.2 2.2 0 0 1-2.2 2.2H7.2A2.2 2.2 0 0 1 5 16.3v-5.8Z" />
                        <path d="M7.5 7h3v3.5h-3Z" />
                        <path d="M10.5 7h3v3.5h-3Z" />
                        <path d="M13.5 7h3v3.5h-3Z" />
                        <path d="M10.5 3.5h3V7h-3Z" />
                    </svg>
                </span>
            }
            .render(cx),
        }
    }
}

impl<L: DataLoader, B: WriteBuf> WebRenderSync<L, B> for PlatformDownloadMenuItem {
    fn render(self, cx: &mut WebContext<L, B>) -> Result<(), WriteError> {
        let detail = match self.option.kind {
            PlatformDownloadKind::AppleSilicon => "aarch64-apple-darwin",
            PlatformDownloadKind::Linux => "x86_64 Linux tarball",
            PlatformDownloadKind::Windows => "Windows zip archive",
            PlatformDownloadKind::Docker => "Docker build guide",
        };
        html_sync! {
            <a
                href={self.option.href}
                class="flex items-center gap-2 rounded-xl px-2.5 py-2 text-sm hover:bg-[var(--docs-bg-2)] focus-visible:bg-[var(--docs-bg-2)]"
            >
                {PlatformDownloadBadge { kind: self.option.kind }}
                <span class="min-w-0 flex-1">
                    <span class="block font-medium text-[color:var(--docs-fg)]">
                        {self.option.action}
                    </span>
                    <span class="mt-0.5 block text-xs text-[color:var(--docs-fg-muted)]">
                        {detail}
                    </span>
                </span>
            </a>
        }
        .render(cx)
    }
}

impl<L: DataLoader, B: WriteBuf> WebRenderSync<L, B> for PlatformDownloadCta {
    fn render(self, cx: &mut WebContext<L, B>) -> Result<(), WriteError> {
        let default = PLATFORM_DOWNLOAD_OPTIONS[0];
        html_sync! {
            <div class="relative inline-flex rounded-full border border-[color:var(--docs-border)]">
                <a
                    href={default.href}
                    class="inline-flex items-center justify-center gap-2 rounded-l-full px-3 py-1.5 text-xs font-medium leading-tight transition-colors hover:bg-[var(--docs-bg-2)]"
                >
                    {PlatformDownloadBadge { kind: default.kind }}
                    <span class="flex flex-col items-start">
                        <span>"Download for "</span>
                        <span>"Apple Silicon"</span>
                    </span>
                </a>
                <div class="flex">
                    <button
                        type="button"
                        class="ecosystem-download-trigger inline-flex w-10 items-center justify-center rounded-r-full border-l border-[color:var(--docs-border)] hover:bg-[var(--docs-bg-2)]"
                        popovertarget="ecosystem-download-options"
                        aria-label="Choose another platform"
                    >
                        {ShowcaseChevronDownIcon}
                    </button>
                    <div
                        class="ecosystem-download-options"
                        id="ecosystem-download-options"
                        popover="auto"
                    >
                        <p class="px-3 pb-1.5 pt-1 font-mono text-[11px] uppercase tracking-[0.18em] text-[color:var(--docs-fg-muted)]">
                            "Native binary"
                        </p>
                        {for option in PLATFORM_DOWNLOAD_OPTIONS.iter().filter(|option| option.kind != PlatformDownloadKind::Docker) {
                                PlatformDownloadMenuItem { option: *option }
                            }}
                        <div class="my-1.5 h-px bg-[var(--docs-line)]"></div>
                        <p class="px-3 pb-1.5 pt-1 font-mono text-[11px] uppercase tracking-[0.18em] text-[color:var(--docs-fg-muted)]">
                            "Container"
                        </p>
                        {PlatformDownloadMenuItem {
                            option: PLATFORM_DOWNLOAD_OPTIONS[3],
                        }}
                    </div>
                </div>
            </div>
        }
        .render(cx)
    }
}

impl<L: DataLoader, B: WriteBuf> WebRenderSync<L, B> for ReferenceShowcases {
    fn render(self, cx: &mut WebContext<L, B>) -> Result<(), WriteError> {
        html_sync! {
            <section class="pb-16 pt-2" id="reference-showcases">
                <div class="site-container">
                    <div class="grid rounded-3xl border border-[color:var(--docs-border)] bg-[var(--docs-surface-faint)] lg:grid-cols-[minmax(0,1.12fr)_minmax(360px,0.88fr)]">
                        <div class="flex items-center rounded-t-3xl bg-[#111215] p-3 lg:rounded-l-3xl lg:rounded-tr-none">
                            <div class="w-full overflow-hidden rounded-2xl bg-black">
                                <video
                                    src={REFERENCE_SHOWCASE_VIDEO_URL}
                                    autoplay="autoplay"
                                    loop="loop"
                                    muted="muted"
                                    playsinline="playsinline"
                                    controls="controls"
                                    preload="metadata"
                                    poster={cx.url("public/images/synthetic/ecosystem-travel.svg")}
                                    class="aspect-video w-full bg-[#0b0b0d] object-cover"
                                >
                                    <source src={REFERENCE_SHOWCASE_VIDEO_URL} type="video/mp4" />
                                </video>
                            </div>
                        </div>
                        <div class="flex flex-col justify-center min-w-0 p-5 sm:p-8 lg:p-10">
                            <p class="ecosystem-section-label">"Reference showcases"</p>
                            <h2 class="mt-4 max-w-[16ch] text-3xl font-medium leading-[1.06] tracking-[-0.04em] text-[color:var(--docs-fg)] sm:text-[46px]">
                                "Real pages rendered by Proa."
                            </h2>
                            <p class="mt-5 max-w-[54ch] text-[15px] leading-7 text-[color:var(--docs-fg-muted)] sm:text-[16px]">
                                "Reference recreations and toy benchmarks for comparing Proa with other frameworks. Not affiliated with the referenced brands."
                            </p>
                            <div class="mt-7 flex flex-wrap gap-3">
                                <a
                                    href="/showcase/airbnb/proa"
                                    class="ecosystem-button ecosystem-button-primary"
                                >
                                    "Open Airbnb"
                                    {ShowcaseArrowUpRightIcon}
                                </a>
                                <a
                                    href="/showcase/nike/proa"
                                    class="ecosystem-button"
                                >
                                    "Open Nike"
                                </a>
                                <a
                                    href="/showcase/ebay/proa"
                                    class="ecosystem-button"
                                >
                                    "Open eBay"
                                </a>
                                <a
                                    href="/playground/airbnb/listing"
                                    class="ecosystem-button"
                                >
                                    "Open Playground"
                                </a>
                                <a
                                    href="/playground/github-pr/github-pr-diff"
                                    class="ecosystem-button"
                                >
                                    "GitHub"
                                </a>
                            </div>
                            <div class="mt-3">{PlatformDownloadCta}</div>
                        </div>
                    </div>
                </div>
            </section>
        }
        .render(cx)
    }
}

impl<L: DataLoader, B: WriteBuf> WebRenderSync<L, B> for AppStatusBadge {
    fn render(self, cx: &mut WebContext<L, B>) -> Result<(), WriteError> {
        match self.status {
            AppStatus::Live => html_sync! {
                <span class="inline-flex shrink-0 items-center gap-1.5 text-xs text-[#17623b] dark:text-[#8dd9a6]">
                    <span class="h-1.5 w-1.5 rounded-full bg-current"></span>
                    "Live"
                </span>
            }
            .render(cx),
        }
    }
}

impl<L: DataLoader, B: WriteBuf> WebRenderSync<L, B> for AppVisualPreview<'_> {
    fn render(self, cx: &mut WebContext<L, B>) -> Result<(), WriteError> {
        match self.visual {
            AppVisual::Screenshot { src, alt } => html_sync! {
                <div class="h-[180px] overflow-hidden bg-[var(--docs-bg-2)]">
                    <img
                        src={cx.url(src)}
                        alt={alt}
                        width="1440"
                        height="900"
                        loading="lazy"
                        decoding="async"
                        class="h-full w-full object-cover object-top"
                    />
                </div>
            }
            .render(cx),
        }
    }
}

impl<L: DataLoader, B: WriteBuf> WebRenderSync<L, B> for EcosystemAppCardBody<'_> {
    fn render(self, cx: &mut WebContext<L, B>) -> Result<(), WriteError> {
        let app = self.app;
        html_sync! {
            {AppVisualPreview { visual: app.visual }}
            <div class="p-4">
                <div class="flex items-center justify-between gap-2">
                    <div
                        data-app-title
                        class="text-base font-semibold text-[color:var(--docs-fg)]"
                    >
                        {app.name}
                    </div>
                    {AppStatusBadge { status: app.status }}
                </div>
                <div
                    data-app-kind
                    class="mt-0.5 text-sm leading-5 text-[color:var(--docs-fg-muted)]"
                >
                    {app.product_kind}
                </div>
            </div>
        }
        .render(cx)
    }
}

impl<L: DataLoader, B: WriteBuf> WebRenderSync<L, B> for EcosystemAppCard<'_> {
    fn render(self, cx: &mut WebContext<L, B>) -> Result<(), WriteError> {
        let app = self.app;
        if app.external {
            html_sync! {
                <a
                    href={app.href}
                    target="_blank"
                    rel="noreferrer noopener"
                    data-industry={app.industry}
                    class="ecosystem-app-card ecosystem-card group"
                >
                    {EcosystemAppCardBody { app }}
                </a>
            }
            .render(cx)
        } else {
            html_sync! {
                <a
                    href={app.href}
                    data-industry={app.industry}
                    class="ecosystem-app-card ecosystem-card group"
                >
                    {EcosystemAppCardBody { app }}
                </a>
            }
            .render(cx)
        }
    }
}

impl<L: DataLoader, B: WriteBuf> WebRenderSync<L, B> for EcosystemAppsPage<'_> {
    fn render(self, cx: &mut WebContext<L, B>) -> Result<(), WriteError> {
        let app_count = self.data.apps.len();

        html_sync! {
            {ReferenceShowcases}
            <section class="pb-16 pt-2" id="apps">
                <div class="site-container">
                    <div class="mb-7 flex flex-col gap-3 sm:flex-row sm:items-end sm:justify-between">
                        <div>
                            <p class="ecosystem-section-label">"App directory"</p>
                            <h2 class="mt-2 text-[30px] font-semibold leading-none tracking-[-0.04em] sm:text-[40px]">
                                "Sites and reference pages rendered by Proa."
                            </h2>
                        </div>
                        <p class="max-w-[46ch] text-sm leading-6 text-[color:var(--docs-fg-muted)]">
                            "Filter the production site, playground console, and brand-reference recreations from the same ecosystem surface."
                        </p>
                    </div>
                    {DirectoryControls {
                        filters: self.data.app_filters,
                        filter_id: "filter-bar",
                        search_id: "ecosystem-app-search",
                        search_label: "Search apps",
                        count_id: "count",
                        count: app_count,
                        class: None,
                    }}
                    <div
                        id="showcase-grid"
                        class="grid grid-cols-3 gap-4 max-[920px]:grid-cols-2 max-[560px]:grid-cols-1"
                    >
                        {for app in self.data.apps {
                            EcosystemAppCard { app }
                        }}
                    </div>
                    <div id="empty-state" class="hidden py-20 text-center">
                        <div class="font-mono text-[13px] text-[color:var(--docs-fg-muted)]">
                            "No sites match that search."
                        </div>
                        <button
                            id="clear-search"
                            class="mt-3 text-sm font-medium underline underline-offset-4"
                            type="button"
                        >
                            "Clear filters"
                        </button>
                    </div>
                </div>
            </section>
            <section class="pb-24">
                <div class="site-container">
                    <div class="ecosystem-callout rounded-3xl px-6 py-10 text-center sm:px-14 sm:py-16">
                        <h2 class="mb-3 text-3xl font-medium leading-tight tracking-[-0.04em] sm:text-[42px]">
                            "Built something on Proa?"
                        </h2>
                        <p class="mx-auto mb-6 max-w-prose text-base text-[color:var(--docs-fg-muted)]">
                            "Add your site to the showcase — it takes one pull request to join the directory."
                        </p>
                        <div class="flex flex-wrap justify-center gap-3">
                            <a
                                class="ecosystem-button ecosystem-button-primary"
                                href={site::GITHUB_URL}
                                rel="noreferrer noopener"
                                target="_blank"
                            >
                                "Add your project"
                            </a>
                            <a
                                class="ecosystem-button"
                                href={routes::DOCS}
                            >
                                "Submission guidelines"
                            </a>
                        </div>
                    </div>
                </div>
            </section>
        }
        .render(cx)
    }
}
