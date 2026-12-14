// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

use proa_core::{ClassList, DataLoader, WebContext, WebRenderSync, WriteBuf, WriteError};
use proa_macros::html_sync;

use super::{brand::ProaLogoMark, theme_toggle::ThemeToggle};
use crate::data::{routes, site};

#[derive(Clone, Copy)]
pub(super) struct MobileMenu {
    pub(super) id: &'static str,
    pub(super) label: &'static str,
    home: &'static str,
    home_label: &'static str,
}

pub(super) const SITE_MENU: MobileMenu = MobileMenu {
    id: "site-mobile-navigation",
    label: "Browse site",
    home: routes::HOME,
    home_label: "Proa home",
};

pub(super) const DOCS_MENU: MobileMenu = MobileMenu {
    id: "docs-mobile-navigation",
    label: "Browse documentation",
    home: routes::DOCS,
    home_label: "Proa documentation home",
};

pub(super) struct MobileDrawer<C = ()> {
    pub(super) menu: MobileMenu,
    pub(super) children: C,
    pub(super) class: Option<&'static str>,
}

impl<L: DataLoader, B: WriteBuf, C: WebRenderSync<L, B>> WebRenderSync<L, B> for MobileDrawer<C> {
    fn render(self, cx: &mut WebContext<L, B>) -> Result<(), WriteError> {
        let classes = ClassList::<2>::new().add("site-drawer").add_opt(self.class);
        let docs = self.menu.home == routes::DOCS;
        let docs_brand = docs.then_some("");
        html_sync! {
            <aside
                id={self.menu.id}
                popover="auto"
                class={classes}
                data-site-drawer
                aria-label={self.menu.label}
            >
                <div class="site-drawer-header">
                    <a
                        data-docs-brand={docs_brand}
                        class="site-drawer-brand"
                        href={self.menu.home}
                        aria-label={self.menu.home_label}
                    >
                        {ProaLogoMark { class: "site-drawer-logo" }}
                        <strong>{site::NAME}</strong>
                    </a>
                    {if docs { ThemeToggle::new() }}
                    <button
                        type="button"
                        class="site-drawer-close"
                        popovertarget={self.menu.id}
                        popovertargetaction="hide"
                        aria-label="Close navigation"
                    >
                        "×"
                    </button>
                </div>
                {self.children}
            </aside>
        }
        .render(cx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drawer_brand_links_to_its_own_home_and_keeps_the_docs_marker() {
        for menu in [SITE_MENU, DOCS_MENU] {
            let html = proa_core::render_to_string(MobileDrawer {
                menu,
                children: (),
                class: Some("custom-drawer"),
            });
            assert!(html.contains(r#"class="site-drawer custom-drawer""#));
            let brand = html.split_once("<a ").unwrap().1.split_once('>').unwrap().0;
            assert_eq!(brand.contains("data-docs-brand"), menu.home == routes::DOCS);
            assert!(brand.contains(&format!(r#"href="{}""#, menu.home)));
        }
    }
}
