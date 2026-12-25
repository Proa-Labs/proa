// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

use crate::data::{routes, site};
use const_format::concatcp;

use axum::response::Html;
use proa_core::{DataLoader, WebContext, WebRenderSync, WriteBuf, WriteError};
use proa_macros::html_sync;

use crate::layout::{render_page, PageMeta};

use super::data::{ecosystem_data, EcosystemData, RegistryRequest};
use super::layout::{DirectoryControls, EcosystemPage};

pub(crate) fn render() -> Html<String> {
    render_page(
        PageMeta {
            title: "Ecosystem Registry - Proa",
            description:
                "The Proa registry wishlist for components, adapters, data packages, and tooling.",
            path: routes::REGISTRY,
        },
        EcosystemPage {
            section: "Registry",
            title: "Tools we'd love the ecosystem to build.",
            description: "An open wishlist of packages, adapters, and integrations the community is asking for. Upvote what you'd use, or claim one and ship it — we'll feature it in Developer tools.",
            content: EcosystemRegistryPage { data: ecosystem_data() },
            class: None,
        },
    )
}

struct EcosystemRegistryPage<'a> {
    data: &'a EcosystemData<'a>,
}

struct RegistryRequestRow<'a> {
    request: &'a RegistryRequest<'a>,
}

struct RegistryRequestBadges<'a> {
    request: &'a RegistryRequest<'a>,
}

struct RegistryRequestDescription<'a> {
    request: &'a RegistryRequest<'a>,
}

struct RegistryRequestAction<'a> {
    request: &'a RegistryRequest<'a>,
}

struct RegistryDifficultyBadge<'a> {
    label: &'a str,
}

struct RegistryVoteIcon;
impl<L: DataLoader, B: WriteBuf> WebRenderSync<L, B> for RegistryVoteIcon {
    fn render(self, cx: &mut WebContext<L, B>) -> Result<(), WriteError> {
        html_sync! {
            <svg
                width="14"
                height="14"
                viewBox="0 0 24 24"
                fill="none"
                stroke="currentColor"
                stroke-width="2.4"
                stroke-linecap="round"
                stroke-linejoin="round"
                aria-hidden="true"
            >
                <polyline points="18 15 12 9 6 15" />
            </svg>
        }
        .render(cx)
    }
}

impl<L: DataLoader, B: WriteBuf> WebRenderSync<L, B> for RegistryDifficultyBadge<'_> {
    fn render(self, cx: &mut WebContext<L, B>) -> Result<(), WriteError> {
        html_sync! {
            <span class="rounded-full border border-[color:var(--docs-border)] px-2 py-0.5 font-mono text-[10px] text-[color:var(--docs-fg-muted)]">
                {self.label}
            </span>
        }
        .render(cx)
    }
}

impl<L: DataLoader, B: WriteBuf> WebRenderSync<L, B> for RegistryRequestBadges<'_> {
    fn render(self, cx: &mut WebContext<L, B>) -> Result<(), WriteError> {
        let request = self.request;
        if request.claimed {
            html_sync! {
                <span class="rounded-full bg-[var(--docs-bg-3)] px-2 py-0.5 font-mono text-[10px] text-[color:var(--docs-fg-muted)]">
                    {request.tag}
                </span>
                <span class="inline-flex items-center gap-1.5 rounded-full bg-[#1b7a44] px-2 py-0.5 font-mono text-[10px] text-white">
                    <span class="h-1.5 w-1.5 rounded-full bg-white"></span>
                    "Claimed"
                </span>
            }
            .render(cx)
        } else if let Some(difficulty) = request.difficulty {
            html_sync! {
                <span class="rounded-full bg-[var(--docs-bg-3)] px-2 py-0.5 font-mono text-[10px] text-[color:var(--docs-fg-muted)]">
                    {request.tag}
                </span>
                {RegistryDifficultyBadge { label: difficulty }}
            }
            .render(cx)
        } else {
            html_sync! {
                <span class="rounded-full bg-[var(--docs-bg-3)] px-2 py-0.5 font-mono text-[10px] text-[color:var(--docs-fg-muted)]">
                    {request.tag}
                </span>
            }
            .render(cx)
        }
    }
}

impl<L: DataLoader, B: WriteBuf> WebRenderSync<L, B> for RegistryRequestDescription<'_> {
    fn render(self, cx: &mut WebContext<L, B>) -> Result<(), WriteError> {
        let request = self.request;
        if let Some(builder) = request.builder {
            html_sync! {
                <div class="mt-1 max-w-[60ch] text-[13.5px] text-[color:var(--docs-fg-muted)]">
                    {request.description}
                    <span class="text-[color:var(--docs-fg)]">{builder}</span>
                    {request.description_suffix}
                </div>
            }
            .render(cx)
        } else {
            html_sync! {
                <div class="mt-1 max-w-[60ch] text-[13.5px] text-[color:var(--docs-fg-muted)]">
                    {request.description}
                </div>
            }
            .render(cx)
        }
    }
}

impl<L: DataLoader, B: WriteBuf> WebRenderSync<L, B> for RegistryRequestAction<'_> {
    fn render(self, cx: &mut WebContext<L, B>) -> Result<(), WriteError> {
        if self.request.claimed {
            html_sync! {
                <span class="shrink-0 px-4 py-2.5 font-mono text-[12px] text-[color:var(--docs-fg-muted)] max-[560px]:ml-[76px]">
                    "In progress"
                </span>
            }
            .render(cx)
        } else {
            html_sync! {
                <a
                    href={site::GITHUB_URL}
                    rel="noreferrer noopener"
                    target="_blank"
                    class="shrink-0 rounded-full border border-[color:var(--docs-border)] px-4 py-2.5 font-mono text-[12px] text-[color:var(--docs-fg)] transition-colors hover:border-[color:var(--docs-fg)] max-[560px]:ml-[76px]"
                >
                    "Claim →"
                </a>
            }
            .render(cx)
        }
    }
}

