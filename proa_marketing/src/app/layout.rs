// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

//! Navigation surrounds every site Page. Docs supplies its own main landmark
//! and navigation drawer. The marketing and editorial sections share a footer.

use axum::extract::OriginalUri;
use proa_core::{
    to_async, ClassList, ComponentRole, RenderOutcome, WebContext, WebRender, WriteError,
};
use proa_framework_axum::Outlet;
use proa_macros::html;

use crate::components::{
    landing_shell::{SiteFooter, SiteHeader},
    search::SearchModal,
};

pub(super) struct Site<C = ()> {
    header: SiteHeader,
    pub(super) class: Option<&'static str>,
    children: C,
}

impl<C> Site<C> {
    pub(super) fn new(OriginalUri(uri): OriginalUri, children: C) -> Self {
        Self {
            header: SiteHeader::for_path(uri.path()),
            class: None,
            children,
        }
    }
}

impl<C: WebRender> WebRender for Site<C> {
    const ROLE: ComponentRole = ComponentRole::LAYOUT;

    fn render(
        self,
        cx: &mut WebContext,
    ) -> RenderOutcome<impl std::future::Future<Output = Result<(), WriteError>>> {
        let mut header = self.header;
        header.class = self.class;
        html! {
            {to_async(header)}
            {self.children}
            {SearchModal}
        }
        .render(cx)
    }
}

pub(super) struct Main<C = ()> {
    base: &'static str,
    pub(super) class: Option<&'static str>,
    children: C,
}

pub(super) fn marketing(children: Outlet) -> Main<Outlet> {
    Main {
        base: "landing-shell flex-1",
        class: None,
        children,
    }
}

pub(super) fn editorial(children: Outlet) -> Main<Outlet> {
    Main {
        base: "site-container editorial-shell flex-1",
        class: None,
        children,
    }
}

impl<C: WebRender> WebRender for Main<C> {
    const ROLE: ComponentRole = ComponentRole::LAYOUT;

    fn render(
        self,
        cx: &mut WebContext,
    ) -> RenderOutcome<impl std::future::Future<Output = Result<(), WriteError>>> {
        let class = ClassList::<2>::new().add(self.base).add_opt(self.class);
        html! {
            <main id="main-content" data-site-main class={class}>{self.children}</main>
            {to_async(SiteFooter::default())}
        }
        .render(cx)
    }
}

pub(super) fn missing(children: Outlet) -> Site<Outlet> {
    Site::new(OriginalUri(axum::http::Uri::from_static("/404")), children)
}
