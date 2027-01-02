// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

//! Tests the real Axum first-item gate and real local-stream executor with
//! production core/macros, managed drivers and the typed readiness protocol.
use super::*;
use crate::route::local_executor::LocalStreamExecutorConfig;
use futures::{
    channel::{mpsc, oneshot},
    future::{select, Either},
    StreamExt,
};
use http::HeaderValue;
use http_body_util::BodyExt;
use proa_core::{
    head_dispatch::ComponentRole, managed_head::ManagedHead, NoLoader, RenderBuffer, RenderOutcome,
    SendWebContext, WebContext, WebRender, WebRenderSend, WriteBuf, WriteError,
};
use proa_framework_core::{
    managed_response::{LocalEvents, ManagedEvent, ManagedFactory, SendEvents},
    FrameworkError,
};
use proa_macros::{html, html_send};
use std::{future::Future, rc::Rc, sync::Arc, time::Duration};

struct ProductPage {
    body: oneshot::Receiver<()>,
    fail_head: bool,
    fail_body: bool,
}
impl WebRender for ProductPage {
    const ROLE: ComponentRole = ComponentRole::PAGE;
    fn render_head(&self, cx: &mut WebContext) -> impl Future<Output = Result<(), WriteError>> {
        let local = Rc::new(self.fail_head);
        async move {
            std::future::ready(()).await;
            if *local {
                return Err(WriteError::render("lookup failed"));
            }
            cx.head_mut().title("Product")?;
            assert!(cx.response_mut().set_status(StatusCode::CREATED));
            assert!(cx.response_mut().insert_header(
                http::header::CACHE_CONTROL,
                HeaderValue::from_static("private")
            ));
            assert!(cx
                .response_mut()
                .append_set_cookie(HeaderValue::from_static("page=1")));
            Ok(())
        }
    }
    fn render(
        self,
        cx: &mut WebContext,
    ) -> RenderOutcome<impl Future<Output = Result<(), WriteError>>> {
        RenderOutcome::pending(async move {
            let _ = self.body.await;
            if self.fail_body {
                return Err(WriteError::render("late body failure"));
            }
            assert!(!cx.response_mut().set_status(StatusCode::ACCEPTED));
            cx.output_mut().extend_str("PRODUCT_BODY")
        })
    }
}
impl WebRenderSend for ProductPage {
    const ROLE: ComponentRole = ComponentRole::PAGE;
    async fn render_head_send(&self, cx: &mut SendWebContext) -> Result<(), WriteError> {
        if self.fail_head {
            return Err(WriteError::render("lookup failed"));
        }
        cx.head_mut().title("Product")?;
        assert!(cx.response_mut().set_status(StatusCode::CREATED));
        assert!(cx.response_mut().insert_header(
            http::header::CACHE_CONTROL,
            HeaderValue::from_static("private")
        ));
        assert!(cx
            .response_mut()
            .append_set_cookie(HeaderValue::from_static("page=1")));
        Ok(())
    }
    fn render_send(
        self,
        cx: &mut SendWebContext,
    ) -> RenderOutcome<impl Future<Output = Result<(), WriteError>> + Send> {
        RenderOutcome::pending(async move {
            let _ = self.body.await;
            if self.fail_body {
                return Err(WriteError::render("late body failure"));
            }
            assert!(!cx.response_mut().set_status(StatusCode::ACCEPTED));
            cx.output_mut().extend_str("PRODUCT_BODY")
        })
    }
}
struct Document(ProductPage);
// proa-perf-ok(scope): async lifecycle fixture must exercise actual pending child dispatch
impl WebRender for Document {
    fn render(
        self,
        cx: &mut WebContext,
    ) -> RenderOutcome<impl Future<Output = Result<(), WriteError>>> {
        let head = cx.head();
        html! {
            <!DOCTYPE html>
            <html>
                <head>{head}</head>
                <body>{self.0}</body>
            </html>
        }
        .render(cx)
    }
}
impl WebRenderSend for Document {
    fn render_send(
        self,
        cx: &mut SendWebContext,
    ) -> RenderOutcome<impl Future<Output = Result<(), WriteError>> + Send> {
        let head = cx.head();
        html_send! {<!DOCTYPE html><html><head>{head}</head><body>{self.0}</body></html>}
            .render_send(cx)
    }
}
// Same scheduling shape as the existing in-order driver. The out-of-order
// implementation must share this initial-shell pump instead of awaiting the
// complete root before its first yield; boundary batches follow shell closure.
macro_rules! pump {
    ($cx:ident,$page:ident,$tx:ident,$rx:ident,$root:expr)=>{
        async_stream::try_stream!{
            let mut render=Box::pin(async move{
                $root.await?;
                $cx.head_state().document().unwrap().final_check()?;
                for page in $cx.into_output().into_pages(){
                    $tx.unbounded_send(Ok(ManagedEvent::Chunk(page))).map_err(|_|WriteError::StreamClosed)?;
                }
                Ok::<_,WriteError>(())
            });
            loop{
                match select($rx.next(),render).await{
                    Either::Left((Some(event),remaining))=>{render=remaining;yield event?;}
                    Either::Left((None,remaining))=>{remaining.await?;break;}
                    Either::Right((result,_))=>{
                        result?;
                        while let Some(event)=$rx.next().await{yield event?;}
                        break;
                    }
                }
            }
        }
    }
}
fn make_factory(
    send: bool,
    body: oneshot::Receiver<()>,
    fail_head: bool,
    fail_body: bool,
) -> ManagedFactory {
    if send {
        ManagedFactory::Send(Box::new(move || {
            let (tx, mut rx) = mpsc::unbounded::<Result<ManagedEvent, FrameworkError>>();
            let publisher = tx.clone();
            let head = ManagedHead::new(
                1024 * 1024,
                Arc::new(move |response, prefix| {
                    publisher
                        .unbounded_send(Ok(ManagedEvent::Ready { response, prefix }))
                        .map_err(|_| WriteError::StreamClosed)
                }),
            );
            let mut cx = SendWebContext::<NoLoader, RenderBuffer>::new();
            cx.head_mut().manage(head);
            let page = Document(ProductPage {
                body,
                fail_head,
                fail_body,
            });
            Box::pin(pump!(
                cx,
                page,
                tx,
                rx,
                proa_core::render_send_child(&mut cx, page)
            )) as SendEvents
        }))
    } else {
        ManagedFactory::Local(Box::new(move || {
            let (tx, mut rx) = mpsc::unbounded::<Result<ManagedEvent, FrameworkError>>();
            let publisher = tx.clone();
            let head = ManagedHead::new(
                1024 * 1024,
                Arc::new(move |response, prefix| {
                    publisher
                        .unbounded_send(Ok(ManagedEvent::Ready { response, prefix }))
                        .map_err(|_| WriteError::StreamClosed)
                }),
            );
            let mut cx = WebContext::<NoLoader, RenderBuffer>::new();
            cx.head_mut().manage(head);
            let page = Document(ProductPage {
                body,
                fail_head,
                fail_body,
            });
            Box::pin(pump!(
                cx,
                page,
                tx,
                rx,
                proa_core::render_child(&mut cx, page)
            )) as LocalEvents
        }))
    }
}
fn executor() -> LocalStreamExecutor {
    LocalStreamExecutor::new(LocalStreamExecutorConfig::default())
}
fn response(factory: ManagedFactory) -> Response {
    let mut r = FrameworkResponse::html("");
    r.body = FrameworkBody::Managed(factory);
    r.headers
        .insert("x-middleware", HeaderValue::from_static("kept"));
    r.headers.append(
        http::header::SET_COOKIE,
        HeaderValue::from_static("middleware=1"),
    );
    framework_response_to_axum(r)
}
#[tokio::test]
async fn managed_http_ready_arrives_while_page_body_is_still_pending() {
    for send in [false, true] {
        let (release, body) = oneshot::channel();
        let response = tokio::time::timeout(
            Duration::from_secs(3),
            prepare_deferred_framework_stream(
                response(make_factory(send, body, false, false)),
                executor(),
            ),
        )
        .await
        .expect("head must not wait for body");
        assert_eq!(response.status(), StatusCode::CREATED);
        assert_eq!(response.headers()[http::header::CACHE_CONTROL], "private");
        assert_eq!(response.headers()["x-middleware"], "kept");
        assert_eq!(
            response
                .headers()
                .get_all(http::header::SET_COOKIE)
                .iter()
                .count(),
            2
        );
        let mut stream = response.into_body().into_data_stream();
        let mut prefix = Vec::new();
        while !prefix.ends_with(b"<body>") {
            let bytes = tokio::time::timeout(Duration::from_secs(3), stream.next())
                .await
                .unwrap()
                .unwrap()
                .unwrap();
            prefix.extend_from_slice(&bytes);
        }
        assert!(String::from_utf8(prefix.clone())
            .unwrap()
            .contains("<head><title>Product</title></head>"));
        assert!(!String::from_utf8(prefix).unwrap().contains("PRODUCT_BODY"));
        release.send(()).unwrap();
        let mut tail = Vec::new();
        while let Some(bytes) = stream.next().await {
            tail.extend_from_slice(&bytes.unwrap());
        }
        assert_eq!(
            String::from_utf8(tail).unwrap(),
            "PRODUCT_BODY</body></html>"
        );
    }
}
#[tokio::test]
async fn managed_hook_failure_is_500_before_any_document_bytes() {
    for send in [false, true] {
        let (_release, body) = oneshot::channel();
        let response = prepare_deferred_framework_stream(
            response(make_factory(send, body, true, false)),
            executor(),
        )
        .await;
        assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);
        assert_eq!(
            response.into_body().collect().await.unwrap().to_bytes(),
            "render error"
        );
    }
}
#[tokio::test]
async fn managed_failure_after_commit_ends_body_without_replacing_status() {
    for send in [false, true] {
        let (release, body) = oneshot::channel();
        let response = prepare_deferred_framework_stream(
            response(make_factory(send, body, false, true)),
            executor(),
        )
        .await;
        assert_eq!(response.status(), StatusCode::CREATED);
        release.send(()).unwrap();
        assert!(response.into_body().collect().await.is_err());
    }
}
#[tokio::test]
async fn managed_protocol_rejects_bytes_without_ready() {
    let factory = ManagedFactory::Send(Box::new(|| {
        Box::pin(futures::stream::iter([Ok(ManagedEvent::Chunk(
            bytes::Bytes::from_static(b"too early"),
        ))]))
    }));
    let response = prepare_deferred_framework_stream(response(factory), executor()).await;
    assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);
}

