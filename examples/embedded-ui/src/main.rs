// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

use proa::{
    axum::RouteResponse, html_sync, rsjs, DataLoader, WebContext, WebRenderSync, WriteError,
};

struct Counter {
    initial: i64,
}

#[rsjs::rsjs(component, client)]
impl<L: DataLoader> WebRenderSync<L> for Counter {
    fn render(self, cx: &mut WebContext<L>) -> Result<(), WriteError> {
        let count = rsjs::signal::<i64>(self.initial);
        let increment = rsjs::event_handler(|_: rsjs::MouseEvent<rsjs::elem::Button>| {
            count.update(|value| value + 1)
        });

        html_sync! {
            <div data-counter>
                <button type="button" on_click={increment()}>"Add one"</button>
                <output aria-live="polite">{count.get()}</output>
            </div>
        }
        .render(cx)
    }
}

struct Document;

impl<L: DataLoader> WebRenderSync<L> for Document {
    fn render(self, cx: &mut WebContext<L>) -> Result<(), WriteError> {
        html_sync! {
            <!DOCTYPE html>
            <html lang="en">
                <head>
                    <meta charset="utf-8" />
                    <meta name="viewport" content="width=device-width, initial-scale=1" />
                    <link rel="stylesheet" href={cx.url("public/styles.css")} />
                    <title>"Embedded counter"</title>
                </head>
                <body>
                    <main>
                        <h1>"Counter"</h1>
                        {Counter { initial: 41 }}
                    </main>
                </body>
            </html>
        }
        .render(cx)
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let output = std::env::args_os()
        .nth(1)
        .ok_or("provide a new output directory")?;
    RouteResponse::ssr(Document).export_embedded_ui(output)?;
    Ok(())
}
