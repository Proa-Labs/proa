// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

use std::cell::{Cell, RefCell};
use std::time::Duration;

use futures::FutureExt;

use super::*;

#[derive(Default)]
struct Sink(RefCell<Vec<u8>>);

impl StreamChunkFlusher for Sink {
    fn flush_chunk(&self, bytes: Vec<u8>) -> Result<(), WriteError> {
        self.0.borrow_mut().extend_from_slice(&bytes);
        Ok(())
    }
}

fn gated(
    id: u8,
    started: &Rc<Cell<usize>>,
    gates: &mut Vec<oneshot::Sender<()>>,
) -> PendingBoundaryFuture {
    let (tx, rx) = oneshot::channel();
    gates.push(tx);
    let started = Rc::clone(started);
    Box::pin(async move {
        started.set(started.get() + 1);
        rx.await.unwrap();
        Ok(RenderedBoundary::html(vec![id]))
    })
}

#[test]
fn window_slides_and_cancellation_drops_the_whole_queue() {
    let (driver, root) = InOrder::local();
    let sink = Sink::default();
    let started = Rc::new(Cell::new(0));
    let mut gates = Vec::new();
    let jobs = (0..2 * WINDOW)
        .map(|id| gated(id as u8, &started, &mut gates))
        .collect::<Vec<_>>();
    let render = async move {
        for job in jobs {
            root.ordered_child().unwrap().submit(job).resolve().await?;
        }
        Ok(())
    };
    let mut response = Box::pin(driver.run(render, &sink));
    assert!(response.as_mut().now_or_never().is_none());
    assert_eq!(started.get(), WINDOW);
    // A later completion alone must not allow unlimited lookahead.
    gates.remove(2).send(()).unwrap();
    assert!(response.as_mut().now_or_never().is_none());
    assert_eq!(started.get(), WINDOW);
    assert!(sink.0.borrow().is_empty());
    gates.remove(0).send(()).unwrap();
    assert!(response.as_mut().now_or_never().is_none());
    assert!(response.as_mut().now_or_never().is_none());
    assert_eq!(started.get(), WINDOW + 1);
    assert_eq!(*sink.0.borrow(), [0]);
    drop(response);
    assert!(gates.iter().all(oneshot::Sender::is_canceled));
}

#[test]
fn large_released_prefix_does_not_serialize_the_following_siblings() {
    let (driver, root) = InOrder::local();
    let sink = Sink::default();
    let started = Rc::new(Cell::new(0));
    let mut gates = Vec::new();
    let children = [
        gated(1, &started, &mut gates),
        gated(2, &started, &mut gates),
    ];
    let render = async move {
        root.flush_chunk(vec![0; BYTE_WATERMARK])?;
        for job in children {
            root.ordered_child().unwrap().submit(job).resolve().await?;
        }
        Ok(())
    };
    let mut response = Box::pin(driver.run(render, &sink));
    assert!(response.as_mut().now_or_never().is_none());
    assert!(response.as_mut().now_or_never().is_none());
    assert_eq!(sink.0.borrow().len(), BYTE_WATERMARK);
    assert_eq!(started.get(), 2);
}

#[tokio::test]
async fn nested_work_makes_progress_with_a_full_window() {
    let (driver, root) = InOrder::local();
    let sink = Sink::default();
    let started = Rc::new(Cell::new(0));
    let mut gates = Vec::new();
    let groups = (0..WINDOW)
        .map(|group| {
            (0..3)
                .map(|i| gated((3 * group + i) as u8, &started, &mut gates))
                .collect::<Vec<_>>()
        })
        .collect::<Vec<_>>();
    let render = async move {
        for group in groups {
            let child = root.ordered_child().unwrap();
            let writer = Rc::clone(&child);
            child
                .submit(Box::pin(async move {
                    for job in group {
                        writer
                            .ordered_child()
                            .unwrap()
                            .submit(job)
                            .resolve()
                            .await?;
                    }
                    Ok(RenderedBoundary::html(Vec::new()))
                }))
                .resolve()
                .await?;
        }
        Ok(())
    };
    let mut response = Box::pin(driver.run(render, &sink));
    // Drive the pending first layer, then poll its queued children.
    assert!(response.as_mut().now_or_never().is_none());
    assert!(response.as_mut().now_or_never().is_none());
    assert!(started.get() > WINDOW);
    for gate in gates.into_iter().rev() {
        gate.send(()).unwrap();
    }
    tokio::time::timeout(Duration::from_secs(5), response)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(*sink.0.borrow(), (0..3 * WINDOW as u8).collect::<Vec<_>>());
}

#[tokio::test]
async fn child_uses_the_escaping_rules_at_its_document_position() {
    use crate::Suspense;
    use proa_core::shared::{escape::EscapeDialect, text::Text};
    use proa_core::{render_in_context_async, ContentMode, RenderMode, WebContext};

    let (driver, writer) = InOrder::local();
    let sink = Sink::default();
    let mut cx = WebContext::new().with_render_mode(RenderMode::ChunkedInOrder);
    cx.set_stream_chunk_flusher(writer);
    let render = async {
        cx.enter_mode(ContentMode::Style);
        render_in_context_async(&mut cx, Suspense::new(Text("</style>"), ())).await?;
        cx.enter_mode(ContentMode::Html);
        cx.__proa_enter_escape_dialect(EscapeDialect::Xml);
        render_in_context_async(&mut cx, Suspense::new(Text("\u{a0}"), ())).await?;
        cx.__proa_restore_escape_dialect(EscapeDialect::Html);
        Ok(())
    };
    driver.run(render, &sink).await.unwrap();
    assert_eq!(*sink.0.borrow(), "<\\/style&gt;\u{a0}".as_bytes());
}

#[tokio::test]
async fn an_intermediate_flush_wakes_the_reader_while_the_child_is_pending() {
    struct Prefix(Cell<Option<oneshot::Sender<Vec<u8>>>>);
    impl StreamChunkFlusher for Prefix {
        fn flush_chunk(&self, bytes: Vec<u8>) -> Result<(), WriteError> {
            self.0.take().unwrap().send(bytes).unwrap();
            Ok(())
        }
    }

    let (driver, root) = InOrder::local();
    let (tx, rx) = oneshot::channel();
    let sink = Prefix(Cell::new(Some(tx)));
    let (release, gate) = oneshot::channel();
    let slot = root.ordered_child().unwrap();
    let writer = Rc::clone(&slot);
    let render = slot.submit(Box::pin(async move {
        writer.flush_chunk(vec![1, 2])?;
        gate.await.unwrap();
        Ok(RenderedBoundary::html(Vec::new()))
    }));
    let read = async {
        assert_eq!(rx.await.unwrap(), [1, 2]);
        release.send(()).unwrap();
    };
    tokio::time::timeout(Duration::from_secs(5), async {
        let (rendered, ()) = futures::join!(driver.run(render.resolve(), &sink), read);
        rendered.unwrap();
    })
    .await
    .expect("a partial flush must not wait for child completion");
}