#[tokio::test]
async fn managed_protocol_rejects_missing_ready() {
    let factory = ManagedFactory::Send(Box::new(|| Box::pin(futures::stream::empty())));
    let response = prepare_deferred_framework_stream(response(factory), executor()).await;
    assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);
}

#[tokio::test]
async fn managed_protocol_rejects_duplicate_ready_after_commit() {
    let factory = ManagedFactory::Send(Box::new(|| {
        let event = || ManagedEvent::Ready {
            response: proa_core::ResponseContext::new(),
            prefix: vec![bytes::Bytes::from_static(b"<html>")],
        };
        Box::pin(futures::stream::iter([Ok(event()), Ok(event())]))
    }));
    let response = prepare_deferred_framework_stream(response(factory), executor()).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert!(response.into_body().collect().await.is_err());
}

struct CancellationProbe(Arc<std::sync::atomic::AtomicBool>);
impl Drop for CancellationProbe {
    fn drop(&mut self) {
        self.0.store(true, std::sync::atomic::Ordering::SeqCst);
    }
}
fn pending_factory(send: bool, cancelled: Arc<std::sync::atomic::AtomicBool>) -> ManagedFactory {
    if send {
        ManagedFactory::Send(Box::new(move || {
            Box::pin(async_stream::try_stream! {
                let _probe=CancellationProbe(cancelled);
                std::future::pending::<()>().await;
                yield ManagedEvent::Chunk(bytes::Bytes::new());
            })
        }))
    } else {
        ManagedFactory::Local(Box::new(move || {
            Box::pin(async_stream::try_stream! {
                let _probe=CancellationProbe(cancelled);
                std::future::pending::<()>().await;
                yield ManagedEvent::Chunk(bytes::Bytes::new());
            })
        }))
    }
}
#[tokio::test]
async fn preparation_deadline_cancels_pending_local_and_send_sources() {
    for send in [false, true] {
        let cancelled = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let mut initial = response(pending_factory(send, cancelled.clone()));
        initial
            .extensions_mut()
            .insert(ManagedPreparationTimeout(Duration::from_millis(50)));
        let result = tokio::time::timeout(
            Duration::from_secs(3),
            prepare_deferred_framework_stream(initial, executor()),
        )
        .await
        .unwrap();
        assert_eq!(result.status(), StatusCode::GATEWAY_TIMEOUT);
        tokio::time::timeout(Duration::from_secs(3), async {
            while !cancelled.load(std::sync::atomic::Ordering::SeqCst) {
                tokio::task::yield_now().await;
            }
        })
        .await
        .expect("dropping preparation must cancel its source");
        assert_eq!(
            result.into_body().collect().await.unwrap().to_bytes(),
            "render timeout"
        );
    }
}
fn ready_factory(status: StatusCode) -> ManagedFactory {
    ManagedFactory::Send(Box::new(move || {
        let mut decisions = proa_core::ResponseContext::new();
        decisions.set_status(status);
        decisions.insert_header(
            http::header::CONTENT_LENGTH,
            HeaderValue::from_static("999999"),
        );
        decisions.insert_header(
            http::header::TRANSFER_ENCODING,
            HeaderValue::from_static("chunked"),
        );
        Box::pin(futures::stream::iter([Ok(ManagedEvent::Ready {
            response: decisions,
            prefix: vec![bytes::Bytes::from_static(b"<html>prepared</html>")],
        })]))
    }))
}
#[tokio::test]
async fn managed_response_does_not_trust_provider_framing_headers() {
    let mut initial = response(ready_factory(StatusCode::OK));
    initial
        .headers_mut()
        .insert(http::header::CONTENT_LENGTH, HeaderValue::from_static("1"));
    let result = prepare_deferred_framework_stream(initial, executor()).await;
    assert_eq!(result.status(), StatusCode::OK);
    assert!(!result.headers().contains_key(http::header::CONTENT_LENGTH));
    assert!(!result
        .headers()
        .contains_key(http::header::TRANSFER_ENCODING));
    assert_eq!(
        result.into_body().collect().await.unwrap().to_bytes(),
        "<html>prepared</html>"
    );
}
#[tokio::test]
async fn no_body_statuses_do_not_emit_the_prepared_document() {
    for status in [
        StatusCode::NO_CONTENT,
        StatusCode::NOT_MODIFIED,
        StatusCode::RESET_CONTENT,
    ] {
        let result =
            prepare_deferred_framework_stream(response(ready_factory(status)), executor()).await;
        assert_eq!(result.status(), status);
        assert!(!result.headers().contains_key(http::header::CONTENT_LENGTH));
        assert!(result
            .into_body()
            .collect()
            .await
            .unwrap()
            .to_bytes()
            .is_empty());
    }
}
#[tokio::test]
async fn informational_status_cannot_become_a_final_document_response() {
    let result = prepare_deferred_framework_stream(
        response(ready_factory(StatusCode::EARLY_HINTS)),
        executor(),
    )
    .await;
    assert_eq!(result.status(), StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(
        result.into_body().collect().await.unwrap().to_bytes(),
        "invalid document status"
    );
}
#[tokio::test]
async fn body_failure_in_ready_poll_discards_unsent_document() {
    for send in [false, true] {
        let (release, body) = oneshot::channel();
        release.send(()).unwrap();
        let result = prepare_deferred_framework_stream(
            response(make_factory(send, body, false, true)),
            executor(),
        )
        .await;
        assert_eq!(result.status(), StatusCode::INTERNAL_SERVER_ERROR);
        assert_eq!(
            result.into_body().collect().await.unwrap().to_bytes(),
            "render error"
        );
    }
}
#[tokio::test]
async fn axum_head_route_preserves_prepared_headers_and_suppresses_body() {
    use tower::ServiceExt;
    let app = axum::Router::new().route(
        "/",
        axum::routing::get(|| async {
            prepare_deferred_framework_stream(response(ready_factory(StatusCode::OK)), executor())
                .await
        }),
    );
    let request = http::Request::builder()
        .method(http::Method::HEAD)
        .uri("/")
        .body(Body::empty())
        .unwrap();
    let result = app.oneshot(request).await.unwrap();
    assert_eq!(result.status(), StatusCode::OK);
    assert_eq!(result.headers()["x-middleware"], "kept");
    assert!(result
        .into_body()
        .collect()
        .await
        .unwrap()
        .to_bytes()
        .is_empty());
}
#[tokio::test]
async fn redirect_not_found_and_forbidden_are_decided_before_document_bytes() {
    for status in [
        StatusCode::SEE_OTHER,
        StatusCode::NOT_FOUND,
        StatusCode::FORBIDDEN,
    ] {
        let result =
            prepare_deferred_framework_stream(response(ready_factory(status)), executor()).await;
        assert_eq!(result.status(), status);
        assert_eq!(
            result.into_body().collect().await.unwrap().to_bytes(),
            "<html>prepared</html>"
        );
    }
}

#[tokio::test]
async fn actual_route_drivers_publish_before_pending_body_in_every_delivery_mode() {
    for send in [false, true] {
        for mode in [
            proa_core::RenderMode::ChunkedInOrder,
            proa_core::RenderMode::ChunkedOutOfOrder,
        ] {
            let (release, body) = oneshot::channel();
            let page = Document(ProductPage {
                body,
                fail_head: false,
                fail_body: false,
            });
            let route = if send {
                CoreRouteResponse::ssr_stream_send(page)
            } else {
                CoreRouteResponse::ssr_stream(page)
            }
            .with_render_mode(mode)
            .with_head(proa_core::HeadConfig::default());
            let response = route
                .into_stream_framework_response(&Default::default())
                .unwrap();
            let response = tokio::time::timeout(
                Duration::from_secs(2),
                prepare_deferred_framework_stream(framework_response_to_axum(response), executor()),
            )
            .await
            .expect("actual route must publish before body");
            assert_eq!(response.status(), StatusCode::CREATED);
            assert_eq!(response.headers()[http::header::CACHE_CONTROL], "private");
            let mut stream = response.into_body().into_data_stream();
            let mut prefix = Vec::new();
            while !prefix.ends_with(b"<body>") {
                prefix.extend_from_slice(
                    &tokio::time::timeout(Duration::from_secs(2), stream.next())
                        .await
                        .unwrap()
                        .unwrap()
                        .unwrap(),
                );
            }
            assert!(String::from_utf8(prefix)
                .unwrap()
                .contains("<title>Product</title>"));
            release.send(()).unwrap();
            let mut tail = Vec::new();
            while let Some(chunk) = stream.next().await {
                tail.extend_from_slice(&chunk.unwrap());
            }
            assert_eq!(tail, b"PRODUCT_BODY</body></html>");
        }
    }
}

struct ImmediatePage(Arc<std::sync::atomic::AtomicBool>);
impl WebRender for ImmediatePage {
    const ROLE: ComponentRole = ComponentRole::PAGE;
    async fn render_head(&self, cx: &mut WebContext) -> Result<(), WriteError> {
        cx.head_mut().title("Ready first")
    }
    fn render(
        self,
        cx: &mut WebContext,
    ) -> RenderOutcome<impl Future<Output = Result<(), WriteError>>> {
        self.0.store(true, std::sync::atomic::Ordering::SeqCst);
        RenderOutcome::<std::future::Ready<Result<(), WriteError>>>::Done(
            cx.output_mut().extend_str("immediate body"),
        )
    }
}
impl WebRenderSend for ImmediatePage {
    const ROLE: ComponentRole = ComponentRole::PAGE;
    async fn render_head_send(&self, cx: &mut SendWebContext) -> Result<(), WriteError> {
        cx.head_mut().title("Ready first")
    }
    fn render_send(
        self,
        cx: &mut SendWebContext,
    ) -> RenderOutcome<impl Future<Output = Result<(), WriteError>> + Send> {
        self.0.store(true, std::sync::atomic::Ordering::SeqCst);
        RenderOutcome::<std::future::Ready<Result<(), WriteError>>>::Done(
            cx.output_mut().extend_str("immediate body"),
        )
    }
}
struct ImmediateDocument<P>(P);
impl<P: WebRender + Send + 'static> WebRender for ImmediateDocument<P> {
    fn render(
        self,
        cx: &mut WebContext,
    ) -> RenderOutcome<impl Future<Output = Result<(), WriteError>>> {
        let head = cx.head();
        let document = html! {
            <html>
                <head>{head}</head>
                <body>{self.0}</body>
            </html>
        };
        document.render(cx)
    }
}
impl<P: WebRenderSend + 'static> WebRenderSend for ImmediateDocument<P> {
    fn render_send(
        self,
        cx: &mut SendWebContext,
    ) -> RenderOutcome<impl Future<Output = Result<(), WriteError>> + Send> {
        let head = cx.head();
        html_send! {<html><head>{head}</head><body>{self.0}</body></html>}.render_send(cx)
    }
}

