// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

mod fixture;

use proa_core::{DataLoader, WebContext, WebRenderSync, WriteError};
use rsjs::{rsjs, signal};

struct Numbers {
    start: u64,
    signed: i32,
}

#[rsjs(component, client)]
impl<L: DataLoader> WebRenderSync<L> for Numbers {
    fn render(self, cx: &mut WebContext<L>) -> Result<(), WriteError> {
        let note = signal::<Option<&'static str>>(None);
        let count = signal(7);
        let qty = signal(7_u32);
        let wide = signal(42_u64);
        let negative = signal(-3_i64);
        let inferred = signal(self.start);
        let signed = signal(self.signed);
        let selected = signal(23_i32);
        proa_macros::html_sync! {
            <div>
                <input id="note" aria-label="Note" bind_value={note} />
                <input id="echo" aria-label="Note copy" bind_value={note} />
                <input id="count" aria-label="Count" bind_value={count} />
                <p id="count-state">{count.get()}</p>
                <input id="qty" aria-label="Quantity" type="number" bind_value={qty} />
                <input id="wide" aria-label="Wide" bind_value={wide} />
                <input id="negative" aria-label="Negative" bind_value={negative} />
                <input id="inferred" aria-label="Inferred" bind_value={inferred} />
                <input id="signed" aria-label="Signed" bind_value={signed} />
                <select aria-label="Choose" id="choose" bind_selected={selected}>
                    <option value="01">"First"</option>
                    <option value="+023">"Last"</option>
                </select>
                <button
                    id="increment"
                    type="button"
                    on_click={|_| {
                    count.update(|n| n + 1);
                    qty.update(|n| n + 1_u32);
                    wide.update(|n| n + 1_u64);
                    selected.set(23_i32);
                }}
                >
                    "Add one"
                </button>
                <p id="values">
                    {proa_macros::text!("{}|{}|{}|{}|{}|{}", qty.get(),wide.get(),negative.get(),inferred.get(),signed.get(),selected.get())}
                </p>
            </div>
        }.render(cx)
    }
}

struct Profile {
    price: f64,
}

#[rsjs(component, client)]
impl<L: DataLoader> WebRenderSync<L> for Profile {
    fn render(self, cx: &mut WebContext<L>) -> Result<(), WriteError> {
        let form = rsjs::node_ref::<rsjs::HtmlFormElement>();
        let standard = signal(true);
        let record = signal("old");
        let label = signal("one");
        let amount = signal(1.5_f32);
        let subscribed = signal(false);
        let seats = signal(2_u32);
        let plan = signal(2_i32);
        let price = signal(self.price);
        let bio = signal("\nfirst & last");
        proa_macros::html_sync! {
            <form id="profile" ref={form}>
                <input type="hidden" id="record" name="record" bind_value={record} />
                <button
                    type="button"
                    id="save"
                    on_click={|_| {
                    record.set("new");
                    form.reset();
                }}
                >
                    "Save"
                </button>
                <input
                    aria-label="Standard"
                    type="radio"
                    id="standard"
                    name="plan"
                    bind_checked={standard}
                />
                <input aria-label="Guest" type="radio" id="guest" name="plan" />
                <input aria-label="Label" id="label" bind_value={label} />
                <input aria-label="Amount" id="amount" bind_value={amount} />
                <input aria-label="Price" id="price" bind_value={price} />
                <p id="price-state">{price.get()}</p>
                <textarea id="bio" aria-label="About" bind_value={bio}></textarea>
                <p id="bio-state">{bio.get()}</p>
                <select id="plan" aria-label="Plan" bind_selected={plan}>
                    <option value="01">"First"</option>
                    <option value="+02" selected>"Second"</option>
                </select>
                <p id="plan-state">{plan.get()}</p>
                <input aria-label="Seats" id="seats" bind_value={seats} />
                <input
                    aria-label="Subscribed"
                    type="checkbox"
                    id="subscribed"
                    bind_checked={subscribed}
                />
                <button id="restore" type="button" on_click={|_| form.reset()}>"Clear"</button>
                <button id="native" type="reset">"Reset"</button>
                <button
                    type="button"
                    id="replace"
                    on_click={|_| {
                    form.reset();
                    seats.set(10_u32);
                    seats.set(9_u32);
                }}
                >
                    "Replace"
                </button>
                <button id="pick" type="button" on_click={|_| standard.set(true)}>
                    "Standard"
                </button>
                <p id="profile-state">
                    {proa_macros::text!("{}|{}|{:.1}|{}|{}",standard.get(),label.get(),amount.get(),seats.get(),subscribed.get())}
                </p>
            </form>
        }.render(cx)
    }
}

struct Extras;

#[rsjs(component, client)]
impl<L: DataLoader> WebRenderSync<L> for Extras {
    fn render(self, cx: &mut WebContext<L>) -> Result<(), WriteError> {
        let premium = signal(false);
        let email = signal("original");
        let separate = signal(true);
        proa_macros::html_sync! {
            <div>
                <input
                    aria-label="Premium"
                    form="profile"
                    type="radio"
                    id="premium"
                    name="plan"
                    bind_checked={premium}
                />
                <input aria-label="Email" form="profile" id="email" bind_value={email} />
                <input
                    aria-label="Other"
                    type="radio"
                    id="other"
                    name="plan"
                    bind_checked={separate}
                />
                <p id="extras">
                    {proa_macros::text!("{}|{}|{}",premium.get(),email.get(),separate.get())}
                </p>
            </div>
        }.render(cx)
    }
}

fn main() {
    let mut cx = WebContext::new();
    Numbers { start: 7, signed: -8 }.render(&mut cx).unwrap();
    Profile { price: 10.0 }.render(&mut cx).unwrap();
    Extras.render(&mut cx).unwrap();
    fixture::write(cx);
}
