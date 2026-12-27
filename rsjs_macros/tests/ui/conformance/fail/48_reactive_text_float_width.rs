#![allow(unused_imports)]
use proa_core::{DataLoader, WebContext, WebRenderSync, WriteError};

pub struct UnprovenFloatWidth;

#[rsjs::rsjs(component, client)]
impl<L: DataLoader> WebRenderSync<L> for UnprovenFloatWidth {
    fn render(self, cx: &mut WebContext<L>) -> Result<(), WriteError> {
        let price = rsjs::signal(0.615);
        proa_macros::html_sync! { <p>{proa_macros::text!("{:.2}", price.get())}</p> }.render(cx)
    }
}

fn main() {}
