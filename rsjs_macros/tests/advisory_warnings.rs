// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

//! Exercise actual test-target expansions. Each template intentionally triggers
//! an advisory in a normal build. Removing a tail expression or weakening a
//! `forbid` in generated code would make this test crate fail to compile.
#![deny(warnings)]
#![forbid(deprecated)]

use proa_core::{DataLoader, NoLoader, WebContext, WebRenderSync, WriteBuf, WriteError};
use proa_macros::{html, html_sync};
use rsjs::rsjs;

pub struct Actions;

#[rsjs(component, client)]
impl<L: DataLoader, B: WriteBuf> WebRenderSync<L, B> for Actions {
    fn render(self, cx: &mut WebContext<L, B>) -> Result<(), WriteError> {
        let active = rsjs::signal(false);
        html_sync! {
            <div on_click={|_| active.set(!active.get())}>"Apply"</div>
        }
        .render(cx)
    }
}

fn page() -> impl proa_core::WebRender<NoLoader> {
    html! {
        <img src="/photo" />
    }
}

#[test]
fn test_templates_keep_their_expression_types_without_advisory_helpers() {
    fn sync(_: impl WebRenderSync<NoLoader>) {}

    let button = html_sync! {
        <button></button>
    };
    sync(button);
    sync(Actions);
    let _page = page();
    html! {
        <button></button>
    };
}
