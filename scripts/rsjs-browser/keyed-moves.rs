// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

mod fixture;

use proa_core::{DataLoader, WebContext, WebRenderSync, WriteError};
use rsjs::{rsjs, signal};

struct Queue {
    initial: Vec<String>,
}

#[rsjs(component, client)]
impl<L: DataLoader> WebRenderSync<L> for Queue {
    fn render(self, cx: &mut WebContext<L>) -> Result<(), WriteError> {
        let items: rsjs::Signal<Vec<String>> = signal(self.initial);
        proa_macros::html_sync! {
            <section>
                <button
                    id="rotate"
                    type="button"
                    on_click={|_| {
                    items.set(vec!["two".to_string(),"three".to_string(),"four".to_string(),"one".to_string()]);
                }}
                >
                    "Rotate"
                </button>
                <button
                    id="restore"
                    type="button"
                    on_click={|_| {
                    items.set(vec!["one".to_string(),"two".to_string(),"three".to_string(),"four".to_string()]);
                }}
                >
                    "Restore"
                </button>
                <ul id="queue">
                    {for item in items.get() {
                        proa_macros::html_sync! {
                            <li key={item} tabindex="-1">{item}</li>
                        }
                    }}
                </ul>
            </section>
        }.render(cx)
    }
}

fn main() {
    let mut cx = WebContext::new();
    let initial = ["one", "two", "three", "four"].map(String::from).into();
    Queue { initial }.render(&mut cx).unwrap();
    fixture::write(cx);
}
