// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

use crate::app::Account;
use proa::{html, ComponentRole, RenderOutcome, WebContext, WebRender, WriteError};
use std::future::Future;

pub struct Workspace<C = ()> {
    pub account: Account,
    pub children: C,
    pub class: Option<&'static str>,
}

impl<C> Workspace<C> {
    pub const fn new(account: Account, children: C) -> Self {
        Self {
            account,
            children,
            class: None,
        }
    }
}

impl<C: WebRender> WebRender for Workspace<C> {
    const ROLE: ComponentRole = ComponentRole::LAYOUT;

    async fn render_head(&self, cx: &mut WebContext) -> Result<(), WriteError> {
        cx.head_mut().title_template("%s | Workspace")
    }

    fn render(
        self,
        cx: &mut WebContext,
    ) -> RenderOutcome<impl Future<Output = Result<(), WriteError>>> {
        let Self {
            account,
            children,
            class,
        } = self;
        html! {
            <section data-workspace={account.id} class={class}>
                <aside>
                    <p>{account.name}</p>
                    <a href={cx.url("/")}>"Switch workspace"</a>
                </aside>
                {children}
            </section>
        }
        .render(cx)
    }
}
