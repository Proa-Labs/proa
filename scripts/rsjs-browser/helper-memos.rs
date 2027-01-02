// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

mod fixture;

use proa_core::{DataLoader, WebContext, WebRenderSync, WriteError};
use rsjs::{rsjs, signal};

#[rsjs::client]
fn amount(value: f64) -> f64 {
    value
}

#[rsjs::client]
fn maybe_amount(value: Option<f64>) -> Option<f64> {
    value
}

#[rsjs::client]
fn count(value: i32) -> i32 {
    value
}

#[rsjs::client]
fn units(value: u32) -> u32 {
    value
}

#[rsjs::client]
fn maybe_units(value: u32) -> Option<u32> {
    Some(value)
}

#[rsjs::client]
fn lower(value: &str) -> String {
    value.to_lowercase()
}

#[rsjs::client]
fn has_label(label: Option<&str>) -> bool {
    label.is_some()
}

#[rsjs::client]
fn has_owned_label(label: Option<String>) -> bool {
    label.is_some()
}

#[rsjs::client]
fn is_empty_slice(values: &[i32]) -> bool {
    values.is_empty()
}

struct Totals {
    batch: i64,
    name: String,
    note: Option<String>,
    code: Option<&'static str>,
    available: Vec<i32>,
    pending: Vec<i32>,
}

