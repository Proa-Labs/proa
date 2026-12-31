// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

//! Use the same boundary futures and cooperative scheduler as out-of-order HTML.
//! Only publication changes. A flush belongs to the writer that produced it,
//! and a nested boundary occupies a position in that writer's output.
//! Discovery order alone is insufficient: the second top-level sibling may
//! be registered before the first sibling discovers any of its children.

use std::collections::{BTreeMap, VecDeque};
use std::future::{poll_fn, Future};
use std::pin::pin;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering::Relaxed};
use std::sync::Arc;
use std::task::Poll;

use futures::channel::{mpsc, oneshot};
use futures::StreamExt;
use proa_core::render::stream::{
    BoundaryAdmission, OrderedChild, PendingBoundaryFuture, SendOrderedChild,
    SendPendingBoundaryFuture,
};
use proa_core::{
    RenderArtifacts, RenderBuffer, RenderOutcome, RenderedBoundary, SendStreamChunkFlusher,
    StreamChunkFlusher, WriteBuf, WriteError,
};

use super::scheduler::BoundaryScheduler;

// Stop looking ahead at sibling boundaries. Reserve another window for
// nested work so filling the top-level window does not serialize the children
// of every sibling. These are watermarks: each active writer can admit one
// child before pausing, and a single large write can exceed the byte limit.
const WINDOW: usize = 16;
const BYTE_WATERMARK: usize = 256 * 1024;
const ROOT: u64 = 0;

#[derive(Default)]
struct Budget {
    next: AtomicU64,
    slots: AtomicUsize,
    bytes: AtomicUsize,
}

impl Budget {
    fn full(&self, owner: u64) -> bool {
        let limit = if owner == ROOT { WINDOW } else { 2 * WINDOW };
        self.slots.load(Relaxed) >= limit || self.bytes.load(Relaxed) >= BYTE_WATERMARK
    }
}

enum Message<F> {
    Flush(u64, Vec<u8>),
    Start {
        owner: u64,
        id: u64,
        job: F,
        resume: Option<oneshot::Sender<()>>,
    },
}

// Writers only hold the sending end. Dropping the body drops the receiver,
// queued jobs, and the scheduler, including futures awaiting nested children.
struct Writer<F> {
    owner: u64,
    id: u64,
    tx: mpsc::UnboundedSender<Message<F>>,
    budget: Arc<Budget>,
}

impl<F> Writer<F> {
    fn child(&self) -> Self {
        Self {
            owner: self.id,
            id: self.budget.next.fetch_add(1, Relaxed) + 1,
            tx: self.tx.clone(),
            budget: Arc::clone(&self.budget),
        }
    }

    fn flush(&self, bytes: Vec<u8>) -> Result<(), WriteError> {
        // Suspense flushes before opening a slot. Only the first empty
        // flush can commit the head. Adjacent siblings need no empty parts.
        if bytes.is_empty() && self.budget.next.load(Relaxed) != ROOT {
            return Ok(());
        }
        self.budget.bytes.fetch_add(bytes.len(), Relaxed);
        self.tx
            .unbounded_send(Message::Flush(self.id, bytes))
            .map_err(|_| WriteError::StreamClosed)
    }

    fn admit(&self, job: F) -> BoundaryAdmission {
        self.budget.slots.fetch_add(1, Relaxed);
        let (resume, admission) = if self.budget.full(self.owner) {
            let (tx, rx) = oneshot::channel();
            let wait: BoundaryAdmission = RenderOutcome::pending(Box::pin(async move {
                rx.await.map_err(|_| WriteError::StreamClosed)
            }));
            (Some(tx), wait)
        } else {
            (None, RenderOutcome::done_ok())
        };
        match self.tx.unbounded_send(Message::Start {
            owner: self.owner,
            id: self.id,
            job,
            resume,
        }) {
            Ok(()) => admission,
            Err(_) => RenderOutcome::done_err(WriteError::StreamClosed),
        }
    }
}

