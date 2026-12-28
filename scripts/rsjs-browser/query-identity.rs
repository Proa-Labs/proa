// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

mod fixture;

use std::task::{Context, Poll, Waker};

use proa_core::{DataLoader, RenderOutcome, WebContext, WebRender, WriteError};
use rsjs::{rsjs, signal};

#[rsjs::client]
fn has_saved(text: String) -> bool {
    text == "success"
}

#[derive(Clone, rsjs::ClientProps)]
struct Row {
    id: u64,
    code: String,
}

struct Records {
    rows: Vec<Row>,
    start: u64,
    small: u64,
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
            let id = signal(self.start);
            let small = signal(self.small);
            let negative = signal(-7_i64);
            let optional = signal(self.optional);
            let rows = signal(self.rows);
            let same = signal(false);
            let row_id: rsjs::Query<u64> = rsjs::query_with_initial(
                rsjs::QueryKey::new(("selection",)),
                42_u64,
                "/api/selection",
                rsjs::QueryOptions::default(),
            );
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
                "/api/row",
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
                    <output
                        id="save-state"
                        title={if save.is_pending() { "Saving" } else { save.status() }}
                    >
                        {if save.is_pending() { "Saving" } else { first.status() }}
                    </output>
                    <output id="has-saved">
                        {has_saved(if save.is_pending() { "Saving" } else { save.status() })}
                    </output>
                    <span>{save.status()}</span>
                    <span>{save_last.status()}</span>
                    <strong>{small.get() == 42}</strong>
                    <strong>{42 != small.get()}</strong>
                    <button type="button" on_click={|_| small.set(9_007_199_254_740_993)}>
                        "Switch row"
                    </button>
                    <button type="button" on_click={|_| small.set(42)}>"Restore small"</button>
                    <em>{same.get()}</em>
                    <button
                        type="button"
                        on_click={|_| {
                            small.set(rows.get()[0].id);
                            same.set(
                                small.get() == rows.get()[0].id
                                    && rows.get()[0].code == "42"
                                    && optional.get() == Some(42)
                            );
                        }}
                    >
                        "Select from list"
                    </button>
                    <input type="text" bind_value={id} />
                    <button
                        type="button"
                        on_click={|_| match small.get() {
                            42 if small.get() == row_id.data() => id.set(9_007_199_254_740_992),
                            _ => id.set(9_007_199_254_740_993),
                        }}
                    >
                        "Select first"
                    </button>
                    <button type="button" on_click={|_| id.set(9_007_199_254_740_993)}>
                        "Select second"
                    </button>
                    <button
                        type="button"
                        on_click={|_| id.update(|_current| 9_007_199_254_740_993)}
                    >
                        "Restore second"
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
        rows: vec![Row {
            id: 42,
            code: "42".to_string(),
        }],
        start: 9_007_199_254_740_993,
        small: 42,
        last: u64::MAX,
        optional: Some(42),
    };
    let result = std::pin::pin!(records.render(&mut cx).resolve())
        .as_mut()
        .poll(&mut Context::from_waker(Waker::noop()));
    assert!(matches!(result, Poll::Ready(Ok(()))), "{result:?}");
    fixture::write(cx);
}
