// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

use std::fmt::Write as _;

use proa::{DataLoader, WebContext, WebRenderSync, WriteError};
use proa::html_sync;
use proa::rsjs::{self, rsjs};

use super::recipe::base;
use crate::model::RESOLVED;

/// The "Across the internet" narrated feed, the raw route tape behind it, and
/// the rate rail. The `FilterControls` and `PauseControl` islands send
/// document events to the WebSocket and replay engine in `origin.js`.
///
/// Pause covers the clock, counters and charts as well as incoming rows.
/// See [WCAG 2.2 SC 2.2.2](https://www.w3.org/WAI/WCAG22/Understanding/pause-stop-hide.html).
/// Both tables use [column headers, technique H63](https://www.w3.org/WAI/WCAG22/Techniques/html/H63).
pub struct LiveWire;

impl<L: DataLoader> WebRenderSync<L> for LiveWire {
    fn render(self, cx: &mut WebContext<L>) -> Result<(), WriteError> {
        // proa-perf-ok(scope): chart paths and spark bars are built once per
        // request for a guided demo page.
        let (vol_line_a, vol_line_w, vol_area_a) = volume_paths();
        let spark = spark_styles();
        html_sync! {
            <section
                data-live-wire
                class="grid grid-cols-[1fr_300px] border-b border-line"
            >
                <div class="relative border-r border-line">
                    <div class="flex items-center justify-between py-[13px] px-[22px] border-b border-line">
                        <div class="flex items-baseline gap-[14px]">
                            <span class="shrink-0 whitespace-nowrap font-display text-[18px] font-semibold tracking-[-0.02em]">
                                "Across the internet"
                            </span>
                        </div>
                        <div class="flex items-center gap-[14px] text-[10px] tracking-[0.12em] uppercase">
                            <span class="flex min-w-0 items-center gap-[7px] text-ink3">
                                <span
                                    data-feed-dot
                                    class="shrink-0 w-[6px] h-[6px] bg-ink3 animate-[org-pulse_1.6s_ease-in-out_infinite]"
                                ></span>
                                <span data-feed-status role="status">
                                    "Connecting to RIS Live…"
                                </span>
                            </span>
                            <span
                                data-clock
                                class="shrink-0 whitespace-nowrap text-ink4"
                            >
                                "00:00:00 UTC"
                            </span>
                            {PauseControl}
                        </div>
                    </div>
                    <template data-event-template>
                        <div class="flex items-baseline gap-[12px] py-[14px] px-[22px] border-b border-line-faint">
                            <span class="h-[6px] w-[6px] shrink-0 rounded-full -translate-y-[2px] bg-[var(--tone)]"></span>
                            <div class="min-w-0 flex-1">
                                <div data-headline class="text-[13px] text-ink"></div>
                                <div
                                    data-explanation
                                    class="text-[11px] leading-[1.6] text-ink3 mt-[4px] max-w-[78ch]"
                                ></div>
                                <div data-raw class="text-[10px] text-ink5 mt-[6px]"></div>
                            </div>
                            <span data-time class="text-[10px] text-ink4 shrink-0"></span>
                        </div>
                    </template>
                    <div
                        data-events
                        role="region"
                        aria-label="Recent route changes"
                        tabindex="0"
                        class="h-[clamp(12rem,40vh,20rem)] overflow-auto"
                    ></div>
                    <div
                        id="feed"
                        data-island="LiveRouteTape"
                        data-route-tape
                        class="relative border-t border-line"
                    >
                        <div class="flex items-center justify-between gap-[24px] py-[13px] px-[22px]">
                            <div class="flex items-baseline gap-[14px]">
                                <span class="font-display text-[18px] font-semibold tracking-[-0.02em]">
                                    "Every road sign, as it is posted"
                                </span>
                                <span class="text-[11px] text-ink4">
                                    "the unfiltered stream behind the explanations"
                                </span>
                            </div>
                            {FilterControls}
                        </div>
                        <div
                            data-tape-scroll
                            role="region"
                            aria-label="Route updates"
                            tabindex="0"
                            class="h-[340px] overflow-auto"
                        >
                            <table aria-label="Latest routes">
                                <thead data-tape-header>
                                    <tr>
                                        <th scope="col">"Time"</th>
                                        <th scope="col">"Type"</th>
                                        <th scope="col">"Address range"</th>
                                        <th scope="col">"Origin"</th>
                                        <th scope="col">"Route"</th>
                                        <th scope="col">"Seen at"</th>
                                    </tr>
                                </thead>
                                <tbody data-tape></tbody>
                            </table>
                        </div>
                    </div>
                </div>
                <aside>
                    <div class="py-[17px] px-[20px] border-b border-line">
                        <div class="whitespace-nowrap text-[9px] tracking-[0.18em] text-ink4 uppercase">
                            "Changes per minute · every RIS peer"
                        </div>
                        <div class="flex items-baseline gap-[10px] mt-[10px]">
                            <span
                                data-rate-announce
                                class="font-display text-[40px] font-semibold tracking-[-0.04em] text-cyan"
                            >
                                "—"
                            </span>
                            <span class="text-[10px] tracking-[0.12em] text-ink4 uppercase">
                                "announcements seen"
                            </span>
                        </div>
                        <div class="flex items-baseline gap-[10px] mt-[2px]">
                            <span
                                data-rate-withdraw
                                class="font-display text-[40px] font-semibold tracking-[-0.04em] text-red"
                            >
                                "—"
                            </span>
                            <span class="text-[10px] tracking-[0.12em] text-ink4 uppercase">
                                "withdrawals seen"
                            </span>
                        </div>
                        <div
                            data-spark
                            class="flex gap-[2px] items-end h-[42px] mt-[16px]"
                        >
                            {SparkBars { styles: &spark }}
                        </div>
                    </div>
                    <div class="py-[17px] px-[20px] border-b border-line">
                        <div class="text-[9px] tracking-[0.18em] text-ink4 uppercase mb-[12px]">
                            "Volume · typical day, illustrative"
                        </div>
                        <svg
                            viewBox="0 0 260 88"
                            width="100%"
                            height="88"
                            class="block"
                            role="img"
                            aria-label="Route change volume over 24 hours"
                        >
                            <line
                                x1="0"
                                y1="87"
                                x2="260"
                                y2="87"
                                stroke="var(--ink, #E5E1D6)"
                                stroke-opacity="0.12"
                            />
                            <path
                                d={vol_area_a.as_str()}
                                fill-opacity="0.14"
                                style="fill: var(--cyan, #3DE1E8);"
                            />
                            <path
                                d={vol_line_a.as_str()}
                                fill="none"
                                stroke-width="1.4"
                                style="stroke: var(--cyan, #3DE1E8);"
                            />
                            <path
                                d={vol_line_w.as_str()}
                                fill="none"
                                stroke-width="1.2"
                                stroke-opacity="0.85"
                                style="stroke: var(--red, #FF3B30);"
                            />
                        </svg>
                        <div class="flex justify-between text-[9px] tracking-[0.12em] text-ink5 uppercase mt-[5px]">
                            <span>"00:00"</span>
                            <span>"12:00"</span>
                            <span>"now"</span>
                        </div>
                    </div>
                    <div class="py-[17px] px-[20px]">
                        <div class="text-[9px] tracking-[0.18em] text-ink4 uppercase mb-[12px]">
                            "Recently resolved · replay"
                        </div>
                        {ResolvedItems}
                    </div>
                </aside>
            </section>
        }
        .render(cx)
    }
}

