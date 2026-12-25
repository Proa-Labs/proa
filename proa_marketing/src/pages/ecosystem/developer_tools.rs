// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

use crate::data::routes;

use axum::response::Html;
use proa_core::{DataLoader, WebContext, WebRenderSync, WriteBuf, WriteError};
use proa_macros::html_sync;

use crate::layout::{render_page, PageMeta};

use super::data::{ecosystem_data, EcosystemData, EcosystemTool, ToolVersionTone, ToolVisual};
use super::layout::{DirectoryControls, EcosystemPage};

pub(crate) fn render() -> Html<String> {
    render_page(
        PageMeta {
            title: "Ecosystem Developer Tools - Proa",
            description:
                "Libraries and developer tools for building Proa apps with UI components, typed islands, docs, code generation, and integrations.",
            path: routes::DEVELOPER_TOOLS,
        },
        EcosystemPage {
            section: "Developer tools",
            title: "Tools to build on Proa.",
            description: "Components, libraries, and tools for building Proa apps—from UI and typed islands to docs, code generation, and integrations.",
            content: EcosystemDeveloperToolsPage { data: ecosystem_data() },
            class: None,
        },
    )
}

struct EcosystemDeveloperToolsPage<'a> {
    data: &'a EcosystemData<'a>,
}

struct EcosystemToolCard<'a> {
    tool: &'a EcosystemTool<'a>,
}

struct ToolVisualPreview<'a> {
    visual: ToolVisual<'a>,
}

struct ToolVersionBadge<'a> {
    label: &'a str,
    tone: ToolVersionTone,
}

impl<L: DataLoader, B: WriteBuf> WebRenderSync<L, B> for ToolVersionBadge<'_> {
    fn render(self, cx: &mut WebContext<L, B>) -> Result<(), WriteError> {
        match self.tone {
            ToolVersionTone::Default => html_sync! {
                <span class="shrink-0 font-mono text-xs text-[color:var(--docs-fg-muted)]">
                    {self.label}
                </span>
            }
            .render(cx),
            ToolVersionTone::Beta => html_sync! {
                <span class="shrink-0 font-mono text-xs text-[#825209] dark:text-[#e8bd74]">
                    {self.label}
                </span>
            }
            .render(cx),
        }
    }
}

