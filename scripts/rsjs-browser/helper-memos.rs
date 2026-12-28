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

struct Totals {
    name: String,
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
        let items = rsjs::memo(|| count(quantity.get()));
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
                <output id="direct">{proa_macros::text!("value {}", amount(price.get()))}</output>
            </section>
        }
        .render(cx)
    }
}

fn main() {
    let mut cx = WebContext::new();
    Totals {
        name: "SHOP".to_string(),
    }
    .render(&mut cx)
    .unwrap();
    fixture::write(cx);
}
