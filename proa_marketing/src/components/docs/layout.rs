// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

use proa_core::{
    to_async, ClassList, ComponentRole, RenderOutcome, WebContext, WebRender, WriteError,
};
use proa_docs::Docs;
use proa_macros::html;

use crate::components::mobile_nav::{MobileDrawer, DOCS_MENU};
use crate::endpoints::health::build_revision;

use super::sidebar::DocsSidebar;

pub(crate) struct DocsLayout<C = ()> {
    pub(crate) docs: &'static Docs,
    pub(crate) uri: axum::http::Uri,
    pub(crate) children: C,
    pub(crate) class: Option<&'static str>,
}

impl<C: WebRender> WebRender for DocsLayout<C> {
    const ROLE: ComponentRole = ComponentRole::LAYOUT;

    fn render(
        self,
        cx: &mut WebContext,
    ) -> RenderOutcome<impl std::future::Future<Output = Result<(), WriteError>>> {
        RenderOutcome::pending(async move {
            let active_path = self.uri.path();
            let root = self.docs.active_nav_root(active_path);
            // Readers from the preceding deployment still ask for articles
            // without either sidebar wrapper. New readers compare both wrappers.
            let article_only = cx
                .request()
                .headers()
                .get("x-proa-client")
                .is_some_and(|value| value == "docs-article");
            let sidebar = DocsSidebar {
                docs: self.docs,
                root: root.href,
                items: root.items,
                active_path,
            };
            let class = ClassList::<2>::new()
                .add("site-container docs-layout")
                .add_opt(self.class);
            html! {
                {if !article_only {
                    to_async(MobileDrawer { menu: DOCS_MENU, children: sidebar, class: None })
                }}
                <main
                    id="main"
                    class={class}
                    data-component="docs-page"
                    data-docs-collection="Docs"
                    data-docs-root={root.href}
                    data-docs-revision={build_revision()}
                    tabindex="-1"
                >
                    {if !article_only {
                        html! {
                            <aside class="docs-sidebar" aria-label="Docs sidebar">{to_async(sidebar)}</aside>
                        }
                    }}
                    {self.children}
                </main>
            }
            .render(cx)
            .resolve()
            .await
        })
    }
}
