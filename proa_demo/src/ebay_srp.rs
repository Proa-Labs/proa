// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: MIT OR Apache-2.0

pub use proa_showcase::ebay::srp::*;

use proa_core::shared::write_buf::WriteError as CoreWriteError;
use proa_core::{WebContext, WebRenderSync, WriteBuf};

/// Interactive variant: every card's watch-heart is an rsjs island,
/// so each listing toggles its heart locally without any framework JS.
/// The reusable eBay card markup lives in `proa_showcase`; this wrapper
/// supplies the demo-only rsjs heart slot.
pub struct InteractiveListingsList<'a> {
    pub listings: &'a [Listing],
}

impl<'a, L: ::proa_core::DataLoader, B: WriteBuf> WebRenderSync<L, B>
    for InteractiveListingsList<'a>
{
    #[inline]
    fn render(self, cx: &mut WebContext<L, B>) -> Result<(), CoreWriteError> {
        proa_macros::html_sync! {
            <ul class="srp-results srp-list clearfix">
                {for listing in self.listings {
                    Card {
                        listing,
                        heart_outer_class: INTERACTIVE_WATCH_HEART_CLASS,
                        heart: crate::ebay_srp_islands::WatchHeart,
                    }
                }}
            </ul>
        }
        .render(cx)
    }
}

/// Standalone FilterChips render. Spliced into the page header by the
/// playground's showcase handler so the chips sit above the `<ul>` the
/// eBay shell provides.
pub fn render_filter_chips_to_string() -> String {
    render_filter_chips_with_initial_to_string(crate::ebay_srp_islands::FilterChips::default())
}

/// Initial-state-aware variant of [`render_filter_chips_to_string`].
pub fn render_filter_chips_with_initial_to_string(
    chips: crate::ebay_srp_islands::FilterChips,
) -> String {
    proa_core::render_to_string(chips)
}

/// Interactive variant of `render_listings_to_string`: every card's
/// watch-heart is an rsjs island. The page that loads this output must
/// also load `rsjs::shared_runtime_js()` plus the per-island JS sources
/// from `rsjs::manifest()`.
pub fn render_listings_interactive_to_string(listings: &[Listing]) -> String {
    proa_core::render_to_string(InteractiveListingsList { listings })
}
