// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

use super::Account;
use axum::http::StatusCode;
use axum_extra::extract::Cached;
use proa::{
    html_sync, md_sync, ComponentRole, MdRenderSync, SyncHeadOperation, WebContext, WebRenderSync,
    WriteError,
};

pub struct Billing {
    name: &'static str,
    plan: &'static str,
}

impl Billing {
    pub async fn load(Cached(account): Cached<Account>) -> Result<Self, StatusCode> {
        Ok(Self {
            name: account.name,
            plan: account.plan.ok_or(StatusCode::NOT_FOUND)?,
        })
    }
}

impl WebRenderSync for Billing {
    const ROLE: ComponentRole = ComponentRole::PAGE;

    fn render_head(&self, cx: &mut WebContext) -> impl SyncHeadOperation {
        cx.head_mut().title(format!("Billing for {}", self.name))
    }

    fn render(self, cx: &mut WebContext) -> Result<(), WriteError> {
        html_sync! {
            <main data-billing>
                <h1>"Billing for "{self.name}</h1>
                <p>"Current plan "{self.plan}</p>
            </main>
        }
        .render(cx)
    }
}

impl MdRenderSync for Billing {
    fn render_md(self, cx: &mut WebContext) -> Result<(), WriteError> {
        md_sync! { r#"
            # Billing for {self.name}

            Current plan {self.plan}
            "#
        }
        .render_md(cx)
    }
}
