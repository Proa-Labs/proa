// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

use crate::count::Count;
use proa::{html, ComponentRole, DataLoader, RenderOutcome, WebContext, WebRender, WriteError};
use rsjs::{event_handler, rsjs};
use std::future::Future;

#[derive(Clone, Copy, Default, serde::Serialize, serde::Deserialize)]
pub struct Cart {
    pub items: u32,
    pub revision: u64,
}

pub struct Page {
    pub initial: Cart,
}

impl<L: DataLoader> WebRender<L> for Page {
    const ROLE: ComponentRole = ComponentRole::PAGE;

    async fn render_head(&self, cx: &mut WebContext<L>) -> Result<(), WriteError> {
        cx.head_mut().title("Live cart")
    }

    fn render(
        self,
        cx: &mut WebContext<L>,
    ) -> RenderOutcome<impl Future<Output = Result<(), WriteError>>> {
        RenderOutcome::pending(async move {
            html! {
                <!DOCTYPE html>
                <html lang="en">
                    <head>
                        <meta charset="utf-8" />
                        <meta name="viewport" content="width=device-width, initial-scale=1" />
                        {cx.head()}
                    </head>
                    <body>
                        <header>
                            "Cart ("
                            {proa::to_async(Count { initial: self.initial })}
                            ")"
                        </header>
                        <main>
                            <h1>"Live cart"</h1>
                            <p>"Open a second tab. Adding an item here updates both tabs."</p>
                            <p>
                                "Items in your cart "
                                {proa::to_async(Count { initial: self.initial })}
                            </p>
                            {Actions}
                        </main>
                    </body>
                </html>
            }
            .render(cx)
            .resolve()
            .await
        })
    }
}

struct Actions;

#[rsjs(component, client)]
impl<L: DataLoader> WebRender<L> for Actions {
    fn render(
        self,
        cx: &mut WebContext<L>,
    ) -> RenderOutcome<impl Future<Output = Result<(), WriteError>>> {
        RenderOutcome::pending(async move {
            // The server publishes to the initiating browser too, so these
            // mutations need no additional local invalidation.
            let add = rsjs::mutation::<String, ()>(
                rsjs::QueryKey::new(("add",)),
                rsjs::FetchRequest {
                    url: "/api/add/invalidate",
                    apply_base_path: true,
                    response: Some(rsjs::ResponseKind::Empty),
                    ..Default::default()
                },
                &[],
            );
            let push = rsjs::mutation::<String, ()>(
                rsjs::QueryKey::new(("push",)),
                rsjs::FetchRequest {
                    url: "/api/add/set",
                    apply_base_path: true,
                    response: Some(rsjs::ResponseKind::Empty),
                    ..Default::default()
                },
                &[],
            );
            let receipt = rsjs::mutation::<String, String>(
                rsjs::QueryKey::new(("receipt",)),
                rsjs::FetchRequest {
                    url: "/api/receipt",
                    apply_base_path: true,
                    response: Some(rsjs::ResponseKind::EventStream),
                    timeout_ms: Some(5_000),
                    ..Default::default()
                },
                &[],
            );
            let add_item = event_handler(|_: rsjs::MouseEvent<rsjs::elem::Button>| {
                add.run(String::new());
            });
            let push_item = event_handler(|_: rsjs::MouseEvent<rsjs::elem::Button>| {
                push.run(String::new());
            });
            let print = event_handler(|_: rsjs::MouseEvent<rsjs::elem::Button>| {
                receipt.run(String::new());
            });
            let stop = event_handler(|_: rsjs::MouseEvent<rsjs::elem::Button>| {
                receipt.cancel();
            });

            html! {
                <section data-cart-actions>
                    <button type="button" disabled={add.is_pending()} on_click={add_item()}>
                        "Add and refetch"
                    </button>
                    <button type="button" disabled={push.is_pending()} on_click={push_item()}>
                        "Add and push"
                    </button>
                    <p role="alert">
                        {if add.is_error() || push.is_error() { "Could not add item." } else { "" }}
                    </p>
                    <h2>"Receipt"</h2>
                    <button type="button" disabled={receipt.is_pending()} on_click={print()}>
                        "Print receipt"
                    </button>
                    <button type="button" disabled={!receipt.is_pending()} on_click={stop()}>
                        "Cancel"
                    </button>
                    <p aria-live="polite">{receipt.status()}" "{receipt.progress()}"%"</p>
                    <pre>{receipt.data().as_str()}</pre>
                </section>
            }
            .render(cx)
            .resolve()
            .await
        })
    }
}
