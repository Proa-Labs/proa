// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

mod fixture;

use proa_core::{DataLoader, WebContext, WebRenderSync, WriteError};
use rsjs::{rsjs, signal};

pub struct Counter;

#[rsjs(component, client)]
impl<L: DataLoader> WebRenderSync<L> for Counter {
    fn render(self, cx: &mut WebContext<L>) -> Result<(), WriteError> {
        let count = signal(0_u32);
        proa_macros::html_sync! {
            <button type="button" on_click={|_| count.update(|n| n + 1_u32)}>{count.get()}</button>
        }.render(cx)
    }
}

pub struct Toggle;

#[rsjs(component, client)]
impl<L: DataLoader> WebRenderSync<L> for Toggle {
    fn render(self, cx: &mut WebContext<L>) -> Result<(), WriteError> {
        let open = signal(false);
        proa_macros::html_sync! {
            <button type="button" on_click={|_| open.update(|v| !v)}>{open.get()}</button>
        }.render(cx)
    }
}

fn main() {
    let mut cx = WebContext::new();
    // Separate instances for the nav, aside, leaf and retained footer.
    Counter.render(&mut cx).unwrap();
    Counter.render(&mut cx).unwrap();
    Counter.render(&mut cx).unwrap();
    Counter.render(&mut cx).unwrap();
    Toggle.render(&mut cx).unwrap();
    fixture::write(cx);
}
