// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

//! Same-origin live queries and finite streaming mutations for RSJS.
//!
//! Authenticate the GET and derive its scope from the session. A scope must
//! authorize **every** value sent to it. Browser query keys are not permissions.
//! Publish only after committing a write and evicting stale server cache entries.

use std::{
    collections::HashMap,
    convert::Infallible,
    hash::Hash,
    sync::{Arc, Weak},
};

use axum::{
    body::Body,
    http::{header, HeaderValue, StatusCode},
    response::{
        sse::{Event, KeepAlive, Sse},
        IntoResponse, Response,
    },
    Json,
};
use futures::{stream, Stream, StreamExt};
use parking_lot::Mutex;
use serde::Serialize;
use serde_json::Value;
use tokio::sync::broadcast;

const REVISION: &str = "x-proa-revision";

/// Errors are reported to the publisher before any client receives a frame.
#[derive(Debug, thiserror::Error)]
pub enum QueryEventError {
    #[error("expected a nonempty query key containing strings, booleans or safe integers")]
    InvalidKey,
    #[error("could not serialize the query key")]
    Key(#[from] serde_json::Error),
    #[error("could not serialize the query event")]
    Event(#[from] axum::Error),
}

/// An encoded frame shared by every receiver of one publication.
#[derive(Clone)]
pub struct QueryEvent(Event);

fn key(parts: impl Serialize) -> Result<Vec<Value>, QueryEventError> {
    let parts = match serde_json::to_value(parts)? {
        Value::Array(parts) => parts,
        name @ Value::String(_) => vec![name],
        _ => return Err(QueryEventError::InvalidKey),
    };
    if parts.is_empty()
        || !parts.iter().all(|part| match part {
            // serde_json represents non-finite floats as null. Reject both to
            // prevent a publication from matching an unrelated cache entry.
            Value::String(_) | Value::Bool(_) => true,
            Value::Number(n) => n.as_i64().is_some_and(|n| n.unsigned_abs() < (1 << 53)),
            _ => false,
        })
    {
        return Err(QueryEventError::InvalidKey);
    }
    Ok(parts)
}

impl QueryEvent {
    /// Invalidate a structural prefix. For example, `("cart",)` includes `("cart", "summary")`.
    pub fn invalidate(prefix: impl Serialize) -> Result<Self, QueryEventError> {
        Ok(Self(
            Event::default()
                .event("invalidate")
                .json_data(key(prefix)?)?,
        ))
    }

    /// Replace exactly one JSON query. Use a strictly increasing revision per key,
    /// shared with [`query_json`]. Decimal strings preserve the entire u64 domain in JS.
    pub fn set(
        parts: impl Serialize,
        revision: u64,
        value: impl Serialize,
    ) -> Result<Self, QueryEventError> {
        #[derive(Serialize)]
        struct Snapshot<T> {
            key: Vec<Value>,
            revision: String,
            data: T,
        }
        Ok(Self(Event::default().event("set").json_data(Snapshot {
            key: key(parts)?,
            revision: revision.to_string(),
            data: value,
        })?))
    }

    /// Recover from missed events by refreshing every live query on this endpoint.
    pub fn resync() -> Self {
        Self(Event::default().event("resync").data("1"))
    }
}

/// Return a JSON snapshot with the same revision used by [`QueryEvent::set`].
pub fn query_json(revision: u64, value: impl Serialize) -> Response {
    (
        [
            (REVISION, HeaderValue::from(revision)),
            (
                header::CACHE_CONTROL.as_str(),
                HeaderValue::from_static("private, no-store"),
            ),
        ],
        Json(value),
    )
        .into_response()
}

// None is a permanent shutdown fence, shared by all clones.
type Channels<S> = Mutex<Option<HashMap<S, broadcast::Sender<QueryEvent>>>>;

/// A bounded, process-local event hub. Clone into Axum state. Each authenticated
/// scope has its own channel, released when its last response body is dropped.
/// For multiple processes use [`query_event_stream`] with a shared pub/sub source.
#[derive(Clone)]
pub struct QueryEvents<S> {
    capacity: usize,
    channels: Arc<Channels<S>>,
}

impl<S: Eq + Hash + Send + 'static> QueryEvents<S> {
    /// Capacity in events per active scope. A slow client gets a resync on overflow.
    ///
    /// # Panics
    /// Panics for zero or a capacity greater than `usize::MAX / 2`.
    pub fn new(capacity: usize) -> Self {
        assert!((1..=usize::MAX / 2).contains(&capacity));
        Self {
            capacity,
            channels: Arc::new(Mutex::new(Some(HashMap::new()))),
        }
    }

    /// End all subscriptions to this hub and refuse new ones on every clone.
    ///
    /// Call this in the shutdown future of a custom server. Proa's [`crate::serve`]
    /// and [`crate::serve_with_shutdown`] already end live responses when draining.
    pub fn close(&self) {
        // Release the lock before dropping senders and waking receivers.
        let channels = self.channels.lock().take();
        drop(channels);
    }

    /// Subscribe before returning headers so an initial client refetch cannot miss a write.
    /// Returns 503 if the hub has already closed.
    pub fn subscribe(&self, scope: S) -> Response
    where
        S: Clone,
    {
        let rx = {
            let mut channels = self.channels.lock();
            let Some(channels) = channels.as_mut() else {
                return StatusCode::SERVICE_UNAVAILABLE.into_response();
            };
            channels
                .entry(scope.clone())
                .or_insert_with(|| broadcast::channel(self.capacity).0)
                .subscribe()
        };
        let sub = Subscription {
            scope,
            channels: Arc::downgrade(&self.channels),
            rx: Some(rx),
        };
        query_event_stream(stream::unfold(sub, |mut sub| async move {
            let rx = sub.rx.as_mut()?;
            let event = match rx.recv().await {
                Ok(event) => event,
                Err(broadcast::error::RecvError::Closed) => return None,
                Err(broadcast::error::RecvError::Lagged(_)) => {
                    // Drop the stale backlog. The client reads a fresh snapshot.
                    *rx = rx.resubscribe();
                    QueryEvent::resync()
                }
            };
            Some((event, sub))
        }))
    }

    /// Publish to one authorized scope. An absent audience is a successful no-op.
    pub fn publish(&self, scope: S, event: QueryEvent) {
        // Waking subscribers should never hold the registry lock.
        let sender = self
            .channels
            .lock()
            .as_ref()
            .and_then(|map| map.get(&scope).cloned());
        if let Some(tx) = sender {
            let _ = tx.send(event);
        }
    }

    /// Publish a prefix invalidation to one scope.
    pub fn invalidate(&self, scope: S, prefix: impl Serialize) -> Result<(), QueryEventError> {
        self.publish(scope, QueryEvent::invalidate(prefix)?);
        Ok(())
    }

    /// Publish an exact-key, versioned replacement to one scope.
    pub fn set(
        &self,
        scope: S,
        key: impl Serialize,
        revision: u64,
        value: impl Serialize,
    ) -> Result<(), QueryEventError> {
        self.publish(scope, QueryEvent::set(key, revision, value)?);
        Ok(())
    }
}

struct Subscription<S: Eq + Hash> {
    scope: S,
    channels: Weak<Channels<S>>,
    rx: Option<broadcast::Receiver<QueryEvent>>,
}

impl<S: Eq + Hash> Drop for Subscription<S> {
    fn drop(&mut self) {
        if let Some(channels) = self.channels.upgrade() {
            let mut channels = channels.lock();
            let Some(channels) = channels.as_mut() else {
                return;
            };
            // Serialize the last receiver drop with concurrent subscriptions and drops.
            drop(self.rx.take());
            if channels
                .get(&self.scope)
                .is_some_and(|tx| tx.receiver_count() == 0)
            {
                channels.remove(&self.scope);
            }
        }
    }
}

// Finite mutations also use text/event-stream. Only the unbounded subscription
// responses need to end at the start of the server's graceful drain.
#[derive(Clone, Copy)]
struct LiveQueryStream;

/// Serve a scoped external event stream, for example from a shared message broker.
pub fn query_event_stream(events: impl Stream<Item = QueryEvent> + Send + 'static) -> Response {
    let mut response = event_stream(events.map(|event| Ok::<_, Infallible>(event.0)));
    response.extensions_mut().insert(LiveQueryStream);
    response
}

pub(crate) fn end_on_shutdown(
    response: Response,
    shutdown: impl std::future::Future<Output = ()> + Send + 'static,
) -> Response {
    if response.extensions().get::<LiveQueryStream>().is_none() {
        return response;
    }
    response.map(|body| Body::from_stream(body.into_data_stream().take_until(shutdown)))
}

fn event_stream<E: Into<axum::BoxError>>(
    events: impl Stream<Item = Result<Event, E>> + Send + 'static,
) -> Response {
    // Flush the headers immediately, even when the first write is minutes away.
    let initial = stream::once(async { Ok(Event::default().comment("connected")) });
    let mut response = Sse::new(initial.chain(events))
        .keep_alive(KeepAlive::default())
        .into_response();
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, no-store, no-transform"),
    );
    response
        .headers_mut()
        .insert("x-accel-buffering", HeaderValue::from_static("no"));
    response
}

