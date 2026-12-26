// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

mod fixture;

use proa_core::{DataLoader, WebContext, WebRenderSync, WriteError};
use rsjs::{rsjs, signal};

pub struct Events;

#[rsjs(component, client)]
impl<L: DataLoader> WebRenderSync<L> for Events {
    fn render(self, cx: &mut WebContext<L>) -> Result<(), WriteError> {
        let clicks = signal(0_u32);
        let hovered = signal(false);
        let focus = signal(0_u32);
        let blur = signal(0_u32);
        let toggles = signal(0_u32);
        let before = signal(0_u32);
        let enters = signal(0_u32);
        let leaves = signal(0_u32);
        let scrolls = signal(0_u32);
        let popover = rsjs::node_ref::<rsjs::HtmlElement>();

        proa_macros::html_sync! {
            <section>
                <button
                    id="outer"
                    type="button"
                    on_click={|_| clicks.update(|n| n * 10_u32 + 1_u32)}
                >
                    <span id="marked" on_mouseover={|_| hovered.set(true)}>"Marked"</span>
                    <span id="both" on_click={|_| clicks.update(|n| n * 10_u32 + 2_u32)}>
                        "Both"
                    </span>
                    <span
                        id="stop"
                        on_click={|event| {
                            event.stop_propagation();
                            clicks.update(|n| n * 10_u32 + 3_u32);
                        }}
                    >
                        "Stop"
                    </span>
                </button>
                <div
                    id="group"
                    role="group"
                    tabindex="0"
                    on_focus={|_| focus.update(|n| n + 1_u32)}
                    on_blur={|_| blur.update(|n| n + 1_u32)}
                    on_pointerenter={|_| enters.update(|n| n + 1_u32)}
                    on_pointerleave={|_| leaves.update(|n| n + 1_u32)}
                    on_scroll={|_| scrolls.update(|n| n + 1_u32)}
                >
                    <input id="child" aria-label="Child" />
                    <div id="overflow" style="height: 20px; overflow: auto">
                        <div style="height: 80px">"Scroll"</div>
                    </div>
                </div>
                <div
                    id="direct"
                    style="height: 20px; overflow: auto"
                    on_scroll={|_| scrolls.update(|n| n + 1_u32)}
                >
                    <div style="height: 80px">"Scroll directly"</div>
                </div>
                <details id="details" on_toggle={|_| toggles.update(|n| n + 1_u32)}>
                    <summary>"More"</summary>
                    <p>"Details"</p>
                </details>
                <div
                    id="pop"
                    ref={popover}
                    popover=""
                    on_beforetoggle={|_| before.update(|n| n + 1_u32)}
                >
                    "Popover"
                </div>
                <button id="open" type="button" on_click={|_| popover.show_popover()}>
                    "Open"
                </button>
                <p id="clicks">{clicks.get()}</p>
                <p id="hovered">{hovered.get()}</p>
                <p id="focuses">{focus.get()}</p>
                <p id="blurs">{blur.get()}</p>
                <p id="toggles">{toggles.get()}</p>
                <p id="before">{before.get()}</p>
                <p id="enters">{enters.get()}</p>
                <p id="leaves">{leaves.get()}</p>
                <p id="scrolls">{scrolls.get()}</p>
            </section>
        }
        .render(cx)
    }
}

pub struct Deferred;

#[rsjs(component, client, strategy = "interaction:focus")]
impl<L: DataLoader> WebRenderSync<L> for Deferred {
    fn render(self, cx: &mut WebContext<L>) -> Result<(), WriteError> {
        let count = signal(0_u32);
        proa_macros::html_sync! {
            <div>
                <input id="deferred" aria-label="Search" on_focus={|_| count.update(|n| n + 1_u32)} />
                <p id="count">{count.get()}</p>
            </div>
        }.render(cx)
    }
}

fn main() {
    let mut cx = WebContext::new();
    Events.render(&mut cx).unwrap();
    Deferred.render(&mut cx).unwrap();
    fixture::write(cx);
}
