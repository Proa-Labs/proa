// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

//! Exercise the real body factories. Gates control readiness, so these tests
//! can distinguish scheduling from delivery without timing individual loads.

use std::future::Future;
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
use std::sync::Arc;
use std::time::Duration;

use futures::channel::oneshot;
use futures::future::Shared;
use futures::{FutureExt, StreamExt};
use proa_core::{
    DataLoader, LoadError, LoadKey, LoadRequest, LoadValue, RenderMode, RenderOutcome,
    SendWebContext, WebContext, WebRender, WebRenderSend, WebRenderSync, WriteError,
};
use proa_framework_core::{
    FrameworkBody, FrameworkLocalStream, FrameworkRequestContext, FrameworkStreamFactory,
    RouteResponse,
};
use proa_macros::{html, html_send, html_sync};
use proa_stream::Suspense;

async fn open<L: DataLoader + 'static>(
    route: RouteResponse<L>,
    send: bool,
) -> FrameworkLocalStream {
    let response = route
        .with_render_mode(RenderMode::ChunkedInOrder)
        .into_framework_response(&FrameworkRequestContext::default())
        .await
        .unwrap();
    match response.body {
        FrameworkBody::Stream(FrameworkStreamFactory::Local(factory)) if !send => factory(),
        FrameworkBody::Stream(FrameworkStreamFactory::Send(factory)) if send => factory(),
        _ => panic!("expected the requested in-order stream factory"),
    }
}

fn prefix(stream: &mut FrameworkLocalStream) -> String {
    let mut bytes = Vec::new();
    while let Some(chunk) = stream.next().now_or_never() {
        bytes.extend(chunk.expect("stream ended before the gate opened").unwrap());
    }
    String::from_utf8(bytes).unwrap()
}

async fn finish(mut stream: FrameworkLocalStream) -> String {
    tokio::time::timeout(Duration::from_secs(5), async {
        let mut bytes = Vec::new();
        while let Some(chunk) = stream.next().await {
            bytes.extend(chunk.unwrap());
        }
        String::from_utf8(bytes).unwrap()
    })
    .await
    .expect("the ordered stream stalled")
}

struct Loader {
    gate: Shared<oneshot::Receiver<()>>,
    slow: AtomicUsize,
    fast: AtomicUsize,
}

fn loader() -> (Arc<Loader>, oneshot::Sender<()>) {
    let (release, gate) = oneshot::channel();
    (
        Arc::new(Loader {
            gate: gate.shared(),
            slow: 0.into(),
            fast: 0.into(),
        }),
        release,
    )
}

impl DataLoader for Loader {
    async fn load(&self, request: &LoadRequest) -> Result<LoadValue, LoadError> {
        let name = request.key().namespace();
        if name == "slow" {
            self.slow.fetch_add(1, SeqCst);
            self.gate.clone().await.unwrap();
        } else {
            self.fast.fetch_add(1, SeqCst);
        }
        Ok(LoadValue::typed(name.to_owned()))
    }
}

