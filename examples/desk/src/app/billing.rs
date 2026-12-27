// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

use super::Account;
use proa::{
    html_sync, md_sync, ComponentRole, MdRenderSync, SyncHeadOperation, WebContext, WebRenderSync,
    WriteError,
};

// Shared by the title, the HTML and the Markdown.
const HEADING: &str = "Billing for";
const PLAN: &str = "Current plan";

pub struct Billing {
    pub account: Account,
    pub class: Option<&'static str>,
}

impl Billing {
    pub const fn new(account: Account) -> Self {
        Self {
            account,
            class: None,
        }
    }
}

impl WebRenderSync for Billing {
    const ROLE: ComponentRole = ComponentRole::PAGE;

    fn render_head(&self, cx: &mut WebContext) -> impl SyncHeadOperation {
        cx.head_mut()
            .title(format!("{HEADING} {}", self.account.name))
    }

    fn render(self, cx: &mut WebContext) -> Result<(), WriteError> {
        let account = self.account;
        html_sync! {
            <main data-billing class={self.class}>
                <h1>{HEADING}" "{account.name}</h1>
                <p>{PLAN}" "{account.plan}</p>
            </main>
        }
        .render(cx)
    }
}

impl MdRenderSync for Billing {
    fn render_md(self, cx: &mut WebContext) -> Result<(), WriteError> {
        let account = self.account;
        md_sync! { r#"
            # {HEADING} {account.name}

            {PLAN} {account.plan}
            "#
        }
        .render_md(cx)
    }
}