/// Tape filters: an rsjs island in the road-sign header that broadcasts the
/// selection to the plain-JS row engine through document events.
struct FilterControls;

#[rsjs(component, client)]
impl<L: DataLoader> WebRenderSync<L> for FilterControls {
    fn render(self, cx: &mut WebContext<L>) -> Result<(), WriteError> {
        // Keep the visible filter and its accessible state on the same signal.
        // https://www.w3.org/TR/wai-aria-1.2/#aria-pressed
        let selected = rsjs::signal(0_u32);
        html_sync! {
            <span
                data-tape-controls
                role="group"
                aria-label="Filter route updates"
                class="flex flex-wrap items-center gap-[8px]"
            >
                <button
                    type="button"
                    data-tape-filter="all"
                    tabindex="0"
                    aria-pressed={selected.get() == 0_u32}
                    on_click={|_| { selected.set(0_u32); rsjs::document::dispatch_event_with_detail("origin:filter", "all"); }}
                    class={base::FILTER}
                >
                    "All"
                </button>
                <button
                    type="button"
                    data-tape-filter="new"
                    tabindex="0"
                    aria-pressed={selected.get() == 1_u32}
                    on_click={|_| { selected.set(1_u32); rsjs::document::dispatch_event_with_detail("origin:filter", "new"); }}
                    class={base::FILTER}
                >
                    "New"
                </button>
                <button
                    type="button"
                    data-tape-filter="removed"
                    tabindex="0"
                    aria-pressed={selected.get() == 2_u32}
                    on_click={|_| { selected.set(2_u32); rsjs::document::dispatch_event_with_detail("origin:filter", "removed"); }}
                    class={base::FILTER}
                >
                    "Removed"
                </button>
            </span>
        }
        .render(cx)
    }
}

