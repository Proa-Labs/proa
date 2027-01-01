// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

// Exercise the actual non-test expansion. Warnings are errors only under
// this consumer's explicit lint policy. Check locations on the authored tags.
#![deny(warnings)]
use proa_core::{WebContext, WebRenderSync, WriteBuf, WriteError};
use rsjs::rsjs;
pub struct Actions {
    label: &'static str,
}
#[rsjs(component, client)]
impl<L: proa_core::DataLoader, B: WriteBuf> WebRenderSync<L, B> for Actions {
    fn render(self, cx: &mut WebContext<L, B>) -> Result<(), WriteError> {
        let active = rsjs::signal(false);
        proa_macros::html_sync! {
            <section>
                <input placeholder="Name" />
                <button>
                    <svg aria-hidden="true" />
                </button>
                <span on_click={|_| active.set(!active.get())}>"Apply"</span>
                <div aria-label={self.label}>"Settings"</div>
                <div aria-label={if active.get() { "On" } else { "Off" }}>"Status"</div>
            </section>
        }
        .render(cx)
    }
}

fn main() {}