impl<L: DataLoader, B: WriteBuf> WebRenderSync<L, B> for RegistryRequestRow<'_> {
    fn render(self, cx: &mut WebContext<L, B>) -> Result<(), WriteError> {
        let request = self.request;
        let row_class = if request.claimed {
            "registry-request flex items-center gap-5 bg-[var(--docs-bg-2)] px-5 py-5 max-[560px]:flex-wrap"
        } else {
            "registry-request flex items-center gap-5 px-5 py-5 max-[560px]:flex-wrap"
        };

        html_sync! {
            <div
                data-cat={request.category}
                data-claimed={request.claimed.then_some("true")}
                class={row_class}
            >
                <button
                    class="registry-vote flex h-16 w-14 shrink-0 flex-col items-center justify-center gap-0.5 rounded-xl border border-[color:var(--docs-border)] transition-colors hover:bg-[var(--docs-bg-3)]"
                    type="button"
                    aria-label="Upvote request"
                    aria-pressed="false"
                >
                    {RegistryVoteIcon}
                    <span class="registry-vote-count font-mono text-[13px] font-medium">
                        {request.votes}
                    </span>
                </button>
                <div class="min-w-0 flex-1">
                    <div class="flex flex-wrap items-center gap-2.5">
                        <span class="text-[16px] font-semibold tracking-[-0.01em]">
                            {request.name}
                        </span>
                        {RegistryRequestBadges { request }}
                    </div>
                    {RegistryRequestDescription { request }}
                </div>
                {RegistryRequestAction { request }}
            </div>
        }
        .render(cx)
    }
}

impl<L: DataLoader, B: WriteBuf> WebRenderSync<L, B> for EcosystemRegistryPage<'_> {
    fn render(self, cx: &mut WebContext<L, B>) -> Result<(), WriteError> {
        let request_count = self.data.registry_requests.len();

        html_sync! {
            <section class="pb-16 pt-2" id="registry">
                <div class="site-container">
                    {if self.data.registry_requests.is_empty() {
                        html_sync! {
                            <div class="ecosystem-empty" data-registry-empty>
                                <p>"No requests yet."</p>
                            </div>
                        }
                    } else {
                        html_sync! {
                            {DirectoryControls {
                                filters: self.data.registry_filters,
                                filter_id: "registry-filter-bar",
                                search_id: "registry-search",
                                search_label: "Search requests",
                                count_id: "registry-count",
                                count: request_count,
                                class: None,
                            }}
                            <div
                                id="registry-list"
                                class="divide-y divide-[color:var(--docs-line)] rounded-2xl border border-[color:var(--docs-border)]"
                            >
                                {for request in self.data.registry_requests {
                                    RegistryRequestRow { request }
                                }}
                            </div>
                            <div id="registry-empty-state" class="hidden py-20 text-center">
                                <div class="font-mono text-[13px] text-[color:var(--docs-fg-muted)]">
                                    "No requests match that search."
                                </div>
                                <button
                                    id="registry-clear-search"
                                    class="mt-3 text-sm font-medium underline underline-offset-4"
                                    type="button"
                                >
                                    "Clear filters"
                                </button>
                            </div>
                        }
                    }}
                </div>
            </section>
            <section class="pb-24">
                <div class="site-container">
                    <div class="ecosystem-callout rounded-3xl px-6 py-10 text-center sm:px-14 sm:py-16">
                        <h2 class="mb-3 text-3xl font-medium leading-tight tracking-[-0.04em] sm:text-[42px]">
                            "Missing a tool you need?"
                        </h2>
                        <p class="mx-auto mb-6 max-w-prose text-base text-[color:var(--docs-fg-muted)]">
                            "Open a request and let the community vote — or claim one and we'll help you ship it."
                        </p>
                        <div class="flex flex-wrap justify-center gap-3">
                            <a
                                class="ecosystem-button ecosystem-button-primary"
                                href={concatcp!(site::ISSUES_URL, "/new")}
                                rel="noreferrer noopener"
                                target="_blank"
                            >
                                "Request a tool"
                            </a>
                            <a
                                class="ecosystem-button"
                                href={concatcp!(site::GITHUB_URL, "/blob/main/CONTRIBUTING.md")}
                            >
                                "Contributor guide"
                            </a>
                        </div>
                    </div>
                </div>
            </section>
        }
        .render(cx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_controls_follow_the_available_requests() {
        let render = |requests: &[RegistryRequest<'_>]| {
            let data = EcosystemData {
                registry_requests: requests,
                ..*ecosystem_data()
            };
            proa_core::render_to_string(EcosystemRegistryPage { data: &data })
        };

        let empty = render(&[]);
        assert!(empty.contains("data-registry-empty"));
        assert!(!empty.contains("data-directory-controls"));

        let request = RegistryRequest {
            category: "adapters",
            votes: 3,
            name: "Example adapter",
            tag: "adapter",
            difficulty: None,
            description: "Example request",
            builder: None,
            description_suffix: "",
            claimed: false,
        };
        let populated = render(&[
            request,
            RegistryRequest {
                claimed: true,
                ..request
            },
        ]);
        assert!(!populated.contains("data-registry-empty"));
        assert!(populated.contains("data-directory-controls"));
        assert_eq!(populated.matches(r#"data-cat="adapters""#).count(), 2);
        assert_eq!(populated.matches(r#"data-claimed="true""#).count(), 1);
        assert_eq!(
            populated.matches(r#"aria-label="Upvote request""#).count(),
            2
        );
    }
}