#[rsjs(component, client)]
impl<L: DataLoader> WebRenderSync<L> for Totals {
    fn render(self, cx: &mut WebContext<L>) -> Result<(), WriteError> {
        let price = signal(1e40_f64);
        let quantity = signal(5_i32);
        let rate = signal(0.1_f32);
        let ordered = signal(9_u32);
        let choose = signal(true);
        let name: rsjs::Signal<String> = signal(self.name);
        let note: rsjs::Signal<&Option<String>> = signal(&self.note);
        let code: rsjs::Signal<Option<&str>> = signal(self.code);
        let available: rsjs::Signal<Vec<i32>> = signal(self.available);
        let pending: rsjs::Signal<&Vec<i32>> = signal(&self.pending);
        let badge = rsjs::memo(|| if choose.get() { code.get() } else { Some("fallback") });
        let sold_out = rsjs::memo(|| {
            is_empty_slice(if choose.get() { available.get() } else { pending.get() })
        });
        // proa-perf-ok: This test needs a temporary vec! literal to exercise borrowing a slice.
        let preset_empty = rsjs::memo(|| is_empty_slice(vec![1, 2]));
        let label = rsjs::memo(|| lower(name.get()));
        let price_label = signal(String::new());
        let count_label = signal(String::new());
        let shown_rate = rsjs::memo(|| if choose.get() { Some(rate.get()) } else { None });
        let nested_rate = rsjs::memo(|| {
            if choose.get() {
                Some(rate.get())
            } else if quantity.get() == 7_i32 {
                Some(0.5)
            } else {
                None
            }
        });
        let mirrored_rate = rsjs::memo(|| {
            if !choose.get() {
                Some(7.0)
            } else if quantity.get() > 0 {
                Some(rate.get())
            } else {
                None
            }
        });
        let computed_rate = rsjs::memo(|| {
            if choose.get() {
                if quantity.get() > 0 { Some(rate.get()) } else { None }
            } else {
                Some(3.5 * 2.0)
            }
        });
        let fallback_rate = rsjs::memo(|| if choose.get() { Some(rate.get()) } else { Some(0.5_f32) });
        let shown = rsjs::memo(|| amount(price.get()));
        let alias = rsjs::memo(|| shown.get());
        let optional = rsjs::memo(|| maybe_amount(Some(price.get())));
        let selected = rsjs::memo(|| {
            if choose.get() {
                maybe_amount(Some(price.get()))
            } else {
                maybe_amount(None)
            }
        });
        let conditional = rsjs::memo(|| {
            if choose.get() {
                maybe_amount(Some(price.get()))
            } else {
                None
            }
        });
        let wrapped = rsjs::memo(|| {
            if choose.get() {
                Some(amount(price.get()))
            } else {
                None
            }
        });
        let mixed = rsjs::memo(|| {
            if choose.get() {
                maybe_amount(Some(price.get()))
            } else {
                Some(price.get())
            }
        });
        let rechecked = rsjs::memo(|| maybe_amount(wrapped.get()));
        let title = rsjs::memo(|| {
            if choose.get() {
                Some("Details")
            } else {
                None
            }
        });
        let active = rsjs::memo(|| if choose.get() { units(ordered.get()) } else { 0 });
        let remaining = rsjs::memo(|| {
            if choose.get() {
                maybe_units(ordered.get())
            } else if quantity.get() == 7_i32 {
                Some(0)
            } else {
                None
            }
        });
        let confirmed = rsjs::memo(|| units(active.get()));
        let batch_seed = signal(self.batch);
        let batch: rsjs::Memo<i64> = rsjs::memo(|| {
            if choose.get() {
                batch_seed.get()
            } else {
                0
            }
        });
        let items = rsjs::memo(|| count(quantity.get()));
        // A computed string can feed both text and attribute bindings. Keep
        // reserved characters raw until each binding has an escape context.
        let summary = rsjs::memo(|| {
            proa_macros::text!(
                "<{}> & \"{}\" {:02} {:.1} {}",
                label.get(), selected.get(), quantity.get(), rate.get(), choose.get()
            )
        });
        let caption = rsjs::memo(|| lower(proa_macros::text!("{} ITEMS", items.get())));
        proa_macros::html_sync! {
            <section>
                <button
                    id="change"
                    type="button"
                    on_click={|_| {
                    price.set(7.0_f64);
                    quantity.set(7_i32);
                    name.set("CART".to_string());
                }}
                >
                    "Change"
                </button>
                <button id="toggle" type="button" on_click={|_| choose.set(!choose.get())}>
                    "Toggle"
                </button>
                <button
                    id="show-price"
                    type="button"
                    on_click={|_| {
                    let next = amount(price.get());
                    price_label.set(proa_macros::text!("value {}", next));
                }}
                >
                    "Show price"
                </button>
                <button
                    id="show-count"
                    type="button"
                    on_click={|_| {
                    let next = count(quantity.get());
                    count_label.set(proa_macros::text!("value {}", next));
                }}
                >
                    "Show count"
                </button>
                <output id="price-label">{price_label.get()}</output>
                <output id="count-label">{count_label.get()}</output>
                <output id="badge">{badge.get()}</output>
                <output id="has-note">{has_label(note.get())}</output>
                <output id="has-code">{has_owned_label(code.get())}</output>
                <output id="has-choice">
                    {has_label(if choose.get() { code.get() } else { Some("fallback") })}
                </output>
                <output id="sold-out">{sold_out.get()}</output>
                <output id="available-empty">{is_empty_slice(available.get())}</output>
                <output id="pending-empty">{is_empty_slice(pending.get())}</output>
                <output id="preset-empty">{preset_empty.get()}</output>
                <output id="selected" title={title.get()}>{selected.get()}</output>
                <output id="nested-rate">{nested_rate.get()}</output>
                <output id="mirrored-rate">{mirrored_rate.get()}</output>
                <output id="computed-rate">{computed_rate.get()}</output>
                <output id="fallback-rate">{fallback_rate.get()}</output>
                <output id="rate" title={shown_rate.get()}>{shown_rate.get()}</output>
                <output id="encoded">
                    {rsjs::encoding::base64_encode(if choose.get() { "café" } else { "abc" })}
                </output>
                <output id="decoded">
                    {rsjs::encoding::utf8_string(if choose.get() { "café" } else { "abc" })}
                </output>
                <output id="remaining">{remaining.get()}</output>
                <output id="label" title={label.get()}>{label.get()}" / "{label.get()}</output>
                <output id="units">{confirmed.get()}</output>
                <output id="next-batch" hidden={confirmed.get() == 0_u32}>
                    {batch.get() + 1_i64}
                </output>
                <output id="wrapped">{wrapped.get()}</output>
                <output id="rechecked">{rechecked.get()}</output>
                <output id="mixed">{mixed.get()}</output>
                <output id="conditional">{conditional.get()}</output>
                <output id="plain">{alias.get()}</output>
                <output id="optional">{optional.get()}</output>
                <output id="price" title={proa_macros::text!("value {}", shown.get())}>
                    {proa_macros::text!("value {}", alias.get())}
                </output>
                <output id="items">{proa_macros::text!("value {}", items.get())}</output>
                <output id="summary" title={summary.get()}>{summary.get()}</output>
                <output id="caption">{caption.get()}</output>
                <output id="direct">{proa_macros::text!("value {}", amount(price.get()))}</output>
            </section>
        }
        .render(cx)
    }
}

fn main() {
    let mut cx = WebContext::new();
    Totals {
        batch: 9_007_199_254_740_997,
        name: "SHOP".to_string(),
        note: Some("gift".to_string()),
        code: None,
        available: vec![42],
        pending: vec![],
    }
    .render(&mut cx)
    .unwrap();
    fixture::write(cx);
}