impl StreamChunkFlusher for Writer<PendingBoundaryFuture> {
    fn ordered_child(&self) -> Option<Rc<dyn OrderedChild>> {
        Some(Rc::new(self.child()))
    }
    fn flush_chunk(&self, chunk: Vec<u8>) -> Result<(), WriteError> {
        self.flush(chunk)
    }
    fn flush_empty(&self) -> Result<(), WriteError> {
        self.flush(Vec::new())
    }
}

impl OrderedChild for Writer<PendingBoundaryFuture> {
    fn submit(&self, child: PendingBoundaryFuture) -> BoundaryAdmission {
        self.admit(child)
    }
}

impl SendStreamChunkFlusher for Writer<SendPendingBoundaryFuture> {
    fn ordered_child(&self) -> Option<Arc<dyn SendOrderedChild>> {
        Some(Arc::new(self.child()))
    }
    fn flush_chunk(&self, chunk: Vec<u8>) -> Result<(), WriteError> {
        self.flush(chunk)
    }
    fn flush_empty(&self) -> Result<(), WriteError> {
        self.flush(Vec::new())
    }
}

impl SendOrderedChild for Writer<SendPendingBoundaryFuture> {
    fn submit(&self, child: SendPendingBoundaryFuture) -> BoundaryAdmission {
        self.admit(child)
    }
}

enum Part {
    Bytes(Vec<u8>),
    Child(u64),
}

#[derive(Default)]
struct Branch {
    parts: VecDeque<Part>,
    result: Option<Result<(RenderBuffer, RenderArtifacts), WriteError>>,
}

struct Waiting {
    owner: u64,
    id: u64,
    resume: oneshot::Sender<()>,
}

#[derive(Default)]
struct Output {
    waiting: Vec<Waiting>,
    branches: BTreeMap<u64, Branch>,
    // Depth-first cursor. Only the path from the root to the next
    // publishable slot is active, regardless of completion order.
    path: Vec<u64>,
    artifacts: RenderArtifacts,
}

impl Output {
    fn finished<N>(
        &mut self,
        id: u64,
        rendered: Result<RenderedBoundary<RenderBuffer, N>, WriteError>,
        budget: &Budget,
    ) {
        let branch = self.branches.get_mut(&id).expect("registered boundary");
        branch.result = Some(rendered.map(|rendered| {
            debug_assert!(rendered.nested.is_empty());
            budget.bytes.fetch_add(rendered.html.len(), Relaxed);
            (rendered.html, rendered.artifacts)
        }));
    }

    fn publish(
        &mut self,
        budget: &Budget,
        emit: &mut impl FnMut(Vec<u8>) -> Result<(), WriteError>,
    ) -> Result<(), WriteError> {
        loop {
            let id = self.path.last().copied().unwrap_or(ROOT);
            let Some(branch) = self.branches.get_mut(&id) else {
                debug_assert_eq!(id, ROOT);
                break;
            };
            match branch.parts.pop_front() {
                Some(Part::Bytes(bytes)) => {
                    budget.bytes.fetch_sub(bytes.len(), Relaxed);
                    emit(bytes)?;
                }
                Some(Part::Child(child)) => self.path.push(child),
                None => {
                    let Some(result) = branch.result.take() else {
                        break;
                    };
                    let (html, artifacts) = result?;
                    budget.bytes.fetch_sub(html.len(), Relaxed);
                    if !html.is_empty() {
                        emit(html.into_vec())?;
                    }
                    self.artifacts.merge_committed(artifacts);
                    self.branches.remove(&id);
                    self.path.pop();
                    budget.slots.fetch_sub(1, Relaxed);
                }
            }
        }
        // Slide the window as soon as space opens. Always resume a writer
        // whose own child was published: otherwise a full window could
        // prevent an ancestor on the publication path from ever finishing.
        for waiter in self.waiting.extract_if(.., |w| {
            !self.branches.contains_key(&w.id) || !budget.full(w.owner)
        }) {
            let _ = waiter.resume.send(());
        }
        Ok(())
    }
}

/// Per-response in-order coordinator for framework adapters.
#[doc(hidden)]
pub struct InOrder<F> {
    rx: mpsc::UnboundedReceiver<Message<F>>,
    budget: Arc<Budget>,
}