// This Page inherits application/layout metadata and never constructs a head hook.
struct InheritedPage(ImmediatePage);
// proa-perf-ok(scope): test the default async head strategy with an immediately ready body
impl WebRender for InheritedPage {
    const ROLE: ComponentRole = ComponentRole::PAGE;
    fn render(
        self,
        cx: &mut WebContext,
    ) -> RenderOutcome<impl Future<Output = Result<(), WriteError>>> {
        self.0.render(cx)
    }
}
impl WebRenderSend for InheritedPage {
    const ROLE: ComponentRole = ComponentRole::PAGE;
    fn render_send(
        self,
        cx: &mut SendWebContext,
    ) -> RenderOutcome<impl Future<Output = Result<(), WriteError>> + Send> {
        self.0.render_send(cx)
    }
}

#[tokio::test]
async fn inherited_head_is_published_before_same_poll_body_work() {
    use std::sync::atomic::Ordering;
    for send in [false, true] {
        for mode in [
            proa_core::RenderMode::ChunkedInOrder,
            proa_core::RenderMode::ChunkedOutOfOrder,
        ] {
            let ran = Arc::new(std::sync::atomic::AtomicBool::new(false));
            let page = ImmediateDocument(InheritedPage(ImmediatePage(ran.clone())));
            let route = if send {
                CoreRouteResponse::ssr_stream_send(page)
            } else {
                CoreRouteResponse::ssr_stream(page)
            }
            .with_render_mode(mode)
            .with_head(
                proa_core::HeadConfig::default()
                    .with_defaults(|head| head.title("Inherited"))
                    .unwrap(),
            );
            let response = route
                .into_stream_framework_response(&Default::default())
                .unwrap();
            let FrameworkBody::Managed(factory) = response.body else {
                panic!("expected managed stream")
            };
            let mut events: LocalEvents = match factory {
                ManagedFactory::Local(make) => make(),
                ManagedFactory::Send(make) => Box::pin(make()),
            };
            let Some(Ok(ManagedEvent::Ready { prefix, .. })) = events.next().await else {
                panic!("inherited head was not published first")
            };
            assert!(
                !ran.load(Ordering::SeqCst),
                "body ran before the inherited head was delivered (send={send}, mode={mode:?})"
            );
            let mut bytes: Vec<u8> = prefix.into_iter().flatten().collect();
            while let Some(event) = events.next().await {
                match event.unwrap() {
                    ManagedEvent::Chunk(page) => bytes.extend_from_slice(&page),
                    ManagedEvent::Ready { .. } => panic!("duplicate Ready"),
                }
            }
            assert!(ran.load(Ordering::SeqCst));
            assert_eq!(
                bytes,
                b"<html><head><title>Inherited</title></head><body>immediate body</body></html>"
            );
        }
    }
}
#[tokio::test]
async fn actual_route_publishes_before_same_poll_body_work() {
    use std::sync::atomic::Ordering;
    for send in [false, true] {
        for mode in [
            proa_core::RenderMode::ChunkedInOrder,
            proa_core::RenderMode::ChunkedOutOfOrder,
        ] {
            let ran = Arc::new(std::sync::atomic::AtomicBool::new(false));
            let page = ImmediateDocument(ImmediatePage(ran.clone()));
            let route = if send {
                CoreRouteResponse::ssr_stream_send(page)
            } else {
                CoreRouteResponse::ssr_stream(page)
            }
            .with_render_mode(mode)
            .with_head(proa_core::HeadConfig::default());
            let response = route
                .into_stream_framework_response(&Default::default())
                .unwrap();
            let FrameworkBody::Managed(factory) = response.body else {
                panic!("expected managed stream")
            };
            let mut events: LocalEvents = match factory {
                ManagedFactory::Local(make) => make(),
                ManagedFactory::Send(make) => Box::pin(make()),
            };
            let Some(Ok(ManagedEvent::Ready { prefix, .. })) = events.next().await else {
                panic!("head was not published first")
            };
            assert!(
                !ran.load(Ordering::SeqCst),
                "body ran in the publication poll"
            );
            let mut bytes = Vec::new();
            for page in prefix {
                bytes.extend_from_slice(&page);
            }
            while let Some(event) = events.next().await {
                match event.unwrap() {
                    ManagedEvent::Chunk(page) => bytes.extend_from_slice(&page),
                    ManagedEvent::Ready { .. } => panic!("duplicate Ready"),
                }
            }
            assert!(ran.load(Ordering::SeqCst));
            assert_eq!(
                bytes,
                b"<html><head><title>Ready first</title></head><body>immediate body</body></html>"
            );
        }
    }
}

