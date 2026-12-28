// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

#[allow(unused_imports)]
use proa_core::{DataLoader, WebContext, WebRenderSync, WriteError};

pub struct Toggle;

#[rsjs::rsjs(component, client)]
impl<L: DataLoader> WebRenderSync<L> for Toggle {
    fn render(self, cx: &mut WebContext<L>) -> Result<(), WriteError> {
        let input = rsjs::node_ref::<rsjs::HtmlInputElement>();
        let checked = rsjs::memo(|| invert(input.checked()));
        proa_macros::html_sync! {
            <input type="checkbox" node_ref={input} checked={checked.get()} />
        }.render(cx)
    }
}

fn main() {}