/// Pause toggle for both feeds, next to the clock.
struct PauseControl;

#[rsjs(component, client)]
impl<L: DataLoader> WebRenderSync<L> for PauseControl {
    fn render(self, cx: &mut WebContext<L>) -> Result<(), WriteError> {
        let paused = rsjs::signal(false);
        html_sync! {
            <button
                type="button"
                class="hv-cyan border border-line-strong bg-transparent [font-family:inherit] py-[4px] px-[11px] tracking-[0.14em] cursor-pointer text-ink text-[10px] uppercase"
                data-feed-pause
                tabindex="0"
                on_click={|_| { paused.update(|p| !p); rsjs::document::dispatch_event_with_detail("origin:pause", "toggle"); }}
            >
                {if paused.get() { html_sync! {
                    <span>"Resume"</span>
                } } else { html_sync! {
                    <span>"Pause"</span>
                } }}
            </button>
        }
        .render(cx)
    }
}

struct SparkBars<'a> {
    styles: &'a [String],
}
impl<L: DataLoader> WebRenderSync<L> for SparkBars<'_> {
    fn render(self, cx: &mut WebContext<L>) -> Result<(), WriteError> {
        for style in self.styles {
            html_sync! {
                <div style={proa::style_ok(style.as_str())}></div>
            }
            .render(cx)?;
        }
        Ok(())
    }
}

struct ResolvedItems;
impl<L: DataLoader> WebRenderSync<L> for ResolvedItems {
    fn render(self, cx: &mut WebContext<L>) -> Result<(), WriteError> {
        for (what, when) in RESOLVED {
            html_sync! {
                <div class="border-l-2 border-line-mid pt-[3px] pr-0 pb-[5px] pl-[10px] mb-[13px]">
                    <div class="text-[11px] text-ink leading-[1.5]">{*what}</div>
                    <div class="text-[10px] text-ink4 mt-[3px]">{*when}</div>
                </div>
            }
            .render(cx)?;
        }
        Ok(())
    }
}

// proa-perf-ok(scope): three short strings built once per request.
fn volume_paths() -> (String, String, String) {
    let mut line_a = String::new();
    let mut line_w = String::new();
    for i in 0..45u32 {
        let t = f64::from(i) / 44.0;
        let a = 0.42
            + 0.3 * (t * 6.1).sin()
            + 0.12 * (t * 19.0).sin()
            + if i == 29 { 0.32 } else { 0.0 };
        let w = 0.14 + 0.09 * (t * 7.4 + 1.0).sin() + if i == 29 { 0.4 } else { 0.0 };
        let a = a.clamp(0.05, 1.0);
        let w = w.clamp(0.03, 1.0);
        let x = (f64::from(i) / 44.0) * 260.0;
        let command = if i == 0 { "M" } else { " L" };
        let _ = write!(line_a, "{command}{x:.1},{:.1}", 87.0 - a * 78.0);
        let _ = write!(line_w, "{command}{x:.1},{:.1}", 87.0 - w * 78.0);
    }
    let area_a = format!("{line_a} L260,87 L0,87 Z");
    (line_a, line_w, area_a)
}

// proa-perf-ok(scope): 42 short strings once per request. The bars start as a
// flat, dim gauge; the client engine replaces them with real per-second
// message counts once the RIS Live socket delivers.
fn spark_styles() -> Vec<String> {
    (0..42u32)
        .map(|_| {
            "flex: 1; height: 6%; background: var(--cyan, #3DE1E8); opacity: 0.25;".to_string()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn route_filters_and_scrollers_are_accessible_before_client_startup() {
        let mut cx = WebContext::new();
        LiveWire.render(&mut cx).unwrap();
        let html = cx.into_output().into_string();
        let tags = || html.split('<').filter_map(|part| part.split_once('>').map(|(tag, _)| tag));
        for hook in ["data-events", "data-tape-scroll"] {
            let region = tags().find(|tag| tag.contains(hook)).unwrap();
            assert!(region.contains("role=\"region\""));
            assert!(region.contains("aria-label="));
            assert!(region.contains("tabindex=\"0\""));
        }
        assert_eq!(tags().filter(|tag| tag.contains("scope=\"col\"")).count(), 6);
        let filters: Vec<_> = tags().filter(|tag| tag.contains("data-tape-filter=")).collect();
        assert_eq!(filters.len(), 3);
        for filter in filters {
            if filter.contains("data-tape-filter=\"all\"") {
                assert!(filter.contains("aria-pressed=\"true\""));
            } else {
                assert!(filter.contains("aria-pressed=\"false\""));
            }
        }
    }
}
