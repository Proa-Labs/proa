// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

//! Small standalone documents that docs pages embed with `<Demo />`.
//!
//! Docs articles are inert HTML by design, so a demo that must actually run is
//! served as its own page and framed. Each demo is a full document: it links the
//! site stylesheet, follows the shared theme, and emits its own rsjs runtime
//! tags. The framing page therefore needs no client code of its own.
//!
//! The enclosing tutorial and the demo share an origin. Both the demo and
//! the form result must be allowed in that frame.

use axum::{
    extract::Form,
    http::{header, HeaderValue, StatusCode},
    response::Response,
    routing::post,
    Router,
};
use proa_core::{
    ComponentRole, DataLoader, RenderOutcome, StaticRaw, WebContext, WebRenderSync, WriteBuf,
    WriteError,
};
use proa_framework_axum::{PageRoutes, Shell};
use proa_macros::{html, html_sync};
use serde::Deserialize;

use super::document::{STYLESHEET_PATH, THEME_BOOT};
use crate::components::demos::quantity_stepper::QuantityStepper;

const ATLAS_JACKET_SKU: &str = "atlas-jacket";
/// Price of the tutorial's example product, in whole dollars.
const ATLAS_JACKET_USD: i64 = 248;

/// Gallery shots, as `(src, alt)`. The tutorial's product is a jacket and every
/// photographic fixture in this repository is footwear, so these are original
/// geometric illustrations in the same house style as
/// `images/synthetic/product-shoe.svg`.
const ATLAS_JACKET_SHOTS: &[(&str, &str)] = &[
    (
        "public/images/synthetic/atlas-jacket-front.svg",
        "Atlas Jacket, front",
    ),
    (
        "public/images/synthetic/atlas-jacket-back.svg",
        "Atlas Jacket, back",
    ),
    (
        "public/images/synthetic/atlas-jacket-hood.svg",
        "Atlas Jacket, hood raised",
    ),
    (
        "public/images/synthetic/atlas-jacket-cuff.svg",
        "Atlas Jacket, zip and cuff detail",
    ),
];

pub(super) fn routes() -> Router {
    Router::new()
        .page_html("/demos/quantity-stepper", QuantityStepperDemo)
        .route("/demos/quantity-stepper/cart", post(add_to_cart))
        .document(DemoDocument::new)
}

#[derive(Deserialize)]
struct AddToCart {
    sku: String,
    qty: u32,
}

/// Echo what the form actually posted.
///
/// This is the point of the demo: the number the server receives comes from the
/// hidden input the island keeps up to date, and it is still posted when the
/// island never hydrates.
async fn add_to_cart(shell: Shell, Form(form): Form<AddToCart>) -> Result<Response, StatusCode> {
    if form.sku != ATLAS_JACKET_SKU || !(1..=99).contains(&form.qty) {
        return Err(StatusCode::BAD_REQUEST);
    }

    Ok(shell
        .render(CartReceipt {
            sku: form.sku,
            qty: form.qty,
            subtotal: i64::from(form.qty) * ATLAS_JACKET_USD,
        })
        .buffered()
        .await)
}

struct DemoDocument<C = ()> {
    class: Option<&'static str>,
    children: C,
}

impl<C> DemoDocument<C> {
    const fn new(children: C) -> Self {
        Self {
            class: None,
            children,
        }
    }
}

impl<C: proa_core::WebRender> proa_core::WebRender for DemoDocument<C> {
    const ROLE: ComponentRole = ComponentRole::LAYOUT;

    async fn render_head(&self, cx: &mut WebContext) -> Result<(), WriteError> {
        // Override the framework's DENY default only within the demo document.
        cx.response_mut().insert_header(
            header::X_FRAME_OPTIONS,
            HeaderValue::from_static("SAMEORIGIN"),
        );
        cx.head_mut().title("Quantity stepper demo")
    }

    fn render(
        self,
        cx: &mut WebContext,
    ) -> RenderOutcome<impl std::future::Future<Output = Result<(), WriteError>>> {
        html! {
            <!DOCTYPE html>
            <html lang="en" data-demo-document class={self.class}>
                <head>
                    <meta charset="utf-8" />
                    <meta name="viewport" content="width=device-width, initial-scale=1" />
                    <meta name="robots" content="noindex" />
                    {cx.head()}
                    <link rel="stylesheet" href={cx.url(STYLESHEET_PATH)} />
                    <script>{StaticRaw(THEME_BOOT)}</script>
                </head>
                <body class="docs-body demo-frame-body">
                    <main class="demo-frame-main">{self.children}</main>
                </body>
            </html>
        }
        .render(cx)
    }
}

/// The product gallery: a slide per shot, switched by the thumbnail rail.
///
/// The radios are the same inert pattern the docs containers use. Nothing here
/// is an island on purpose: the tutorial's claim is that exactly one component
/// on the page needs JavaScript, and a carousel that quietly needed a second
/// one would undercut it.
struct Gallery;

