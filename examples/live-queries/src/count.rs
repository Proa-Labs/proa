// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

use crate::page::Cart;
use proa::{DataLoader, WebContext, WebRenderSync, WriteError};
use rsjs::rsjs;

pub struct Count {
    pub initial: Cart,
}

#[rsjs(component, client)]
impl<L: DataLoader> WebRenderSync<L> for Count {
    fn render(self, cx: &mut WebContext<L>) -> Result<(), WriteError> {
        let cart: rsjs::Query<Cart> = rsjs::query_with_initial(
            rsjs::QueryKey::new(("cart", "summary")),
            self.initial,
            cx.url("/api/cart"),
            rsjs::QueryOptions::default().refetch_on_sse(cx.url("/api/events")),
        );

        proa::html_sync! {
            <span data-cart-count>{cart.data().items}</span>
        }
        .render(cx)
    }
}
