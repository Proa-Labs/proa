#![allow(unused_imports)]
use proa_core::{DataLoader, WebContext, WebRenderSync, WriteError};
use proa_macros::{html_sync, text};
use rsjs::{rsjs, signal};

#[derive(Debug)]
pub struct ServerOnlyText {
    pub code: u32,
}

pub struct ReactiveTextSnapshot {
    pub initial_quantity: u32,
    pub initial_sampled: String,
    pub initial_flag: bool,
    pub price: f64,
    pub server_only: ServerOnlyText,
}

#[rsjs(component, client)]
impl<L: DataLoader> WebRenderSync<L> for ReactiveTextSnapshot {
    fn render(self, cx: &mut WebContext<L>) -> Result<(), WriteError> {
        let quantity: rsjs::Signal<u32> = signal(self.initial_quantity);
        let subtotal = quantity.get() * 105_u32;
        let label = signal("<tag & value>".to_string()); // proa-perf-ok: fixture tests encoded string state
        let flag: rsjs::Signal<bool> = signal(self.initial_quantity % 2_u32 == 1_u32);
        let other = signal("fallback".to_string()); // proa-perf-ok: fixture tests conditional owned/borrowed branches
        let zero = signal(0.0_f64);
        let one = signal(1.0_f64);
        let ratio = signal(0.0_f64);
        let sampled = signal(self.initial_sampled);
        let size: rsjs::Signal<f64> = signal(self.price);
        let unknown_flag = signal(self.initial_flag);
        let active = text!("Active: {}", unknown_flag.get());
        html_sync! {
            <section>
                <button
                    type="button"
                    on_click={|_| {
                    quantity.update(|n| n + 1_u32);
                    label.set("<new & value>".to_string());
                    flag.update(|value| !value);
                    unknown_flag.set(flag.get());
                    ratio.set(if flag.get() { one.get() / zero.get() * -1.0_f64 } else { one.get() / zero.get() });
                }}
                >
                    "Add"
                </button>
                <p>{text!("Subtotal: ${}.{:02}", subtotal / 100_u32, subtotal % 100_u32)}</p>
                <p title={proa_macros::text!("Quantity {}", quantity.get())}>
                    "Before "
                    {::proa_macros::text!("{{{}}} {} {}", label.get(), quantity.get(), label.get())}
                    " After"
                </p>
                <p>
                    {text!("{} {}", if flag.get() { label.get() } else { other.get() }, label.get())}
                </p>
                <p>{text!("{} {:02} {:x} {:#X}", quantity.get(), 5_u32, -1_i32, -1_i64)}</p>
                <p>{text!("Ratio {}", ratio.get())}</p>
                <p>{text!("Size {:.1} MB {:>+9.3}|{:08.2}", size.get(), size.get(), size.get())}</p>
                <p title={text!("{:>16.8}", if flag.get() { label.get() } else { other.get().to_uppercase() })}>
                    {text!("{} {}", if flag.get() { label.get() } else { other.get().to_uppercase() }, label.get())}
                </p>
                <p>
                    {text!("{} {}", if flag.get() { sampled.get() } else { label.get() }, sampled.get())}
                </p>
                <p title={text!("Active: {}", flag.get())}>
                    {text!("{}", if flag.get() { "true" } else { "false" })}
                </p>
                <p title={active} data-state={active}>
                    {text!("Active: {}", if unknown_flag.get() { "true" } else { "false" })}
                </p>
                <p title={text!("Price {:.2}", self.price)}>{text!("{:.2}", self.price)}</p>
                <p>{text!("{:?}", self.server_only)}</p>
            </section>
        }
        .render(cx)
    }
}

pub struct FormattedFloatSnapshot {
    pub upper: f32,
    pub lower: f32,
    pub special: f64,
    pub flag: bool,
}

#[rsjs(component, client)]
impl<L: DataLoader> WebRenderSync<L> for FormattedFloatSnapshot {
    fn render(self, cx: &mut WebContext<L>) -> Result<(), WriteError> {
        let upper: rsjs::Signal<f32> = signal(self.upper);
        let lower: rsjs::Signal<f32> = signal(self.lower);
        let special: rsjs::Signal<f64> = signal(self.special);
        let flag: rsjs::Signal<bool> = signal(self.flag);
        let price = signal(10.0_f64);
        html_sync! {
            <section>
                <button
                    type="button"
                    on_click={|_| {
                    let current = upper.get();
                    if current >= 0.7 {
                        rsjs::local_storage::set_item("current", current);
                    }
                    match upper.get() {
                        0.7 => rsjs::local_storage::set_item("matched", upper.get()),
                        _ => rsjs::local_storage::remove_item("matched"),
                    }
                    upper.update(|value| value + 0.000000059604644775390625 + 0.000000059604644775390625);
                    flag.update(|value| !value);
                }}
                >
                    "Change"
                </button>
                <p data-level={upper.get()}>{text!("{:+}", upper.get() - lower.get())}</p>
                <p>{text!("{:+}", upper.get() + lower.get())}</p>
                <p>{text!("{:.2}", if flag.get() { upper.get() } else { 0.0 })}</p>
                <p>{text!("{:.9}", upper.get() * (0.1 + 0.2))}</p>
                <p>{text!("{:.9}", if flag.get() { upper.get() } else { 0.1 + 0.2 })}</p>
                <p>{text!("{:.2}", if upper.get() > (0.1 + 0.2) { upper.get() } else { 0.0 })}</p>
                <p>
                    {text!("{:+}", if upper.get() > (1.0 + 0.0000001) { upper.get() } else { lower.get() })}
                </p>
                <p>
                    {text!(
                        "{:.9}|{:.9}",
                        if upper.get() > (if flag.get() { 1.0000001 } else { 0.5 }) {
                            upper.get()
                        } else {
                            lower.get()
                        },
                        if (if flag.get() { 0.1 + 0.2 } else { upper.get() }) < lower.get() {
                            upper.get()
                        } else {
                            lower.get()
                        }
                    )}
                </p>
                <p title={text!("{:.2}", special.get() + 1.0)}>{text!("{:+}", special.get())}</p>
                <input aria-label="Uppercase" bind_value={upper} />
                <input aria-label="Special characters" bind_value={special} />
                <input aria-label="Price" type="number" bind_value={price} />
            </section>
        }
        .render(cx)
    }
}

fn main() {}