impl<L: DataLoader, B: WriteBuf> WebRenderSync<L, B> for ToolVisualPreview<'_> {
    fn render(self, cx: &mut WebContext<L, B>) -> Result<(), WriteError> {
        match self.visual {
            ToolVisual::Island { label } => html_sync! {
                <div class="flex h-[150px] flex-col gap-2 bg-[#f3eee6] p-5 text-[#18181b] dark:bg-[#111216] dark:text-zinc-100">
                    <div class="font-mono text-[10px] uppercase tracking-[0.16em] text-[#9b5a24] dark:text-[#ffb070]">
                        {label}
                    </div>
                    <div class="mt-1 rounded-[18px] border border-black/10 bg-white/85 p-3 shadow-[0_16px_42px_-34px_rgba(24,24,27,0.55)] dark:border-white/10 dark:bg-white/[0.06]">
                        <div class="flex items-center justify-between gap-2">
                            <span class="font-mono text-[10px] text-[color:var(--docs-fg-muted)]">
                                "signal"
                            </span>
                            <span class="rounded-full bg-[#dd7627]/15 px-2 py-0.5 font-mono text-[9px] text-[#9b5a24] dark:text-[#ffb070]">
                                "typed"
                            </span>
                        </div>
                        <div class="mt-3 grid grid-cols-3 gap-1.5">
                            <div class="h-8 rounded-lg bg-[#18181b] dark:bg-[#dd7627]"></div>
                            <div class="h-8 rounded-lg bg-black/[0.08] dark:bg-white/10"></div>
                            <div class="h-8 rounded-lg bg-black/[0.08] dark:bg-white/10"></div>
                        </div>
                    </div>
                </div>
            }
            .render(cx),
            ToolVisual::Components => html_sync! {
                <div class="flex h-[150px] flex-col gap-2 bg-[var(--docs-bg-2)] p-5">
                    <div class="font-mono text-[10px] uppercase tracking-[0.16em] text-[color:var(--docs-fg-muted)]">
                        "proa_ui"
                    </div>
                    <div class="mt-1 flex flex-wrap gap-2">
                        <span class="rounded-md bg-[#18181b] px-2.5 py-1 text-[11px] text-white dark:bg-[#dd7627] dark:text-[#1a0f06]">
                            "Button"
                        </span>
                        <span class="rounded-md border border-[#00000014] bg-white px-2.5 py-1 text-[11px] dark:border-white/10 dark:bg-white/[0.08]">
                            "Dialog"
                        </span>
                        <span class="rounded-md border border-[#00000014] bg-white px-2.5 py-1 text-[11px] dark:border-white/10 dark:bg-white/[0.08]">
                            "Tabs"
                        </span>
                        <span class="rounded-md border border-[#00000014] bg-white px-2.5 py-1 text-[11px] dark:border-white/10 dark:bg-white/[0.08]">
                            "CodeBlock"
                        </span>
                        <span class="rounded-md border border-[#00000014] bg-white px-2.5 py-1 text-[11px] dark:border-white/10 dark:bg-white/[0.08]">
                            "Chart"
                        </span>
                    </div>
                    <div class="mt-auto h-1.5 w-2/3 rounded bg-[#00000010] dark:bg-white/10"></div>
                </div>
            }
            .render(cx),
            ToolVisual::Cli { command, status } => html_sync! {
                <div class="flex h-[150px] flex-col gap-2 bg-[#0d0d0f] p-5 text-[#e6e7ea]">
                    <div class="flex gap-1.5">
                        <span class="h-[7px] w-[7px] rounded-full bg-[#ff5f57]"></span>
                        <span class="h-[7px] w-[7px] rounded-full bg-[#febc2e]"></span>
                        <span class="h-[7px] w-[7px] rounded-full bg-[#28c840]"></span>
                    </div>
                    <div class="mt-1 flex-1 font-mono text-[11px] leading-[1.7]">
                        <span class="text-[#dd7627]">"$"</span>
                        " "
                        {command}
                        <br />
                        <span class="text-[#4ec77f]">"✓"</span>
                        <span class="text-white/70">" generated src/pages"</span>
                        <br />
                        <span class="text-[#4ec77f]">"✓"</span>
                        <span class="text-white/70">" "{status}</span>
                    </div>
                </div>
            }
            .render(cx),
            ToolVisual::Crate { initial, command } => html_sync! {
                <div class="flex h-[150px] flex-col items-start justify-center gap-2 bg-[var(--docs-bg-2)] p-5">
                    <div class="flex h-12 w-12 items-center justify-center rounded-xl bg-[var(--docs-bg-3)] font-mono text-[20px] font-semibold">
                        {initial}
                    </div>
                    <div class="mt-2 font-mono text-[11px] text-[color:var(--docs-fg-muted)]">
                        {command}
                    </div>
                </div>
            }
            .render(cx),
            ToolVisual::DataBinding { label } => html_sync! {
                <div class="flex h-[150px] flex-col gap-2 bg-[#1a1320] p-5 text-[#e8d9f5]">
                    <div class="font-mono text-[10px] uppercase tracking-[0.16em] text-[#c79bf0]">
                        {label}
                    </div>
                    <div class="mt-1 flex-1 font-mono text-[11px] leading-[1.7] text-[#c9b6ff]">
                        "typed input"
                        <br />
                        <span class="text-[#ad90d9]">"->"</span>
                        " render context"
                        <br />
                        <span class="text-[#ad90d9]">"->"</span>
                        " HTML response"
                    </div>
                </div>
            }
            .render(cx),
            ToolVisual::Markdown => html_sync! {
                <div class="flex h-[150px] flex-col gap-2 bg-[#eef1f4] bg-[linear-gradient(#16202b08_1px,transparent_1px),linear-gradient(90deg,#16202b08_1px,transparent_1px)] bg-[length:18px_18px] p-5 text-[#16202b] dark:bg-[#1e262b] dark:bg-[linear-gradient(#ffffff08_1px,transparent_1px),linear-gradient(90deg,#ffffff08_1px,transparent_1px)]">
                    <div class="font-mono text-[10px] text-[#2a5994] dark:text-[#a0bfeb]">
                        "src/docs/*.mdx"
                    </div>
                    <div class="mt-1 flex flex-1 flex-col gap-2">
                        <div class="h-2.5 w-[80%] rounded bg-[#16202b18] dark:bg-white/15"></div>
                        <div class="h-2.5 w-[60%] rounded bg-[#16202b18] dark:bg-white/15"></div>
                        <div class="h-2.5 w-[70%] rounded bg-[#16202b18] dark:bg-white/15"></div>
                    </div>
                </div>
            }
            .render(cx),
            ToolVisual::Og => html_sync! {
                <div class="flex h-[150px] flex-col gap-2 bg-[#101114] p-5 text-white">
                    <div class="font-mono text-[10px] uppercase tracking-[0.16em] text-[#ffb070]">
                        "Open Graph"
                    </div>
                    <div class="mt-1 flex-1 rounded-[18px] border border-white/10 bg-white/[0.06] p-3">
                        <div class="h-5 w-24 rounded-full bg-[#dd7627]"></div>
                        <div class="mt-4 h-3 w-36 rounded-full bg-white/20"></div>
                        <div class="mt-2 h-3 w-24 rounded-full bg-white/12"></div>
                    </div>
                    <div class="font-mono text-[10px] text-white/70">"HTML -> PNG"</div>
                </div>
            }
            .render(cx),
        }
    }
}

