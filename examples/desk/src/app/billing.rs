// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

use super::Account;
use proa::{
    html_sync, md_sync, ComponentRole, MdRenderSync, SyncHeadOperation, WebContext, WebRenderSync,
    WriteError,
};

pub struct Billing(pub Account);

impl WebRenderSync for Billing {
    const ROLE: ComponentRole = ComponentRole::PAGE;

    fn render_head(&self, cx: &mut WebContext) -> impl SyncHeadOperation {
        cx.head_mut().title(format!("Billing for {}", self.0.name))
    }

    fn render(self, cx: &mut WebContext) -> Result<(), WriteError> {
        let Self(account) = self;
        html_sync! {
            <main data-billing>
                <h1>"Billing for "{account.name}</h1>
                <p>"Current plan "{account.plan}</p>
            </main>
        }
        .render(cx)
    }
}

impl MdRenderSync for Billing {
    fn render_md(self, cx: &mut WebContext) -> Result<(), WriteError> {
        let Self(account) = self;
        md_sync! { r#"
            # Billing for {account.name}

            Current plan {account.plan}
            "#
        }
        .render_md(cx)
    }
}
