// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

//! One cooperative scheduler for local and Send HTML streams. Each driver
//! supplies the future and the key it needs at delivery time. In-order HTML
//! only needs a document position. Out-of-order HTML can additionally wrap
//! the future in Abortable and use a priority/id pair for same-turn ties.

use std::future::{poll_fn, Future};
use std::pin::Pin;
use std::task::{ready, Context, Poll};

use futures::stream::{FuturesUnordered, StreamExt};

/// Attach the delivery key without boxing the already pinned child again.
struct Job<K, F> {
    key: K,
    future: F,
}

impl<K: Copy + Unpin, F: Future + Unpin> Future for Job<K, F> {
    type Output = (K, F::Output);

    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        Pin::new(&mut self.future)
            .poll(cx)
            .map(|value| (self.key, value))
    }
}

pub(super) struct BoundaryScheduler<K, F> {
    // A page with no boundaries needs no ready queue or task allocation.
    jobs: Option<FuturesUnordered<Job<K, F>>>,
}

impl<K: Copy + Unpin, F: Future + Unpin> BoundaryScheduler<K, F> {
    pub(super) fn new() -> Self {
        Self { jobs: None }
    }

    pub(super) fn push(&mut self, key: K, future: F) {
        self.jobs
            .get_or_insert_with(FuturesUnordered::new)
            .push(Job { key, future });
    }

    pub(super) fn poll(&mut self, cx: &mut Context<'_>) -> Poll<Option<(K, F::Output)>> {
        match &mut self.jobs {
            Some(jobs) => jobs.poll_next_unpin(cx),
            None => Poll::Ready(None),
        }
    }

    /// Out-of-order publication must break ties among all jobs that became
    /// ready in this turn. Ordered publication can consume completions singly.
    pub(super) async fn next_batch(&mut self) -> Option<Vec<(K, F::Output)>>
    where
        K: Ord,
    {
        poll_fn(|cx| {
            let Some(first) = ready!(self.poll(cx)) else {
                return Poll::Ready(None);
            };
            let mut batch = vec![first];
            while let Poll::Ready(Some(next)) = self.poll(cx) {
                batch.push(next);
            }
            batch.sort_by_key(|(key, _)| *key);
            Poll::Ready(Some(batch))
        })
        .await
    }
}
