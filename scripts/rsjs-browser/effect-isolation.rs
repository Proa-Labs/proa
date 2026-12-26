// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

mod fixture;

use proa_core::{DataLoader, WebContext, WebRenderSync, WriteError};
use rsjs::{rsjs, signal};

struct Calculator;

#[rsjs(component, client)]
impl<L: DataLoader> WebRenderSync<L> for Calculator {
    fn render(self, cx: &mut WebContext<L>) -> Result<(), WriteError> {
        let divisor = signal(2_u32);
        let saved = signal(1_u32);
        let denominator = signal(2_u32);
        let quotient = rsjs::memo(|| rsjs::div_int::<u32>(8_u32, denominator.get()));
        let row = signal(1_u32);
        let result: rsjs::Query<&'static str> = rsjs::query_with_initial(
            rsjs::QueryKey::new(("result", row.get(), quotient.get())),
            "first",
            "/api/result",
            rsjs::QueryOptions::default(),
        );
        let next: rsjs::Query<&'static str> = rsjs::query_with_initial(
            rsjs::QueryKey::new(("result", 2_u32, 4_u32)),
            "second",
            "/api/result",
            rsjs::QueryOptions::default(),
        );
        proa_macros::html_sync! {
            <section>
                <p id="answer">{rsjs::div_int::<u32>(8_u32, divisor.get())}</p>
                <p id="saved">{saved.get()}</p>
                <p id="selected">{result.data().as_str()}</p>
                <p id="next">{next.data().as_str()}</p>
                <button
                    type="button"
                    id="fail"
                    on_click={|_| {
                    divisor.set(0_u32);
                    saved.update(|n| n + 1_u32);
                }}
                >
                    "Divide by zero"
                </button>
                <button type="button" id="repair" on_click={|_| divisor.set(4_u32)}>
                    "Repair"
                </button>
                <button
                    type="button"
                    id="fail-memo"
                    on_click={|_| {
                    denominator.set(0_u32);
                    row.set(2_u32);
                }}
                >
                    "Change query"
                </button>
                <button type="button" id="repair-memo" on_click={|_| denominator.set(2_u32)}>
                    "Restore quotient"
                </button>
            </section>
        }
        .render(cx)
    }
}

struct Counter;

#[rsjs(component, client)]
impl<L: DataLoader> WebRenderSync<L> for Counter {
    fn render(self, cx: &mut WebContext<L>) -> Result<(), WriteError> {
        let count = signal(0_u32);
        proa_macros::html_sync! {
            <button type="button" id="count" on_click={|_| count.update(|n| n + 1_u32)}>
                <span>{count.get()}</span>
            </button>
        }
        .render(cx)
    }
}

fn main() {
    let mut cx = WebContext::new();
    Calculator.render(&mut cx).unwrap();
    Counter.render(&mut cx).unwrap();
    fixture::write(cx);
}