struct BodyWork(Arc<std::sync::atomic::AtomicBool>);
impl WebRender for BodyWork {
    fn render(
        self,
        cx: &mut WebContext,
    ) -> RenderOutcome<impl Future<Output = Result<(), WriteError>>> {
        self.0.store(true, std::sync::atomic::Ordering::SeqCst);
        RenderOutcome::<std::future::Ready<Result<(), WriteError>>>::Done(
            cx.output_mut().extend_str("body"),
        )
    }
}
impl WebRenderSend for BodyWork {
    fn render_send(
        self,
        cx: &mut SendWebContext,
    ) -> RenderOutcome<impl Future<Output = Result<(), WriteError>> + Send> {
        self.0.store(true, std::sync::atomic::Ordering::SeqCst);
        RenderOutcome::<std::future::Ready<Result<(), WriteError>>>::Done(
            cx.output_mut().extend_str("body"),
        )
    }
}
struct PageWithOutlet(BodyWork);
// proa-perf-ok(scope): the async outlet must yield before the immediately ready body fixture
impl WebRender for PageWithOutlet {
    const ROLE: ComponentRole = ComponentRole::PAGE;
    async fn render_head(&self, cx: &mut WebContext) -> Result<(), WriteError> {
        cx.head_mut().title("Page outlet")
    }
    fn render(
        self,
        cx: &mut WebContext,
    ) -> RenderOutcome<impl Future<Output = Result<(), WriteError>>> {
        let head = cx.head();
        let document = html! {
            <html>
                <head>{head}</head>
                <body>{self.0}</body>
            </html>
        };
        document.render(cx)
    }
}
impl WebRenderSend for PageWithOutlet {
    const ROLE: ComponentRole = ComponentRole::PAGE;
    async fn render_head_send(&self, cx: &mut SendWebContext) -> Result<(), WriteError> {
        cx.head_mut().title("Page outlet")
    }
    fn render_send(
        self,
        cx: &mut SendWebContext,
    ) -> RenderOutcome<impl Future<Output = Result<(), WriteError>> + Send> {
        let head = cx.head();
        html_send! {<html><head>{head}</head><body>{self.0}</body></html>}.render_send(cx)
    }
}
#[tokio::test]
async fn outlet_inside_page_publishes_before_following_body_child() {
    use std::sync::atomic::Ordering;
    for send in [false, true] {
        let ran = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let page = PageWithOutlet(BodyWork(ran.clone()));
        let route = if send {
            CoreRouteResponse::ssr_stream_send(page)
        } else {
            CoreRouteResponse::ssr_stream(page)
        }
        .with_head(proa_core::HeadConfig::default());
        let response = route
            .into_stream_framework_response(&Default::default())
            .unwrap();
        let FrameworkBody::Managed(factory) = response.body else {
            panic!("expected managed stream")
        };
        let mut events: LocalEvents = match factory {
            ManagedFactory::Local(make) => make(),
            ManagedFactory::Send(make) => Box::pin(make()),
        };
        assert!(matches!(
            events.next().await,
            Some(Ok(ManagedEvent::Ready { .. }))
        ));
        assert!(!ran.load(Ordering::SeqCst));
        while let Some(event) = events.next().await {
            event.unwrap();
        }
        assert!(ran.load(Ordering::SeqCst));
    }
}

