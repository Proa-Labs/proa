// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

mod fixture;

use proa_core::{DataLoader, WebContext, WebRenderSync, WriteError};
use rsjs::{rsjs, signal};

struct Totals;

#[rsjs(component, client)]
impl<L: DataLoader> WebRenderSync<L> for Totals {
    fn render(self, cx: &mut WebContext<L>) -> Result<(), WriteError> {
        let count = signal(1_u32);
        let pairs = rsjs::memo(|| count.get() * 2_u32);
        let total = rsjs::memo(|| pairs.get() * 2_u32);
        let quote: rsjs::Query<&'static str> = rsjs::query_with_initial(
            rsjs::QueryKey::new(("quote", count.get(), total.get())),
            "initial",
            "/api/quote",
            rsjs::QueryOptions {
                stale_time_ms: 600_000,
                ..rsjs::QueryOptions::default()
            },
        );
        proa_macros::html_sync! {
            <div>
                <p id="quote">{quote.data().as_str()}</p>
                <p id="total">{total.get()}</p>
                <button type="button" id="change" on_click={|_| count.set(3_u32)}>"Change"</button>
                <button type="button" id="reset" on_click={|_| count.set(1_u32)}>"Reset"</button>
            </div>
        }
        .render(cx)
    }
}

fn main() {
    let mut cx = WebContext::new();
    Totals.render(&mut cx).unwrap();
    fixture::write(cx);
}
