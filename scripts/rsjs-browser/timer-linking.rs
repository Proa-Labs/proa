// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

mod fixture;

use proa_core::{DataLoader, WebContext, WebRenderSync, WriteError};
use rsjs::{rsjs, signal};

struct Clock;

#[rsjs(component, client)]
impl<L: DataLoader> WebRenderSync<L> for Clock {
    fn render(self, cx: &mut WebContext<L>) -> Result<(), WriteError> {
        let ticks = signal(0_u32);
        rsjs::interval(100, || ticks.update(|n| n + 1_u32));
        proa_macros::html_sync! {
            <p id="ticks">{ticks.get()}</p>
        }.render(cx)
    }
}

struct Search;

#[rsjs(component, client)]
impl<L: DataLoader> WebRenderSync<L> for Search {
    fn render(self, cx: &mut WebContext<L>) -> Result<(), WriteError> {
        let calls = signal(0_u32);
        let separate = signal(0_u32);
        let selected = signal("None");
        let filename = signal(String::new());
        let labels = ["First", "Second"];
        let text = signal(String::new());
        let current = signal(String::new());
        let quote: rsjs::Query<&'static str> = rsjs::query_with_initial(
            rsjs::QueryKey::new(("search", text.get())),
            "initial",
            "/api/search",
            rsjs::QueryOptions {
                stale_time_ms: 600_000,
                ..rsjs::QueryOptions::default()
            },
        );
        proa_macros::html_sync! {
            <div>
                <input
                    id="search"
                    aria-label="Search"
                    on_input={rsjs::debounce(|event| {
                    text.set(event.value());
                    current.set(event.current_target_id());
                    calls.update(|n| n + 1_u32);
                }, 250)}
                />
                <p id="text">{text.get()}</p>
                <p id="current">{current.get()}</p>
                <p id="calls">{calls.get()}</p>
                {for label in labels {
                    proa_macros::html_sync! {
                        <button class="row" type="button" on_click={rsjs::debounce(|_| {
                                selected.set(label);
                                separate.update(|n| n + 1_u32);
                            }, 250)}>
                            {rsjs::server_only(label)}
                        </button>
                    }
                }}
                <p id="separate">{separate.get()}</p>
                <p id="selected">{selected.get()}</p>
                <input
                    id="files"
                    aria-label="Attach"
                    type="file"
                    on_change={rsjs::debounce(|event: rsjs::ChangeEvent| {
                    if event.target_file_count() > 0_u32 {
                        filename.set(event.target_file_name_at(0));
                    } else {
                        filename.set("empty".to_string());
                    }
                }, 250)}
                />
                <p id="filename">{filename.get()}</p>
                <p id="quote">{quote.data().as_str()}</p>
            </div>
        }
        .render(cx)
    }
}

fn main() {
    let mut cx = WebContext::new();
    Clock.render(&mut cx).unwrap();
    Search.render(&mut cx).unwrap();
    fixture::write(cx);
}