struct Field(&'static str);

impl<L: DataLoader> WebRender<L> for Field {
    fn render(
        self,
        cx: &mut WebContext<L>,
    ) -> RenderOutcome<impl Future<Output = Result<(), WriteError>>> {
        RenderOutcome::pending(async move {
            let value = cx
                .load_typed::<String>(LoadKey::named(self.0, "item"))
                .await?;
            WebRenderSync::render(html_sync! { <b>{value.as_str()}</b> }, cx)
        })
    }
}

impl<L: DataLoader> WebRenderSend<L> for Field {
    fn render_send(
        self,
        cx: &mut SendWebContext<L>,
    ) -> RenderOutcome<impl Future<Output = Result<(), WriteError>> + Send> {
        RenderOutcome::pending(async move {
            let value = cx
                .load_typed::<String>(LoadKey::named(self.0, "item"))
                .await?;
            html_send! { <b>{value.as_str()}</b> }
                .render_send(cx)
                .resolve()
                .await
        })
    }
}

#[tokio::test]
async fn siblings_overlap_and_share_the_request_resolver_without_preloads() {
    for send in [false, true] {
        let (data, release) = loader();
        let route = if send {
            RouteResponse::ssr_stream_send_with_loader_dyn(
                html_send! {
                    <main>
                        {Suspense::new(Field("slow"), ())}
                        <hr />
                        {Suspense::new(Field("fast"), ())}
                        {Suspense::new(Field("slow"), ())}
                    </main>
                },
                data.clone(),
            )
        } else {
            RouteResponse::ssr_stream_with_loader_dyn(
                html! {
                    <main>
                        {Suspense::new(Field("slow"), ())}
                        <hr />
                        {Suspense::new(Field("fast"), ())}
                        {Suspense::new(Field("slow"), ())}
                    </main>
                },
                data.clone(),
            )
        };
        let mut stream = open(route, send).await;
        assert_eq!(prefix(&mut stream), "<main>");
        assert_eq!(
            data.fast.load(SeqCst),
            1,
            "second child must already have loaded"
        );
        assert_eq!(data.slow.load(SeqCst), 1, "duplicate must join in flight");
        release.send(()).unwrap();
        assert_eq!(
            finish(stream).await,
            "<b>slow</b><hr><b>fast</b><b>slow</b></main>"
        );
        assert_eq!(data.slow.load(SeqCst), 1);
    }
}

#[tokio::test]
async fn nested_prefix_streams_while_the_rest_waits_in_tree_order() {
    for send in [false, true] {
        let (data, release) = loader();
        let route = if send {
            RouteResponse::ssr_stream_send_with_loader_dyn(
                html_send! {
                    <main>
                        {Suspense::new(html_send! {
                            <div>
                                {Suspense::new(Field("first"), ())}
                                <i></i>
                                {Suspense::new(Field("slow"), ())}
                            </div>
                        }, ())}
                        {Suspense::new(Field("last"), ())}
                    </main>
                },
                data.clone(),
            )
        } else {
            RouteResponse::ssr_stream_with_loader_dyn(
                html! {
                    <main>
                        {Suspense::new(html! {
                            <div>
                                {Suspense::new(Field("first"), ())}
                                <i></i>
                                {Suspense::new(Field("slow"), ())}
                            </div>
                        }, ())}
                        {Suspense::new(Field("last"), ())}
                    </main>
                },
                data.clone(),
            )
        };
        let mut stream = open(route, send).await;
        assert_eq!(prefix(&mut stream), "<main><div><b>first</b><i></i>");
        assert_eq!(data.fast.load(SeqCst), 2);
        assert_eq!(data.slow.load(SeqCst), 1);
        release.send(()).unwrap();
        assert_eq!(finish(stream).await, "<b>slow</b></div><b>last</b></main>");
    }
}

#[derive(Clone, Copy)]
struct Broken;

impl<L: DataLoader> WebRenderSync<L> for Broken {
    fn render(self, cx: &mut WebContext<L>) -> Result<(), WriteError> {
        WebRenderSync::render(html_sync! { <i></i> }, cx)?;
        Err(WriteError::render("failed section"))
    }
}

impl<L: DataLoader> WebRenderSend<L> for Broken {
    fn render_send(
        self,
        _: &mut SendWebContext<L>,
    ) -> RenderOutcome<impl Future<Output = Result<(), WriteError>> + Send> {
        RenderOutcome::pending(async { Err(WriteError::render("failed section")) })
    }
}

#[tokio::test]
async fn errors_surface_after_earlier_html_in_an_already_started_stream() {
    for (send, in_child) in [(false, true), (true, true), (false, false), (true, false)] {
        let (data, release) = loader();
        let route = match (send, in_child) {
            (false, true) => RouteResponse::ssr_stream_with_loader_dyn(
                html! {
                    <main>{Suspense::new(Field("slow"), ())}{Suspense::new(proa_core::to_async(Broken), ())}</main>
                },
                data,
            ),
            (false, false) => RouteResponse::ssr_stream_with_loader_dyn(
                html! {
                    <main>{Suspense::new(Field("slow"), ())}{proa_core::to_async(Broken)}</main>
                },
                data,
            ),
            (true, true) => RouteResponse::ssr_stream_send_with_loader_dyn(
                html_send! {
                    <main>{Suspense::new(Field("slow"), ())}{Suspense::new(Broken, ())}</main>
                },
                data,
            ),
            (true, false) => RouteResponse::ssr_stream_send_with_loader_dyn(
                html_send! {
                    <main>{Suspense::new(Field("slow"), ())}{Broken}</main>
                },
                data,
            ),
        };
        let mut stream = open(route, send).await;
        assert_eq!(prefix(&mut stream), "<main>");
        release.send(()).unwrap();
        assert_eq!(stream.next().await.unwrap().unwrap(), "<b>slow</b>");
        assert!(stream.next().await.unwrap().is_err());
        assert!(stream.next().await.is_none());
    }
}

#[tokio::test]
async fn failing_inner_error_fallback_recovers_at_the_next_boundary() {
    use proa_core::{to_async, ErrorBoundary};
    let route = RouteResponse::ssr_stream(ErrorBoundary::new(
        ErrorBoundary::new(Suspense::new(to_async(Broken), ()), Broken),
        html_sync! { <b></b> },
    ));
    assert_eq!(finish(open(route, false).await).await, "<b></b>");
}

#[tokio::test]
async fn dropping_the_body_releases_the_in_flight_request_loader() {
    for send in [false, true] {
        let (data, release) = loader();
        let route = if send {
            RouteResponse::ssr_stream_send_with_loader_dyn(
                html_send! {
                    <main>{Suspense::new(Field("slow"), ())}</main>
                },
                data.clone(),
            )
        } else {
            RouteResponse::ssr_stream_with_loader_dyn(
                html! {
                    <main>{Suspense::new(Field("slow"), ())}</main>
                },
                data.clone(),
            )
        };
        let mut stream = open(route, send).await;
        assert_eq!(prefix(&mut stream), "<main>");
        assert_eq!(data.slow.load(SeqCst), 1);
        let weak = Arc::downgrade(&data);
        drop(data);
        drop(stream);
        assert!(weak.upgrade().is_none());
        assert!(release.is_canceled());
    }
}

#[tokio::test]
async fn typed_root_can_await_the_same_key_while_an_earlier_sibling_streams() {
    let (data, release) = loader();
    let route = RouteResponse::ssr_stream_with_loader(
        html! {
            <main>
                {Suspense::new(Field("fast"), ())}
                {Suspense::new(Field("slow"), ())}
                {Field("slow")}
            </main>
        },
        proa_stream::DataResolver::request_scope(Arc::clone(&data)),
    );
    let mut stream = open(route, false).await;
    assert_eq!(prefix(&mut stream), "<main><b>fast</b>");
    assert_eq!(data.fast.load(SeqCst), 1);
    assert_eq!(data.slow.load(SeqCst), 1);
    release.send(()).unwrap();
    assert_eq!(finish(stream).await, "<b>slow</b><b>slow</b></main>");
    assert_eq!(data.slow.load(SeqCst), 1);
}
