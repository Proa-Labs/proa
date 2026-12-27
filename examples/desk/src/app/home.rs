// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

use proa::{html_sync, ComponentRole, SyncHeadOperation, WebContext, WebRenderSync, WriteError};

#[derive(Clone, Copy, Default)]
pub struct Home {
    pub class: Option<&'static str>,
}

impl WebRenderSync for Home {
    const ROLE: ComponentRole = ComponentRole::PAGE;

    fn render_head(&self, cx: &mut WebContext) -> impl SyncHeadOperation {
        cx.head_mut().title("Home")
    }

    fn render(self, cx: &mut WebContext) -> Result<(), WriteError> {
        html_sync! {
            <main data-home class={self.class}>
                <h1>"Desk"</h1>
                <a href={cx.url("/w/acme")}>"Open Acme"</a>
            </main>
        }
        .render(cx)
    }
}