impl<L: DataLoader, B: WriteBuf> WebRenderSync<L, B> for Gallery {
    fn render(self, cx: &mut WebContext<L, B>) -> Result<(), WriteError> {
        html_sync! {
            <div class="demo-gallery">
                {for (index, (_, alt)) in ATLAS_JACKET_SHOTS.iter().enumerate() {
                    html_sync! {
                        <input
                            class="demo-gallery-radio"
                            type="radio"
                            name="atlas-jacket-shot"
                            id={gallery_input_id(index)}
                            checked={index == 0}
                            aria-label={*alt}
                        />
                    }
                }}
                <div class="demo-gallery-viewport">
                    <div class="demo-gallery-track">
                        {for (index, (src, alt)) in ATLAS_JACKET_SHOTS.iter().enumerate() {
                            html_sync! {
                                <img
                                    class="demo-gallery-shot"
                                    src={cx.url(src)}
                                    alt={*alt}
                                    width="600"
                                    height="600"
                                    loading={if index == 0 { "eager" } else { "lazy" }}
                                    decoding="async"
                                />
                            }
                        }}
                    </div>
                </div>
                <div class="demo-gallery-thumbs">
                    {for (index, (src, _)) in ATLAS_JACKET_SHOTS.iter().enumerate() {
                        html_sync! {
                            <label class="demo-gallery-thumb" for={gallery_input_id(index)}>
                                <img src={cx.url(src)} alt="" width="72" height="72" loading="lazy" />
                            </label>
                        }
                    }}
                </div>
            </div>
        }
        .render(cx)
    }
}

/// Ids are fixed per slide index, so the label/radio pairing is a compile-time
/// constant rather than a formatted string on the render path.
///
/// The length is also the number of slides the stylesheet can switch between:
/// `.demo-gallery-radio:nth-of-type(N):checked` is spelled out once per slide
/// in `styles/input.css`. A fifth shot would render a thumbnail that selects
/// nothing, so the assertion below turns that into a build failure.
const GALLERY_INPUT_IDS: [&str; 4] = [
    "atlas-jacket-shot-0",
    "atlas-jacket-shot-1",
    "atlas-jacket-shot-2",
    "atlas-jacket-shot-3",
];

const _: () = assert!(
    ATLAS_JACKET_SHOTS.len() == GALLERY_INPUT_IDS.len(),
    "every gallery shot needs an id, and every id needs a slide rule in styles/input.css"
);

fn gallery_input_id(index: usize) -> &'static str {
    GALLERY_INPUT_IDS[index]
}

#[derive(Clone, Copy)]
struct QuantityStepperDemo;

impl<L: DataLoader, B: WriteBuf> WebRenderSync<L, B> for QuantityStepperDemo {
    const ROLE: ComponentRole = ComponentRole::PAGE;

    fn render(self, cx: &mut WebContext<L, B>) -> Result<(), WriteError> {
        html_sync! {
            <div class="demo-pdp">
                <div class="demo-pdp-media">{Gallery}</div>
                <div class="demo-pdp-info">
                    <nav class="text-[11px] uppercase tracking-[0.16em] text-zinc-600 dark:text-zinc-400">
                        "Men / Outerwear"
                    </nav>
                    <h1 class="mt-2 text-xl font-medium leading-tight text-zinc-950 dark:text-zinc-50">
                        "Atlas Jacket"
                    </h1>
                    <p class="text-sm text-zinc-600 dark:text-zinc-400">
                        "Men's Weatherproof Shell"
                    </p>
                    <p class="mt-3 text-base font-medium text-zinc-950 dark:text-zinc-50">"$248"</p>
                    <p class="mt-3 text-sm leading-6 text-zinc-600 dark:text-zinc-400">
                        "Weatherproof shell with a quiet technical finish."
                    </p>
                    <form method="post" action="/demos/quantity-stepper/cart" class="mt-5">
                        <input type="hidden" name="sku" value={ATLAS_JACKET_SKU} />
                        {QuantityStepper {
                            unit_price: ATLAS_JACKET_USD,
                        }}
                        <button
                            class="mt-5 flex h-12 w-full items-center justify-center rounded-full bg-zinc-950 text-base font-medium text-white transition-opacity hover:opacity-80 dark:bg-zinc-50 dark:text-zinc-950"
                            type="submit"
                        >
                            "Add to Bag"
                        </button>
                    </form>
                    <div class="mt-5 border-t border-zinc-200 pt-3 text-xs text-zinc-600 dark:border-zinc-800 dark:text-zinc-400">
                        <p class="py-1">"Free standard shipping on orders over $150."</p>
                        <p class="py-1">"Free 60-day returns."</p>
                    </div>
                </div>
            </div>
        }
        .render(cx)
    }
}

struct CartReceipt {
    sku: String,
    qty: u32,
    subtotal: i64,
}

impl<L: DataLoader, B: WriteBuf> WebRenderSync<L, B> for CartReceipt {
    const ROLE: ComponentRole = ComponentRole::PAGE;

    fn render(self, cx: &mut WebContext<L, B>) -> Result<(), WriteError> {
        html_sync! {
            <div class="demo-receipt">
                <p class="text-[15px] font-medium text-zinc-950 dark:text-zinc-50">
                    "The server received"
                </p>
                <dl class="mt-3 grid grid-cols-[auto_1fr] gap-x-4 gap-y-1 font-mono text-sm text-zinc-600 dark:text-zinc-300">
                    <dt>"sku"</dt>
                    <dd>{self.sku}</dd>
                    <dt>"qty"</dt>
                    <dd>{self.qty}</dd>
                    <dt>"total"</dt>
                    <dd>"$"{self.subtotal}</dd>
                </dl>
                <a
                    class="mt-4 inline-block text-sm text-zinc-600 underline underline-offset-4 dark:text-zinc-400"
                    href="/demos/quantity-stepper"
                >
                    "Run it again"
                </a>
            </div>
        }
        .render(cx)
    }
}
