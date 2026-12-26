// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

mod fixture;

use std::task::{Context, Poll, Waker};

use proa_core::{DataLoader, RenderOutcome, WebContext, WebRender, WriteError};
use rsjs::{rsjs, signal};

struct Records {
    last: u64,
    optional: Option<u64>,
}

#[rsjs(component, client)]
impl<L: DataLoader> WebRender<L> for Records {
    fn render(
        self,
        cx: &mut WebContext<L>,
    ) -> RenderOutcome<impl Future<Output = Result<(), WriteError>>> {
        RenderOutcome::pending(async move {
            let id = signal(9_007_199_254_740_993_u64);
            let small = signal(42_u64);
            let negative = signal(-7_i64);
            let optional = signal(self.optional);
            let first: rsjs::Query<&'static str> = rsjs::query_with_initial(
                rsjs::QueryKey::new(("row", 9_007_199_254_740_992_u64)),
                "even",
                "/api/row",
                rsjs::QueryOptions::default(),
            );
            let second: rsjs::Query<&'static str> = rsjs::query_with_initial(
                rsjs::QueryKey::new(("row", 9_007_199_254_740_993_u64)),
                "odd",
                "/api/row",
                rsjs::QueryOptions::default(),
            );
            let text: rsjs::Query<&'static str> = rsjs::query_with_initial(
                rsjs::QueryKey::new(("row", "9007199254740993")),
                "café",
                "/api/text",
                rsjs::QueryOptions::default(),
            );
            let selected: rsjs::Query<&'static str> = rsjs::query_with_initial(
                rsjs::QueryKey::new(("row", id.get())),
                "odd",
                "/api/row",
                rsjs::QueryOptions::default(),
            );
            let safe: rsjs::Query<&'static str> = rsjs::query_with_initial(
                rsjs::QueryKey::new(("row", small.get())),
                "small",
                "/api/small",
                rsjs::QueryOptions::default(),
            );
            let signed: rsjs::Query<&'static str> = rsjs::query_with_initial(
                rsjs::QueryKey::new(("row", negative.get())),
                "signed",
                "/api/signed",
                rsjs::QueryOptions::default(),
            );
            let filter: rsjs::Query<&'static str> = rsjs::query_with_initial(
                rsjs::QueryKey::new(("filter", optional.get())),
                "optional",
                "/api/filter",
                rsjs::QueryOptions::default(),
            );
            let penultimate: rsjs::Query<&'static str> = rsjs::query_with_initial(
                rsjs::QueryKey::new(("top", 18_446_744_073_709_551_614_u64)),
                "penultimate",
                "/api/penultimate",
                rsjs::QueryOptions::default(),
            );
            let last: rsjs::Query<&'static str> = rsjs::query_with_initial(
                rsjs::QueryKey::new(("top", self.last)),
                "last",
                "/api/last",
                rsjs::QueryOptions::default(),
            );
            let save = rsjs::mutation_with_options::<String, ()>(
                rsjs::QueryKey::new(("save", 9_007_199_254_740_993_u64)),
                "/api/save",
                (rsjs::QueryKey::new(("row", 9_007_199_254_740_993_u64)),),
                rsjs::MutationOptions {
                    retry_count: 0,
                    on_success_invalidate_strategy: rsjs::InvalidationStrategy::Reset,
                },
            );
            // An ordinary server local puts the second key and its targets
            // in the mutation's adjacent metadata.
            let loaded = u64::MAX;
            let save_last = rsjs::mutation_with_options::<String, ()>(
                rsjs::QueryKey::new(("save", loaded)),
                "/api/save-last",
                (rsjs::QueryKey::new(("top", loaded)),),
                rsjs::MutationOptions {
                    retry_count: 0,
                    on_success_invalidate_strategy: rsjs::InvalidationStrategy::Reset,
                },
            );
            proa_macros::html! {
                <div>
                    <p>{first.data().as_str()}</p>
                    <p>{second.data().as_str()}</p>
                    <p>{text.data().as_str()}</p>
                    <p>{selected.data().as_str()}</p>
                    <p>{safe.data().as_str()}</p>
                    <p>{signed.data().as_str()}</p>
                    <p>{penultimate.data().as_str()}</p>
                    <p>{last.data().as_str()}</p>
                    <p>{filter.data().as_str()}</p>
                    <span>{save.status()}</span>
                    <span>{save_last.status()}</span>
                    <button type="button" on_click={|_| id.set(9_007_199_254_740_992_u64)}>
                        "Select first"
                    </button>
                    <button type="button" on_click={|_| id.set(9_007_199_254_740_993_u64)}>
                        "Select second"
                    </button>
                </div>
            }
            .render(cx)
            .resolve()
            .await
        })
    }
}

fn main() {
    let mut cx = WebContext::new();
    // The component declares mutations but performs no async I/O during SSR.
    let records = Records {
        last: u64::MAX,
        optional: Some(42),
    };
    let result = std::pin::pin!(records.render(&mut cx).resolve())
        .as_mut()
        .poll(&mut Context::from_waker(Waker::noop()));
    assert!(matches!(result, Poll::Ready(Ok(()))), "{result:?}");
    fixture::write(cx);
}