impl<F> InOrder<F> {
    fn pair() -> (Self, Writer<F>) {
        let (tx, rx) = mpsc::unbounded();
        let budget = Arc::new(Budget::default());
        let writer = Writer {
            owner: ROOT,
            id: ROOT,
            tx,
            budget: Arc::clone(&budget),
        };
        (Self { rx, budget }, writer)
    }

    async fn drive<N>(
        mut self,
        render: impl Future<Output = Result<(), WriteError>>,
        mut emit: impl FnMut(Vec<u8>) -> Result<(), WriteError>,
    ) -> Result<RenderArtifacts, WriteError>
    where
        F: Future<Output = Result<RenderedBoundary<RenderBuffer, N>, WriteError>> + Unpin,
    {
        let mut scheduler = BoundaryScheduler::new();
        let mut root = pin!(render);
        let mut root_result = None;
        let mut output = Output::default();
        poll_fn(move |cx| {
            // A failure after a submitted child belongs after that child's
            // output. Retain it until earlier positions have been visited.
            if root_result.is_none() {
                if let Poll::Ready(result) = root.as_mut().poll(cx) {
                    root_result = Some(result);
                }
            }
            let mut completed = None;
            loop {
                // Drain before processing the completion: the poll which
                // returned it may itself have flushed or opened nested slots.
                while let Poll::Ready(Some(msg)) = self.rx.poll_next_unpin(cx) {
                    match msg {
                        Message::Flush(owner, bytes) => {
                            output
                                .branches
                                .entry(owner)
                                .or_default()
                                .parts
                                .push_back(Part::Bytes(bytes));
                        }
                        Message::Start {
                            owner,
                            id,
                            job,
                            resume,
                        } => {
                            output
                                .branches
                                .entry(owner)
                                .or_default()
                                .parts
                                .push_back(Part::Child(id));
                            output.branches.entry(id).or_default();
                            if let Some(resume) = resume {
                                output.waiting.push(Waiting { owner, id, resume });
                            }
                            scheduler.push(id, job);
                        }
                    }
                }
                if let Some((id, result)) = completed.take() {
                    output.finished(id, result, &self.budget);
                }
                output.publish(&self.budget, &mut emit)?;
                match scheduler.poll(cx) {
                    Poll::Ready(Some(event)) => completed = Some(event),
                    Poll::Ready(None) => {
                        let Some(result) = root_result.take() else {
                            return Poll::Pending;
                        };
                        debug_assert!(output.path.is_empty());
                        return Poll::Ready(result.map(|()| std::mem::take(&mut output.artifacts)));
                    }
                    // The receiver's waker also covers work submitted by
                    // children that flushed and then returned Pending.
                    Poll::Pending => return Poll::Pending,
                }
            }
        })
        .await
    }
}

impl InOrder<PendingBoundaryFuture> {
    pub fn local() -> (Self, Rc<dyn StreamChunkFlusher>) {
        let (driver, writer) = Self::pair();
        (driver, Rc::new(writer))
    }

    pub async fn run(
        self,
        render: impl Future<Output = Result<(), WriteError>>,
        sink: &dyn StreamChunkFlusher,
    ) -> Result<(), WriteError> {
        // Local forks already share the response-scoped artifact registry.
        self.drive(render, |bytes| {
            if bytes.is_empty() {
                sink.flush_empty()
            } else {
                sink.flush_chunk(bytes)
            }
        })
        .await
        .map(|_| ())
    }
}

impl InOrder<SendPendingBoundaryFuture> {
    pub fn send() -> (Self, Arc<dyn SendStreamChunkFlusher>) {
        let (driver, writer) = Self::pair();
        (driver, Arc::new(writer))
    }

    pub async fn run_send(
        self,
        render: impl Future<Output = Result<(), WriteError>> + Send,
        sink: &dyn SendStreamChunkFlusher,
    ) -> Result<RenderArtifacts, WriteError> {
        self.drive(render, |bytes| {
            if bytes.is_empty() {
                sink.flush_empty()
            } else {
                sink.flush_chunk(bytes)
            }
        })
        .await
    }
}

#[cfg(test)]
mod tests;
