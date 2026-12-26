// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

mod fixture;

use proa_core::{DataLoader, WebContext, WebRenderSync, WriteError};
use rsjs::{rsjs, signal};

struct Label;

#[rsjs(component, client)]
impl<L: DataLoader> WebRenderSync<L> for Label {
    fn render(self, cx: &mut WebContext<L>) -> Result<(), WriteError> {
        let count = signal(1_u32);
        let flag = signal(true);
        proa_macros::html_sync! {
            <section>
                <button
                    type="button"
                    on_click={|_| {
                    count.update(|n| n + 1_u32);
                    flag.set(flag.get() == false);
                }}
                >
                    {proa_macros::text!("Item {:02}", count.get())}
                </button>
                <p title={proa_macros::text!("Item {:02}", count.get())}>
                    {proa_macros::text!("Item {:02}", count.get())}
                </p>
                <span title={proa_macros::text!("Active: {}", flag.get())}>
                    {proa_macros::text!("Active: {}", flag.get())}
                </span>
            </section>
        }
        .render(cx)
    }
}

fn main() {
    let mut cx = WebContext::new();
    Label.render(&mut cx).unwrap();
    Label.render(&mut cx).unwrap();
    fixture::write(cx);
}
