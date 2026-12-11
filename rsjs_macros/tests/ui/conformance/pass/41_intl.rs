#![allow(unexpected_cfgs)]
#![allow(unused_imports)]

#[path = "../support.rs"]
mod support;

use rsjs::rsjs;
use support::*;

pub struct Intl;

#[rsjs(component, client)]
impl<L: proa_core::DataLoader, B: WriteBuf> WebRenderSync<L, B> for Intl {
    fn render(self, cx: &mut WebContext<L, B>) -> Result<(), WriteError> {
        let lang = signal(String::new());

        proa_macros::html_sync! {
            <div>
                <span>{rsjs::intl::format_date("en", "2025-10-12")}</span>
                <span>{rsjs::intl::format_date(lang.get(), "2025-10-12")}</span>
                <span>{rsjs::intl::format_date_with_style("en", "2025-10-15", "long")}</span>
                <span>{rsjs::intl::format_month_year("en", "2025-10-12")}</span>
                <span>{rsjs::intl::format_range("en", "2025-10-12", "2025-11-02")}</span>
                <span>{rsjs::intl::display_name(lang.get(), "region", "BR")}</span>
                <span>{rsjs::intl::display_name("en", "region", "BR")}</span>
                <span>{rsjs::intl::format_relative("en", 3_i64, "day")}</span>
                <span>{rsjs::intl::format_relative("en", -1_i32, "day")}</span>
                <span>{rsjs::intl::format_number("en", 1234_i64)}</span>
                <span>{rsjs::intl::format_number("en", 9007199254740993_i64)}</span>
                <span>{rsjs::intl::format_compact("en", 1200_i32)}</span>
                <span>{rsjs::intl::format_currency("en", 19.99_f64, "USD")}</span>
                <button
                    type="button"
                    on_click={|_| {
                    lang.set(rsjs::intl::format_date("en", "not-a-date"));
                    lang.set(rsjs::intl::format_date_with_style("en", "2025-10-15", "bogus"));
                    lang.set(rsjs::intl::display_name("en", "region", "ZZZ"));
                    lang.set(rsjs::intl::format_relative("en", 3_i64, "fortnight"));
                    lang.set(rsjs::intl::format_currency("en", 19.99_f64, "NOTACURRENCY"));
                }}
                >
                    "Fallbacks"
                </button>
                <span>{lang.get()}</span>
            </div>
        }
        .render(cx)
    }
}

fn main() {}