struct EmptyHeadPage(oneshot::Receiver<()>);
impl WebRender for EmptyHeadPage {
    const ROLE: ComponentRole = ComponentRole::PAGE;
    fn render(
        self,
        cx: &mut WebContext,
    ) -> RenderOutcome<impl Future<Output = Result<(), WriteError>>> {
        RenderOutcome::pending(async move {
            proa_core::WebRenderSync::render(cx.head(), cx)?;
            let _ = self.0.await;
            cx.output_mut().extend_str("body")
        })
    }
}
impl WebRenderSend for EmptyHeadPage {
    const ROLE: ComponentRole = ComponentRole::PAGE;
    fn render_send(
        self,
        cx: &mut SendWebContext,
    ) -> RenderOutcome<impl Future<Output = Result<(), WriteError>> + Send> {
        RenderOutcome::pending(async move {
            proa_core::WebRenderSendSync::render_send_sync(cx.head(), cx)?;
            let _ = self.0.await;
            cx.output_mut().extend_str("body")
        })
    }
}
#[tokio::test]
async fn empty_head_is_ready_without_a_synthetic_byte_or_ready_body() {
    for send in [false, true] {
        let (release, body) = oneshot::channel();
        let route = if send {
            CoreRouteResponse::ssr_stream_send(EmptyHeadPage(body))
        } else {
            CoreRouteResponse::ssr_stream(EmptyHeadPage(body))
        }
        .with_head(proa_core::HeadConfig::default());
        let response = route
            .into_stream_framework_response(&Default::default())
            .unwrap();
        let response = tokio::time::timeout(
            Duration::from_secs(2),
            prepare_deferred_framework_stream(framework_response_to_axum(response), executor()),
        )
        .await
        .expect("empty Ready is still Ready");
        assert_eq!(response.status(), StatusCode::OK);
        let mut stream = response.into_body().into_data_stream();
        assert!(
            tokio::time::timeout(Duration::from_millis(10), stream.next())
                .await
                .is_err()
        );
        release.send(()).unwrap();
        let mut bytes = Vec::new();
        while let Some(chunk) = stream.next().await {
            bytes.extend_from_slice(&chunk.unwrap());
        }
        assert_eq!(bytes, b"body");
    }
}

struct BadDeferred;
impl WebRender for BadDeferred {
    fn render(
        self,
        cx: &mut WebContext,
    ) -> RenderOutcome<impl Future<Output = Result<(), WriteError>>> {
        let _ignored = cx.head_mut().title("too late");
        RenderOutcome::<std::future::Ready<_>>::Done(cx.output_mut().extend_str("must not publish"))
    }
}
struct DeferredPage;
impl WebRender for DeferredPage {
    const ROLE: ComponentRole = ComponentRole::PAGE;
    fn render(
        self,
        cx: &mut WebContext,
    ) -> RenderOutcome<impl Future<Output = Result<(), WriteError>>> {
        html! {
            <head>{cx.head()}</head>
            <body>{proa_stream::Suspense::new(BadDeferred, "loading")}</body>
        }
        .render(cx)
    }
}
#[tokio::test]
async fn ignored_deferred_metadata_error_terminates_the_body_after_the_ready_prefix() {
    for mode in [
        proa_core::RenderMode::ChunkedInOrder,
        proa_core::RenderMode::ChunkedOutOfOrder,
    ] {
        let route = CoreRouteResponse::ssr_stream(DeferredPage)
            .with_render_mode(mode)
            .with_head(proa_core::HeadConfig::default());
        let response = route
            .into_stream_framework_response(&Default::default())
            .unwrap();
        let response =
            prepare_deferred_framework_stream(framework_response_to_axum(response), executor())
                .await;
        assert_eq!(response.status(), StatusCode::OK);
        let mut stream = response.into_body().into_data_stream();
        let mut bytes = Vec::new();
        let mut failed = false;
        while let Some(chunk) = stream.next().await {
            match chunk {
                Ok(chunk) => bytes.extend_from_slice(&chunk),
                Err(_) => {
                    failed = true;
                    break;
                }
            }
        }
        assert!(
            failed,
            "detached failures must not disappear after initial root finalization"
        );
        let html = String::from_utf8(bytes).unwrap();
        assert!(
            html.contains("<body>"),
            "discarded a committed prefix in {mode:?}: {html}"
        );
        assert!(!html.contains("must not publish"));
    }
}

#[tokio::test]
async fn buffered_local_and_send_use_the_same_head_values_and_status() {
    for send in [false, true] {
        let (release, body) = oneshot::channel();
        release.send(()).unwrap();
        let page = Document(ProductPage {
            body,
            fail_head: false,
            fail_body: false,
        });
        let route = if send {
            CoreRouteResponse::ssr_async_send(page)
        } else {
            CoreRouteResponse::ssr_async(page)
        }
        .with_head(proa_core::HeadConfig::default());
        let response = route
            .into_framework_response(&Default::default())
            .await
            .unwrap();
        assert_eq!(response.status, StatusCode::CREATED);
        let FrameworkBody::Full(bytes) = response.body else {
            panic!("expected buffered body")
        };
        let html = String::from_utf8(bytes.to_vec()).unwrap();
        assert!(html.contains("<head><title>Product</title></head><body>PRODUCT_BODY</body>"));
    }
}

#[tokio::test]
async fn buffered_client_responses_preserve_body_decisions_without_managed_head() {
    struct Created;
    impl Created {
        fn stage(response: &mut proa_core::ResponseContext) {
            response.set_status(StatusCode::CREATED);
            response.insert_header(http::header::LOCATION, HeaderValue::from_static("/new"));
            response.append_set_cookie(HeaderValue::from_static("a=1"));
            response.append_set_cookie(HeaderValue::from_static("b=2"));
        }
    }
    impl proa_core::WebRenderSync for Created {
        fn render(self, cx: &mut WebContext) -> Result<(), WriteError> {
            Self::stage(cx.response_mut());
            Ok(())
        }
    }
    impl proa_core::WebRenderSendSync for Created {
        fn render_send_sync(self, cx: &mut SendWebContext) -> Result<(), WriteError> {
            Self::stage(cx.response_mut());
            Ok(())
        }
    }

    for route in [
        CoreRouteResponse::ssr(Created),
        CoreRouteResponse::ssr_async(proa_core::to_async(Created)),
        CoreRouteResponse::ssr_async_send(proa_core::to_send(Created)),
    ] {
        let response = route
            .into_client_payload_framework_response(None, &Default::default())
            .await;
        assert_eq!(response.status, StatusCode::CREATED);
        assert_eq!(response.headers[http::header::LOCATION], "/new");
        assert_eq!(
            response
                .headers
                .get_all(http::header::SET_COOKIE)
                .iter()
                .count(),
            2
        );
        assert_eq!(
            response.headers[http::header::CONTENT_TYPE],
            "application/json; charset=utf-8"
        );
    }
}