/// A finite POST response for `rsjs::ResponseKind::EventStream`.
/// Only [`Self::Done`] applies the mutation's success policy. An interrupted
/// response can still cause the client to recheck the affected queries.
pub enum MutationEvent {
    /// Append a UTF-8 string to the pending result.
    Delta(String),
    /// Completion percentage, from 0 through 100.
    Progress(u8),
    /// The operation committed successfully.
    Done,
    /// A public failure message. Keep internal error details on the server.
    Error(String),
}

impl MutationEvent {
    fn encode(self) -> Result<Event, axum::Error> {
        let event = Event::default();
        match self {
            Self::Delta(text) => event.event("delta").json_data(text),
            Self::Progress(percent) if percent <= 100 => event.event("progress").json_data(percent),
            Self::Progress(_) => event.event("error").json_data("invalid progress"),
            Self::Done => Ok(event.event("done").data("1")),
            Self::Error(message) => event.event("error").json_data(message),
        }
    }
}

/// Stream deltas and progress until a terminal frame. The producer is polled
/// directly by the response body, so disconnecting drops the stream.
pub fn mutation_stream(events: impl Stream<Item = MutationEvent> + Send + 'static) -> Response {
    event_stream(stream::unfold(
        Some(Box::pin(events)),
        |events| async move {
            let mut events = events?;
            let event = events.next().await?;
            let terminal = matches!(
                &event,
                MutationEvent::Done | MutationEvent::Error(_) | MutationEvent::Progress(101..)
            );
            Some((event.encode(), (!terminal).then_some(events)))
        },
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::to_bytes;
    use http_body_util::BodyExt;
    use std::time::Duration;

    async fn frame(body: &mut Body) -> String {
        let chunk = tokio::time::timeout(Duration::from_secs(1), body.frame())
            .await
            .expect("SSE frame timed out")
            .unwrap()
            .unwrap()
            .into_data()
            .unwrap();
        String::from_utf8(chunk.to_vec()).unwrap()
    }

    async fn connect(response: Response) -> Body {
        assert_eq!(
            response.headers()[header::CONTENT_TYPE],
            "text/event-stream"
        );
        assert_eq!(
            response.headers()[header::CACHE_CONTROL],
            "private, no-store, no-transform"
        );
        assert_eq!(response.headers()["x-accel-buffering"], "no");
        let mut body = response.into_body();
        assert!(frame(&mut body).await.starts_with(':'));
        body
    }

    #[tokio::test]
    async fn only_receivers_in_the_scope_see_the_frame_and_last_drop_removes_scope() {
        let hub = QueryEvents::new(8);
        hub.invalidate(3, "absent").unwrap();
        assert!(hub.channels.lock().as_ref().unwrap().is_empty());
        let mut a = connect(hub.subscribe(1)).await;
        let mut b = connect(hub.subscribe(1)).await;
        let mut other = connect(hub.subscribe(2)).await;
        hub.invalidate(1, ("cart", 10, false)).unwrap();
        hub.invalidate(2, "orders").unwrap();
        let expected = "event: invalidate\ndata: [\"cart\",10,false]\n\n";
        assert_eq!(frame(&mut a).await, expected);
        assert_eq!(frame(&mut b).await, expected);
        assert_eq!(
            frame(&mut other).await,
            "event: invalidate\ndata: [\"orders\"]\n\n"
        );
        drop(a);
        drop(other);
        assert_eq!(hub.channels.lock().as_ref().unwrap().len(), 1);
        hub.publish(1, QueryEvent::resync());
        assert_eq!(frame(&mut b).await, "event: resync\ndata: 1\n\n");
        drop(b);
        assert!(hub.channels.lock().as_ref().unwrap().is_empty());
    }

    #[tokio::test]
    async fn closing_a_hub_ends_streams_and_fences_late_subscriptions_on_all_clones() {
        let hub = QueryEvents::new(4);
        let other = hub.clone();
        let mut a = connect(hub.subscribe(1)).await;
        let mut b = connect(other.subscribe(2)).await;
        hub.close();
        other.close();
        other.publish(1, QueryEvent::resync());
        assert_eq!(other.subscribe(3).status(), StatusCode::SERVICE_UNAVAILABLE);
        for body in [&mut a, &mut b] {
            assert!(tokio::time::timeout(Duration::from_secs(1), body.frame())
                .await
                .unwrap()
                .is_none());
        }
    }

    #[tokio::test]
    async fn lag_discards_backlog_and_resumes_with_the_next_published_snapshot() {
        let hub = QueryEvents::new(1);
        let mut slow = connect(hub.subscribe(1)).await;
        for revision in 1..4 {
            hub.set(1, "cart", revision, revision).unwrap();
        }
        assert_eq!(frame(&mut slow).await, "event: resync\ndata: 1\n\n");
        hub.set(1, ("cart",), u64::MAX, "a\n\nb").unwrap();
        let expected = format!("event: set\ndata: {{\"key\":[\"cart\"],\"revision\":\"{}\",\"data\":\"a\\n\\nb\"}}\n\n", u64::MAX);
        assert_eq!(frame(&mut slow).await, expected);
        let response = query_json(u64::MAX, "a\n\nb");
        assert_eq!(response.headers()[REVISION], u64::MAX.to_string());
        assert_eq!(
            response.headers()[header::CACHE_CONTROL],
            "private, no-store"
        );
        assert_eq!(
            to_bytes(response.into_body(), 16).await.unwrap(),
            "\"a\\n\\nb\""
        );
        drop(hub);
        assert!(slow.frame().await.is_none());
    }

    #[tokio::test]
    async fn broker_stream_keeps_the_wire_format_and_ends_with_its_producer() {
        let mut body = connect(query_event_stream(stream::iter([QueryEvent::invalidate(
            ("items",),
        )
        .unwrap()])))
        .await;
        assert_eq!(
            frame(&mut body).await,
            "event: invalidate\ndata: [\"items\"]\n\n"
        );
        assert!(body.frame().await.is_none());
    }

    #[test]
    fn rejects_ambiguous_or_unsafe_keys() {
        assert!(QueryEvent::invalidate(Vec::<String>::new()).is_err());
        assert!(QueryEvent::invalidate((("nested",),)).is_err());
        assert!(QueryEvent::invalidate((1u64 << 53,)).is_err());
        assert!(QueryEvent::invalidate((1.2,)).is_err());
        assert!(QueryEvent::invalidate((f64::NAN,)).is_err());
    }

    #[tokio::test]
    async fn mutation_body_stops_polling_after_any_terminal_frame() {
        for (terminal, expected) in [
            (MutationEvent::Done, "event: done\ndata: 1\n\n"),
            (
                MutationEvent::Error("no".into()),
                "event: error\ndata: \"no\"\n\n",
            ),
            (
                MutationEvent::Progress(101),
                "event: error\ndata: \"invalid progress\"\n\n",
            ),
        ] {
            let mut body = connect(mutation_stream(
                stream::iter([
                    MutationEvent::Delta("å\nx".into()),
                    MutationEvent::Progress(50),
                    terminal,
                ])
                .chain(stream::poll_fn(|_| panic!("polled after terminal frame"))),
            ))
            .await;
            assert_eq!(frame(&mut body).await, "event: delta\ndata: \"å\\nx\"\n\n");
            assert_eq!(frame(&mut body).await, "event: progress\ndata: 50\n\n");
            assert_eq!(frame(&mut body).await, expected);
            assert!(body.frame().await.is_none());
        }
    }
}