impl<L: DataLoader, B: WriteBuf> WebRenderSync<L, B> for EcosystemToolCard<'_> {
    fn render(self, cx: &mut WebContext<L, B>) -> Result<(), WriteError> {
        let tool = self.tool;
        html_sync! {
            <a
                href={tool.href}
                data-industry={tool.category}
                class="ecosystem-tool-card ecosystem-card group"
            >
                {ToolVisualPreview { visual: tool.visual }}
                <div class="px-4 pb-3 pt-4">
                    <div class="flex items-center justify-between gap-2">
                        <div class="min-w-0 text-base font-semibold [overflow-wrap:anywhere]">
                            {tool.name}
                        </div>
                        {ToolVersionBadge {
                            label: tool.version,
                            tone: tool.version_tone,
                        }}
                    </div>
                    <div class="mt-0.5 text-sm leading-5 text-[color:var(--docs-fg-muted)]">
                        {tool.description}
                    </div>
                </div>
                <div class="mx-4 mb-4 flex flex-wrap content-start items-center gap-x-3 gap-y-1.5 border-t border-[color:var(--docs-line)] pt-3">
                    <span class="rounded-full bg-[var(--docs-bg-2)] px-2.5 py-1 text-xs text-[color:var(--docs-fg-dim)]">
                        {tool.kind}
                    </span>
                    <span class="min-w-0 break-words text-xs text-[color:var(--docs-fg-muted)]">
                        {tool.detail}
                    </span>
                    <span class="ml-auto whitespace-nowrap text-xs font-medium group-hover:underline">
                        {tool.cta_label}
                    </span>
                </div>
            </a>
        }
        .render(cx)
    }
}

impl<L: DataLoader, B: WriteBuf> WebRenderSync<L, B> for EcosystemDeveloperToolsPage<'_> {
    fn render(self, cx: &mut WebContext<L, B>) -> Result<(), WriteError> {
        let tool_count = self.data.tools.len();

        html_sync! {
            <section class="pb-16 pt-2" id="showcase">
                <div class="site-container">
                    {DirectoryControls {
                        filters: self.data.tool_filters,
                        filter_id: "filter-bar",
                        search_id: "ecosystem-tool-search",
                        search_label: "Search tools",
                        count_id: "count",
                        count: tool_count,
                        class: None,
                    }}
                    <div
                        id="showcase-grid"
                        class="grid grid-cols-3 gap-4 max-[920px]:grid-cols-2 max-[560px]:grid-cols-1"
                    >
                        {for tool in self.data.tools {
                            EcosystemToolCard { tool }
                        }}
                    </div>
                    <div id="empty-state" class="hidden py-20 text-center">
                        <div class="font-mono text-[13px] text-[color:var(--docs-fg-muted)]">
                            "No tools match that search."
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
                            "Built a tool for Proa?"
                        </h2>
                        <p class="mx-auto mb-6 max-w-prose text-base text-[color:var(--docs-fg-muted)]">
                            "Publish to the registry and reach every team building on Proa."
                        </p>
                        <div class="flex flex-wrap justify-center gap-3">
                            <a
                                class="ecosystem-button ecosystem-button-primary"
                                href={routes::REGISTRY}
                            >
                                "Publish a package"
                            </a>
                            <a
                                class="ecosystem-button"
                                href={routes::DOCS}
                            >
                                "Read the docs"
                            </a>
                        </div>
                    </div>
                </div>
            </section>
        }
        .render(cx)
    }
}