#[tokio::test]
async fn client_payload_preserves_dynamic_title_status_cookies_and_cache_policy() {
    for send in [false, true] {
        let (release, body) = oneshot::channel();
        release.send(()).unwrap();
        let page = Document(ProductPage {
            body,
            fail_head: false,
            fail_body: false,
        });
        let route = if send {
            CoreRouteResponse::ssr_async_send(page)
        } else {
            CoreRouteResponse::ssr_async(page)
        }
        .with_head(proa_core::HeadConfig::default());
        let response = route
            .into_client_payload_framework_response(
                Some("stale static title".into()),
                &Default::default(),
            )
            .await;
        assert_eq!(response.status, StatusCode::CREATED);
        assert_eq!(
            response.headers[http::header::CONTENT_TYPE],
            "application/json; charset=utf-8"
        );
        assert_eq!(response.headers[http::header::CACHE_CONTROL], "private");
        assert_eq!(response.headers[http::header::SET_COOKIE], "page=1");
        let FrameworkBody::Full(bytes) = response.body else {
            panic!("expected JSON")
        };
        let payload: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(payload["title"], "Product");
        assert!(payload["html"]
            .as_str()
            .unwrap()
            .contains("<title>Product</title>"));
    }
}
fn layout_request() -> proa_framework_core::FrameworkRequestContext {
    let mut request = proa_framework_core::FrameworkRequestContext::default();
    request
        .request
        .headers_mut()
        .insert("x-proa-client", HeaderValue::from_static("layout"));
    request
}

