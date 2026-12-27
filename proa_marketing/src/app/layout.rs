// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

//! Navigation surrounds every site Page. Docs supplies its own main landmark
//! and navigation drawer. The marketing and editorial sections share a footer.

use axum::extract::OriginalUri;
use proa_core::{to_async, ComponentRole, RenderOutcome, WebContext, WebRender, WriteError};
use proa_framework_axum::Outlet;
use proa_macros::html;

use crate::components::{
    landing_shell::{SiteFooter, SiteHeader},
    search::SearchModal,
};

pub(super) struct Site<C = Outlet>(pub OriginalUri, pub C);

impl<C: WebRender> WebRender for Site<C> {
    const ROLE: ComponentRole = ComponentRole::LAYOUT;

    fn render(
        self,
        cx: &mut WebContext,
    ) -> RenderOutcome<impl std::future::Future<Output = Result<(), WriteError>>> {
        let Self(OriginalUri(uri), children) = self;
        let header = SiteHeader::for_path(uri.path());
        html! {
            {to_async(header)}
            {children}
            {SearchModal}
        }
        .render(cx)
    }
}

pub(super) struct Main<C = Outlet> {
    class: &'static str,
    children: C,
}

pub(super) fn marketing(children: Outlet) -> Main {
    Main {
        class: "landing-shell flex-1",
        children,
    }
}

pub(super) fn editorial(children: Outlet) -> Main {
    Main {
        class: "site-container editorial-shell flex-1",
        children,
    }
}

impl<C: WebRender> WebRender for Main<C> {
    const ROLE: ComponentRole = ComponentRole::LAYOUT;

    fn render(
        self,
        cx: &mut WebContext,
    ) -> RenderOutcome<impl std::future::Future<Output = Result<(), WriteError>>> {
        html! {
            <main id="main-content" class={self.class}>{self.children}</main>
            {to_async(SiteFooter::default())}
        }
        .render(cx)
    }
}

pub(super) fn missing(children: Outlet) -> Site {
    Site(OriginalUri(axum::http::Uri::from_static("/404")), children)
}
