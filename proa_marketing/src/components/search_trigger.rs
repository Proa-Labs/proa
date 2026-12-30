// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

use proa_core::{ClassList, DataLoader, WebContext, WebRenderSync, WriteBuf, WriteError};
use proa_macros::html_sync;

use super::icons::SearchIcon;

const SEARCH_TRIGGER_CLASS: &str = "search-trigger";

#[derive(Debug, Clone, Copy, Default)]
pub struct SearchTrigger {
    pub class: Option<&'static str>,
}

impl SearchTrigger {
    pub const fn new() -> Self {
        Self { class: None }
    }
}

impl<L: DataLoader, B: WriteBuf> WebRenderSync<L, B> for SearchTrigger {
    fn render(self, cx: &mut WebContext<L, B>) -> Result<(), WriteError> {
        let classes = ClassList::<2>::new()
            .add(SEARCH_TRIGGER_CLASS)
            .add_opt(self.class);

        html_sync! {
            <button
                type="button"
                class={classes}
                data-component="search-trigger"
                data-search-open="true"
                aria-keyshortcuts="Meta+k Control+k"
                aria-haspopup="dialog"
            >
                {SearchIcon {
                    class: Some("search-trigger-icon"),
                    ..SearchIcon::new(16)
                }}
                <span class="search-trigger-label">"Search"</span>
                <span class="search-trigger-kbds" aria-hidden="true">
                    <kbd>"⌘"</kbd>
                    <kbd>"K"</kbd>
                </span>
            </button>
        }
        .render(cx)
    }
}