#[tokio::test]
async fn send_layout_visits_keep_the_head_and_merge_ordered_child_artifacts() {
    use proa_framework_core::{
        finalize_route_response_deferred, RouteFinalization, RouteFinalizeMode,
    };
    use proa_stream::Suspense;

    struct Section(Arc<tokio::sync::Barrier>, oneshot::Receiver<&'static str>);
    impl WebRenderSend for Section {
        fn render_send(
            self,
            cx: &mut SendWebContext,
        ) -> RenderOutcome<impl Future<Output = Result<(), WriteError>> + Send> {
            RenderOutcome::pending(async move {
                assert_eq!(cx.render_mode(), proa_core::RenderMode::Static);
                self.0.wait().await;
                let value = self
                    .1
                    .await
                    .map_err(|_| WriteError::render("section failed"))?;
                cx.rsjs_query_seed_json(value, r#"{"data":42}"#);
                cx.output_mut().extend_str(value)
            })
        }
    }
    struct Sections(Section, Section);
    impl WebRenderSend for Sections {
        const ROLE: ComponentRole = ComponentRole::PAGE;
        async fn render_head_send(&self, cx: &mut SendWebContext) -> Result<(), WriteError> {
            cx.response_mut()
                .append_set_cookie(HeaderValue::from_static("page=1"));
            cx.head_mut().title("Details")
        }
        fn render_send(
            self,
            cx: &mut SendWebContext,
        ) -> RenderOutcome<impl Future<Output = Result<(), WriteError>> + Send> {
            html_send! {
                <main>
                    {Suspense::new(self.0, "loading")}
                    <hr />
                    {Suspense::new(self.1, "loading")}
                </main>
            }
            .render_send(cx)
        }
    }
    for case in ["complete", "fail", "cancel"] {
        let gate = Arc::new(tokio::sync::Barrier::new(3));
        let (first, a) = oneshot::channel();
        let (second, b) = oneshot::channel();
        let page = Sections(Section(gate.clone(), a), Section(gate.clone(), b));
        let route = CoreRouteResponse::ssr_stream_send(ImmediateDocument(page))
            .with_head(proa_core::HeadConfig::default());
        let RouteFinalization::Send(mut render) = finalize_route_response_deferred(
            route,
            layout_request(),
            RouteFinalizeMode::ClientPayload { page_title: None },
        ) else {
            panic!("expected a Send render")
        };
        tokio::select! {
            _ = gate.wait() => {}
            _ = &mut render => panic!("response finished ahead of its sections"),
            _ = tokio::time::sleep(Duration::from_secs(5)) => panic!("sections ran serially"),
        }
        if case == "cancel" {
            drop(render);
            assert!(first.is_canceled() && second.is_canceled());
            continue;
        }
        if case == "fail" {
            drop(first);
            let response = tokio::time::timeout(Duration::from_secs(5), render)
                .await
                .unwrap()
                .unwrap();
            assert_eq!(response.status, StatusCode::INTERNAL_SERVER_ERROR);
            assert!(second.is_canceled());
            continue;
        }
        second.send(r#"["stock"]"#).unwrap();
        assert!(futures::poll!(&mut render).is_pending());
        first.send(r#"["price"]"#).unwrap();
        let response = render.await.unwrap();
        assert_eq!(response.headers[http::header::SET_COOKIE], "page=1");
        let FrameworkBody::Full(bytes) = response.body else {
            panic!("expected JSON")
        };
        let payload: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(payload["title"], "Details");
        let html = payload["html"].as_str().unwrap();
        assert!(html.contains("<head><title>Details</title></head><body><main>"));
        assert!(html.find("price").unwrap() < html.find("stock").unwrap());
        assert!(html.ends_with("</main></body></html>"));
        assert!(!html.contains("loading"));
        let assets = payload["assets"].as_str().unwrap();
        for key in ["price", "stock"] {
            assert_eq!(assets.matches(key).count(), 1);
        }
    }
}

#[tokio::test]
async fn a_layout_visit_can_rewind_a_whole_error_boundary_around_suspense() {
    use proa_core::ErrorBoundary;
    use proa_stream::Suspense;

    struct BrokenSync;
    impl proa_core::WebRenderSync for BrokenSync {
        fn render(self, cx: &mut WebContext) -> Result<(), WriteError> {
            cx.output_mut().extend_str("uncommitted")?;
            cx.flush_stream_chunk()?;
            Err(WriteError::render("sync section failed"))
        }
    }

    struct Other(oneshot::Sender<()>);
    impl WebRender for Other {
        fn render(
            self,
            cx: &mut WebContext,
        ) -> RenderOutcome<impl Future<Output = Result<(), WriteError>>> {
            RenderOutcome::pending(async move {
                SeedChild.render(cx).resolve().await?;
                self.0.send(()).unwrap();
                Ok(())
            })
        }
    }
    struct Broken(oneshot::Receiver<()>);
    impl WebRender for Broken {
        fn render(
            self,
            cx: &mut WebContext,
        ) -> RenderOutcome<impl Future<Output = Result<(), WriteError>>> {
            RenderOutcome::pending(async move {
                cx.rsjs_query_seed_json(r#"["discarded"]"#, r#"{"data":1}"#);
                // A manual flush inside the failed subtree must not publish
                // the <aside>. The concurrent sibling's seed must survive.
                cx.flush_stream_chunk()?;
                self.0.await.unwrap();
                Err(WriteError::render("section failed"))
            })
        }
    }
    struct Recover;
    impl WebRender for Recover {
        const ROLE: ComponentRole = ComponentRole::PAGE;
        fn render(
            self,
            cx: &mut WebContext,
        ) -> RenderOutcome<impl Future<Output = Result<(), WriteError>>> {
            let (done, wait) = oneshot::channel();
            let section = html! {
                <aside>{Suspense::new(Broken(wait), "loading")}</aside>
            };
            html! {
                {proa_core::to_async(ErrorBoundary::new(BrokenSync, "retry"))}
                {Suspense::new(Other(done), "loading")}
                {ErrorBoundary::new(section, "unavailable")}
            }
            .render(cx)
        }
    }
    let route = CoreRouteResponse::ssr_stream(ImmediateDocument(Recover))
        .with_head(proa_core::HeadConfig::default());
    let response = tokio::time::timeout(
        Duration::from_secs(5),
        route.into_client_payload_framework_response(None, &layout_request()),
    )
    .await
    .expect("the sibling must be able to finish during recovery");
    assert_eq!(response.status, StatusCode::OK);
    let FrameworkBody::Full(bytes) = response.body else {
        panic!("expected JSON")
    };
    let payload: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert!(payload["html"]
        .as_str()
        .unwrap()
        .contains("<body>retrydeferred-resultunavailable</body>"));
    let assets = payload["assets"].as_str().unwrap();
    assert_eq!(assets.matches("managed-stock").count(), 1);
    assert!(!assets.contains("discarded"));
}

struct SyncPage {
    clear: bool,
    status: StatusCode,
}
impl proa_core::WebRenderSync for SyncPage {
    const ROLE: ComponentRole = ComponentRole::PAGE;
    fn render_head(&self, cx: &mut WebContext) -> impl proa_core::SyncHeadOperation {
        assert!(cx.response_mut().set_status(self.status));
        if self.clear {
            cx.head_mut().clear_title()
        } else {
            Ok(())
        }
    }
    fn render(self, cx: &mut WebContext) -> Result<(), WriteError> {
        proa_core::WebRenderSync::render(
            proa_macros::html_sync! {
                <head>{cx.head()}</head>
                <body>"body"</body>
            },
            cx,
        )
    }
}
#[tokio::test]
async fn sync_app_defaults_explicit_clear_and_manual_override() {
    let config = proa_core::HeadConfig::default()
        .with_defaults(|head| head.title("default title"))
        .unwrap();
    let request = proa_framework_core::FrameworkRequestContext {
        head: Some(config.into()),
        ..Default::default()
    };
    for clear in [false, true] {
        let route = CoreRouteResponse::ssr(SyncPage {
            clear,
            status: StatusCode::ACCEPTED,
        });
        let response = route
            .into_client_payload_framework_response(Some("legacy title".into()), &request)
            .await;
        assert_eq!(response.status, StatusCode::ACCEPTED);
        let FrameworkBody::Full(bytes) = response.body else {
            panic!("expected JSON")
        };
        let payload: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        if clear {
            assert!(payload.get("title").is_none());
            assert!(!payload["html"].as_str().unwrap().contains("<title>"));
        } else {
            assert_eq!(payload["title"], "default title");
        }
    }
    let response = CoreRouteResponse::ssr_sync("manual")
        .without_head()
        .into_framework_response(&request)
        .await
        .unwrap();
    let FrameworkBody::Full(bytes) = response.body else {
        panic!("expected buffered")
    };
    assert_eq!(&bytes[..], b"manual");
}
#[tokio::test]
async fn managed_buffered_and_client_paths_enforce_bodyless_status() {
    for status in [
        StatusCode::NO_CONTENT,
        StatusCode::RESET_CONTENT,
        StatusCode::NOT_MODIFIED,
    ] {
        for client in [false, true] {
            let route = CoreRouteResponse::ssr(SyncPage {
                clear: false,
                status,
            })
            .with_head(proa_core::HeadConfig::default());
            let response = if client {
                route
                    .into_client_payload_framework_response(None, &Default::default())
                    .await
            } else {
                route
                    .into_framework_response(&Default::default())
                    .await
                    .unwrap()
            };
            assert_eq!(response.status, status);
            let FrameworkBody::Full(bytes) = response.body else {
                panic!("expected buffered")
            };
            assert!(bytes.is_empty());
        }
    }
}
#[tokio::test]
async fn deferred_head_cannot_weaken_middleware_cache_bypass() {
    let (release, body) = oneshot::channel();
    release.send(()).unwrap();
    let route = CoreRouteResponse::ssr_stream(Document(ProductPage {
        body,
        fail_head: false,
        fail_body: false,
    }))
    .with_head(proa_core::HeadConfig::default());
    let response = route
        .into_stream_framework_response(&Default::default())
        .unwrap();
    let mut response = framework_response_to_axum(response);
    response.headers_mut().insert(
        http::header::CACHE_CONTROL,
        HeaderValue::from_static("private, no-store"),
    );
    response.headers_mut().insert(
        http::header::VARY,
        HeaderValue::from_static("Accept-Encoding"),
    );
    let response = prepare_deferred_framework_stream(response, executor()).await;
    assert_eq!(
        response.headers()[http::header::CACHE_CONTROL],
        "private, no-store"
    );
    assert_eq!(response.headers()[http::header::VARY], "Accept-Encoding");
}

struct SeedChild;
impl WebRender for SeedChild {
    fn render(
        self,
        cx: &mut WebContext,
    ) -> RenderOutcome<impl Future<Output = Result<(), WriteError>>> {
        RenderOutcome::pending(async move {
            tokio::task::yield_now().await;
            cx.rsjs_query_seed_json(r#"["managed-stock"]"#, r#"{"data":42}"#);
            cx.output_mut().extend_str("deferred-result")
        })
    }
}
struct SeedPage;
impl WebRender for SeedPage {
    const ROLE: ComponentRole = ComponentRole::PAGE;
    fn render(
        self,
        cx: &mut WebContext,
    ) -> RenderOutcome<impl Future<Output = Result<(), WriteError>>> {
        html! {
            <html>
                <head>{cx.head()}</head>
                <body>{proa_stream::Suspense::new(SeedChild, "loading")}</body>
            </html>
        }
        .render(cx)
    }
}
#[tokio::test]
async fn managed_ooo_keeps_rsjs_seed_before_boundary_swap_after_shell() {
    let route = CoreRouteResponse::ssr(SeedPage).with_head(proa_core::HeadConfig::default());
    let response = route
        .into_stream_framework_response(&Default::default())
        .unwrap();
    let response =
        prepare_deferred_framework_stream(framework_response_to_axum(response), executor()).await;
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    let html = std::str::from_utf8(&bytes).unwrap();
    let shell_end = html.find("</html>").unwrap();
    let seed = html.find("managed-stock").unwrap();
    let swap = html.find("<template id=\"proa-tpl-").unwrap();
    assert!(shell_end < seed && seed < swap, "{html}");
    use base64::Engine as _;
    let encoded = html[swap..]
        .split_once('>')
        .unwrap()
        .1
        .split_once("</template>")
        .unwrap()
        .0;
    assert_eq!(
        base64::engine::general_purpose::STANDARD
            .decode(encoded)
            .unwrap(),
        b"deferred-result"
    );
    assert_eq!(html.matches("managed-stock").count(), 1);
}

#[tokio::test]
async fn axum_context_layer_supplies_defaults_for_document_and_client_requests() {
    use tower::ServiceExt;
    let head = proa_core::HeadConfig::default()
        .with_defaults(|head| head.title("configured title"))
        .unwrap();
    let app = axum::Router::new()
        .route(
            "/",
            axum::routing::get(|| async {
                RouteResponse::ssr(SyncPage {
                    clear: false,
                    status: StatusCode::ACCEPTED,
                })
            }),
        )
        .layer(crate::RouteContextLayer::new(Arc::new(Default::default())).with_head(head));
    for client in [false, true] {
        let mut request = http::Request::builder().uri("/");
        if client {
            request = request.header("X-Proa-Client", "true");
        }
        let response = app
            .clone()
            .oneshot(request.body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::ACCEPTED);
        assert!(response
            .headers()
            .get_all(http::header::VARY)
            .iter()
            .any(|value| value == "X-Proa-Client"));
        if client {
            assert_eq!(
                response.headers()[http::header::CACHE_CONTROL],
                "private, no-store"
            );
        }
        let bytes = response.into_body().collect().await.unwrap().to_bytes();
        if client {
            let payload: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
            assert_eq!(payload["title"], "configured title");
        } else {
            assert!(std::str::from_utf8(&bytes)
                .unwrap()
                .contains("<head><title>configured title</title></head>"));
        }
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn client_navigation_defers_pending_streams_on_a_multi_thread_runtime() {
    use axum::response::IntoResponse;
    use tower::ServiceExt;
    let app = axum::Router::new()
        .route(
            "/",
            axum::routing::get(|| async {
                let response = RouteResponse::ssr_stream(SeedChild).into_response();
                assert!(response.extensions().get::<DeferredRender>().is_some());
                response
            }),
        )
        .layer(crate::RouteContextLayer::new(Arc::new(Default::default())));
    let request = http::Request::builder()
        .uri("/")
        .header("X-Proa-Client", "true")
        .body(Body::empty())
        .unwrap();
    let response = app.oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers()[http::header::VARY], "X-Proa-Client");
    assert_eq!(
        response.headers()[http::header::CACHE_CONTROL],
        "private, no-store"
    );
    assert_eq!(
        response.headers()[http::header::CONTENT_TYPE],
        "application/json; charset=utf-8"
    );
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    let payload: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    let html = payload["html"].as_str().unwrap();
    assert!(html.starts_with("deferred-result"));
    assert_eq!(html.matches("rsjs-query-seed-table").count(), 1);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn public_client_responses_keep_both_vary_fields_after_header_replacement() {
    use axum::response::IntoResponse;
    use tower::ServiceExt;
    for deferred in [false, true] {
        let app = axum::Router::new()
            .route(
                "/",
                axum::routing::get(move || async move {
                    let mut response = if deferred {
                        RouteResponse::ssr_async(SeedChild).into_response()
                    } else {
                        RouteResponse::ssr_sync("sync").into_response()
                    };
                    assert_eq!(
                        response.extensions().get::<DeferredRender>().is_some(),
                        deferred
                    );
                    response.headers_mut().insert(
                        http::header::CACHE_CONTROL,
                        HeaderValue::from_static("public, max-age=60"),
                    );
                    response
                        .headers_mut()
                        .insert(http::header::VARY, HeaderValue::from_static("Origin"));
                    response
                }),
            )
            .layer(crate::RouteContextLayer::new(Arc::new(Default::default())));
        let request = http::Request::builder()
            .uri("/")
            .header("X-Proa-Client", "true")
            .body(Body::empty())
            .unwrap();
        let response = app.oneshot(request).await.unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let mut policies = response
            .headers()
            .get_all(http::header::CACHE_CONTROL)
            .iter();
        assert_eq!(policies.next().unwrap(), "public, max-age=60");
        assert!(policies.next().is_none());
        let vary = response.headers().get_all(http::header::VARY);
        assert_eq!(vary.iter().filter(|v| *v == "Origin").count(), 1);
        assert_eq!(vary.iter().filter(|v| *v == "X-Proa-Client").count(), 1);
    }
}

#[tokio::test]
async fn page_cache_separates_html_hits_from_client_navigation_in_both_layer_orders() {
    use tower::ServiceExt;
    for outer in [false, true] {
        let app = axum::Router::new().route(
            "/",
            axum::routing::get(|| async {
                RouteResponse::ssr(SyncPage {
                    clear: false,
                    status: StatusCode::OK,
                })
            }),
        );
        let context = crate::RouteContextLayer::new(Arc::new(Default::default()))
            .with_head(proa_core::HeadConfig::default());
        let cache = crate::PageCacheLayer::new("build");
        let app = if outer {
            app.layer(context).layer(cache)
        } else {
            app.layer(cache).layer(context)
        };
        for expected in ["MISS", "HIT", "BYPASS", "HIT"] {
            let client = expected == "BYPASS";
            let mut request = http::Request::builder().uri("/");
            if client {
                request = request.header("X-Proa-Client", "true");
            }
            let response = app
                .clone()
                .oneshot(request.body(Body::empty()).unwrap())
                .await
                .unwrap();
            assert_eq!(response.status(), StatusCode::OK);
            let headers = response.headers();
            assert_eq!(headers["x-proa-page-cache"], expected, "outer={outer}");
            assert!(headers.get_all(http::header::VARY).iter().any(|value| value
                .to_str()
                .unwrap()
                .eq_ignore_ascii_case("x-proa-client")));
            if client {
                assert_eq!(headers[http::header::CACHE_CONTROL], "private, no-store");
                let bytes = response.into_body().collect().await.unwrap().to_bytes();
                let payload: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
                assert!(payload["html"].is_string());
            } else {
                assert!(headers[http::header::CONTENT_TYPE]
                    .to_str()
                    .unwrap()
                    .starts_with("text/html"));
                response.into_body().collect().await.unwrap();
            }
        }
    }
}

#[tokio::test]
async fn awaiting_client_response_exposes_cache_defaults_to_conditional_middleware() {
    use tower::ServiceExt;
    for streaming in [false, true] {
        let app = axum::Router::new()
            .route(
                "/",
                axum::routing::get(move || async move {
                    let plan = if streaming {
                        RouteResponse::ssr_stream(SeedChild)
                    } else {
                        RouteResponse::ssr_sync("sync")
                    };
                    let mut response = plan.await;
                    response
                        .headers_mut()
                        .entry(http::header::CACHE_CONTROL)
                        .or_insert(HeaderValue::from_static("public, max-age=60"));
                    response
                }),
            )
            .layer(crate::RouteContextLayer::new(Arc::new(Default::default())));
        let request = http::Request::builder()
            .uri("/")
            .header("X-Proa-Client", "true")
            .body(Body::empty())
            .unwrap();
        let response = app.oneshot(request).await.unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response.headers()[http::header::CACHE_CONTROL],
            "private, no-store"
        );
    }
}
