// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

use proa::{axum::route_url, html_sync, SyncHeadOperation, WebContext, WebRenderSync, WriteError};

#[derive(Clone, Copy, Default)]
pub struct Overview {
    pub class: Option<&'static str>,
}

impl WebRenderSync for Overview {
    fn render_head(&self, cx: &mut WebContext) -> impl SyncHeadOperation {
        cx.head_mut().title("Overview")
    }

    fn render(self, cx: &mut WebContext) -> Result<(), WriteError> {
        let billing = route_url(cx, "/w/{org}/billing")?;
        html_sync! {
            <main data-overview class={self.class}>
                <h1>"Workspace overview"</h1>
                <a href={billing}>"Billing"</a>
            </main>
        }
        .render(cx)
    }
}
