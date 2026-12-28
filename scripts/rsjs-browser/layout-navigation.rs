// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

mod fixture;

use proa_core::{CspNonce, DataLoader, WebContext, WebRenderSync, WriteError};
use proa_stream::driver::out_of_order::{
    append_boundary_batch_script_with_nonce, append_boundary_template, format_boundary_chunk,
    format_boundary_chunk_with_nonce, format_boundary_timeout_chunk,
};
use rsjs::{rsjs, signal};

pub struct Counter;

#[rsjs(component, client)]
impl<L: DataLoader> WebRenderSync<L> for Counter {
    fn render(self, cx: &mut WebContext<L>) -> Result<(), WriteError> {
        let count = signal(0_u32);
        proa_macros::html_sync! {
            <button type="button" on_click={|_| count.update(|n| n + 1_u32)}>{count.get()}</button>
        }
        .render(cx)
    }
}

pub struct Toggle;

#[rsjs(component, client)]
impl<L: DataLoader> WebRenderSync<L> for Toggle {
    fn render(self, cx: &mut WebContext<L>) -> Result<(), WriteError> {
        let open = signal(false);
        proa_macros::html_sync! {
            <button type="button" on_click={|_| open.update(|v| !v)}>{open.get()}</button>
        }
        .render(cx)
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

    // Exercise both wire formats and a timeout, in the order the browser
    // receives them after the document shell.
    std::fs::write("runtime.html", proa_stream::inline_runtime_tag()).unwrap();
    let nonce = CspNonce::new("c3RyZWFtLW5vbmNl").unwrap();
    let mut tail = Vec::new();
    proa_stream::write_inline_runtime_tag(&mut tail, Some(&nonce)).unwrap();
    tail.extend(format_boundary_chunk(1, b"<span data-single>one</span>"));
    tail.extend(format_boundary_chunk_with_nonce(9, b"Ada", Some(&nonce)));
    append_boundary_template(&mut tail, 7, b"<span data-batch>seven</span>");
    append_boundary_template(&mut tail, 3, b"<span data-batch>three</span>");
    append_boundary_batch_script_with_nonce(&mut tail, &[7, 3], Some(&nonce));
    tail.extend(format_boundary_timeout_chunk(2));
    std::fs::write("tail.html", tail).unwrap();
}
