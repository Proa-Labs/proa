// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

use crate::app::Account;
use axum_extra::extract::Cached;
use proa::{html, ComponentRole, RenderOutcome, WebContext, WebRender, WriteError};
use std::future::Future;

pub struct Workspace<C>(pub Cached<Account>, pub C);

impl<C: WebRender> WebRender for Workspace<C> {
    const ROLE: ComponentRole = ComponentRole::LAYOUT;

    async fn render_head(&self, cx: &mut WebContext) -> Result<(), WriteError> {
        cx.head_mut().title_template("%s | Workspace")
    }

    fn render(
        self,
        cx: &mut WebContext,
    ) -> RenderOutcome<impl Future<Output = Result<(), WriteError>>> {
        let Self(Cached(account), child) = self;
        html! {
            <section data-workspace={account.id}>
                <aside>
                    <p>{account.name}</p>
                    <a href={cx.url("/")}>"Switch workspace"</a>
                </aside>
                {child}
            </section>
        }
        .render(cx)
    }
}
