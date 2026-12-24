// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

//! Signal-aware Axum serving with a bounded graceful-shutdown window.

use std::future::Future;
use std::io;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use axum::{body::Body, Router};
use futures::FutureExt;
use hyper::body::Incoming;
use hyper_util::{
    rt::{TokioExecutor, TokioIo, TokioTimer},
    server::{conn::auto::Builder, graceful::GracefulShutdown},
    service::TowerToHyperService,
};
use tokio::{net::TcpListener, sync::Semaphore, task::JoinSet};
use tower::ServiceExt as _;

/// The generated production scaffold's graceful-drain deadline.
pub const DEFAULT_GRACEFUL_SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(30);

/// First request deadline (including protocol detection) and subsequent HTTP/1 header timeout.
const DEFAULT_HEADER_READ_TIMEOUT: Duration = Duration::from_secs(15);

/// Default ceiling on concurrent accepted TCP connections to prevent FD exhaustion.
const DEFAULT_MAX_CONCURRENT_CONNECTIONS: usize = 10_000;

/// Backoff applied after a transient `accept()` error such as `EMFILE` or `ECONNABORTED`.
const ACCEPT_ERROR_BACKOFF: Duration = Duration::from_millis(50);

/// How a signal-aware server finished draining its accepted connections.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShutdownOutcome {
    /// Every accepted connection finished within the configured deadline.
    Drained,
    /// The deadline elapsed and the remaining connection tasks were aborted.
    DeadlineExceeded,
}

/// Serve an Axum router until Ctrl-C or SIGTERM, then drain accepted
/// connections for at most `drain_timeout`.
///
/// The deadline starts when the signal arrives, not when the server starts.
/// Once signalled, the listener is dropped so no new connections are accepted.
/// Live query subscriptions end when draining begins. Ordinary requests and
/// finite mutation streams may finish. If the deadline expires, remaining
/// connection tasks are aborted, which drops their response bodies and
/// propagates cancellation into Proa streaming responses.
pub async fn serve(
    listener: TcpListener,
    app: Router,
    drain_timeout: Duration,
) -> io::Result<ShutdownOutcome> {
    serve_with_shutdown(listener, app, drain_timeout, shutdown_signal()).await
}

/// Like [`serve`], with an injectable shutdown future for supervisors and
/// deterministic integration tests.
///
/// Application entry points normally use [`serve`]. This variant is useful
/// when shutdown comes from an existing cancellation primitive instead of an
/// operating-system signal.
pub async fn serve_with_shutdown<F>(
    listener: TcpListener,
    app: Router,
    drain_timeout: Duration,
    shutdown: F,
) -> io::Result<ShutdownOutcome>
where
    F: Future<Output = ()> + Send,
{
    serve_with_accept(
        listener,
        app,
        drain_timeout,
        shutdown,
        Arc::new(Semaphore::new(DEFAULT_MAX_CONCURRENT_CONNECTIONS)),
        TcpListener::accept,
    )
    .await
}

async fn serve_with_accept(
    listener: TcpListener,
    app: Router,
    drain_timeout: Duration,
    shutdown: impl Future<Output = ()> + Send,
    connection_permits: Arc<Semaphore>,
    mut accept: impl AsyncFnMut(
        &TcpListener,
    ) -> io::Result<(tokio::net::TcpStream, std::net::SocketAddr)>,
) -> io::Result<ShutdownOutcome> {
    // `proa dev` sets `PROA_DEV_RELOAD_PORT` on the server processes it
    // spawns, which is the only way this layer is ever built. A production
    // start pays one environment read here and nothing after it.
    let reload = crate::dev_reload::layer_from_env();
    let app = match &reload {
        Some(layer) => {
            tracing::info!("live reload client injection enabled for this dev server");
            layer.clone().wrap(app)
        }
        None => app,
    };
    // Scope the signal to this listener. Responses already in flight and
    // subscriptions arriving on an accepted connection both see shutdown.
    let (stop_queries, stopped) = tokio::sync::oneshot::channel::<()>();
    let stopped = stopped.map(|_| ()).shared();
    let app = app
        .into_service::<Body>()
        .map_response(move |response| crate::query_events::end_on_shutdown(response, stopped));
    let graceful = GracefulShutdown::new();
    let mut connections = JoinSet::new();
    tokio::pin!(shutdown);
    crate::DevServerStartup::http_listener_ready(&listener)?;

    loop {
        tokio::select! {
            biased;
            () = &mut shutdown => break,
            completed = connections.join_next(), if !connections.is_empty() => {
                report_connection_task(completed);
            }
            (permit, accepted) = async {
                // Acquire before accepting so the kernel applies backpressure.
                // Keep both waits cancellable by shutdown and task completion.
                let permit = connection_permits.clone().acquire_owned().await
                    .expect("server never closes the connection semaphore");
                (permit, accept(&listener).await)
            } => {
                let (stream, remote_addr) = match accepted {
                    Ok(pair) => pair,
                    Err(error) if is_transient_accept_error(&error) => {
                        tracing::warn!(?error, "transient accept error; backing off");
                        tokio::select! {
                            biased;
                            () = &mut shutdown => break,
                            () = tokio::time::sleep(ACCEPT_ERROR_BACKOFF) => continue,
                        }
                    }
                    Err(error) => return Err(error),
                };
                // Hyper starts its HTTP/1 timer only after protocol detection.
                // Bound that wait too, ending the deadline at the first complete
                // request head so long responses and streams can still finish.
                let deadline = tokio::time::Instant::now() + DEFAULT_HEADER_READ_TIMEOUT;
                let received_headers = Arc::new(AtomicBool::new(false));
                let received = Arc::clone(&received_headers);
                let app = app.clone().map_request(move |request: http::Request<Incoming>| {
                    received.store(true, Ordering::Relaxed);
                    request.map(Body::new)
                });
                let watcher = graceful.watcher();

                connections.spawn(async move {
                    let _permit = permit;
                    let io = TokioIo::new(stream);
                    let service = TowerToHyperService::new(app);
                    let mut builder = Builder::new(TokioExecutor::new());
                    builder
                        .http1()
                        .timer(TokioTimer::new())
                        .header_read_timeout(DEFAULT_HEADER_READ_TIMEOUT);
                    let connection = builder.serve_connection_with_upgrades(io, service);

                    let watched = watcher.watch(connection);
                    tokio::pin!(watched);
                    let result = match tokio::time::timeout_at(deadline, &mut watched).await {
                        Ok(result) => result,
                        Err(_) if received_headers.load(Ordering::Relaxed) => watched.await,
                        Err(_) => return,
                    };
                    if let Err(error) = result {
                        tracing::debug!(?error, %remote_addr, "HTTP connection ended with an error");
                    }
                });
            }
        }
    }

    // Closing the listener is the admission-control boundary. Everything in
    // `connections` was accepted before the shutdown signal.
    drop(listener);
    let _ = stop_queries.send(());
    if let Some(reload) = reload {
        reload.shutdown();
    }
    tracing::info!(
        accepted_connections = graceful.count(),
        ?drain_timeout,
        "shutdown signal received; draining accepted connections"
    );

    match tokio::time::timeout(drain_timeout, graceful.shutdown()).await {
        Ok(()) => {
            while let Some(completed) = connections.join_next().await {
                report_connection_task(Some(completed));
            }
            tracing::info!("graceful shutdown drain completed");
            Ok(ShutdownOutcome::Drained)
        }
        Err(_) => {
            let remaining_connections = connections.len();
            tracing::warn!(
                remaining_connections,
                ?drain_timeout,
                "graceful shutdown deadline elapsed; aborting remaining connections"
            );
            connections.abort_all();
            while connections.join_next().await.is_some() {}
            Ok(ShutdownOutcome::DeadlineExceeded)
        }
    }
}

fn is_transient_accept_error(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::ConnectionRefused
            | io::ErrorKind::ConnectionAborted
            | io::ErrorKind::ConnectionReset
            | io::ErrorKind::Interrupted
            | io::ErrorKind::WouldBlock
            | io::ErrorKind::TimedOut
            | io::ErrorKind::OutOfMemory
    ) || resource_exhausted(error.raw_os_error())
}

#[cfg(unix)]
fn resource_exhausted(errno: Option<i32>) -> bool {
    matches!(
        errno,
        Some(libc::EMFILE | libc::ENFILE | libc::ENOBUFS | libc::EPROTO)
    )
}

#[cfg(windows)]
fn resource_exhausted(errno: Option<i32>) -> bool {
    // WSAEMFILE, WSAENOBUFS.
    matches!(errno, Some(10024 | 10055))
}

#[cfg(not(any(unix, windows)))]
fn resource_exhausted(_: Option<i32>) -> bool {
    false
}

fn report_connection_task(completed: Option<Result<(), tokio::task::JoinError>>) {
    if let Some(Err(error)) = completed {
        tracing::error!(?error, "HTTP connection task failed");
    }
}

async fn shutdown_signal() {
    let ctrl_c = async {
        tokio::signal::ctrl_c()
            .await
            .expect("install Ctrl-C signal handler");
    };

    #[cfg(unix)]
    let terminate = async {
        tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
            .expect("install SIGTERM handler")
            .recv()
            .await;
    };

    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        () = ctrl_c => {}
        () = terminate => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accept_retries_resource_pressure_and_connection_errors() {
        assert!(is_transient_accept_error(
            &io::ErrorKind::ConnectionAborted.into()
        ));
        assert!(!is_transient_accept_error(
            &io::ErrorKind::InvalidInput.into()
        ));
        #[cfg(unix)]
        for code in [libc::EMFILE, libc::ENFILE, libc::ENOBUFS] {
            assert!(is_transient_accept_error(&io::Error::from_raw_os_error(
                code
            )));
        }
    }

    #[tokio::test(start_paused = true)]
    async fn shutdown_interrupts_wait_for_connection_capacity() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let permits = Arc::new(Semaphore::new(1));
        let held = permits.clone().acquire_owned().await.unwrap();
        let (stop, stopped) = tokio::sync::oneshot::channel();
        let server = serve_with_accept(
            listener,
            Router::new(),
            Duration::from_secs(1),
            async { stopped.await.unwrap() },
            permits,
            async |_| panic!("accept must wait for the only permit"),
        );
        tokio::pin!(server);
        assert!(futures::poll!(&mut server).is_pending());
        stop.send(()).unwrap();
        // Keep the only permit held until shutdown has actually completed.
        let outcome = tokio::time::timeout(Duration::from_secs(1), server)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(outcome, ShutdownOutcome::Drained);
        drop(held);
    }

    #[tokio::test(start_paused = true)]
    async fn shutdown_interrupts_transient_accept_backoff() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let (stop, stopped) = tokio::sync::oneshot::channel();
        let attempted = std::cell::Cell::new(false);
        let server = serve_with_accept(
            listener,
            Router::new(),
            Duration::from_secs(1),
            async { stopped.await.unwrap() },
            Arc::new(Semaphore::new(1)),
            async |_| {
                assert!(!attempted.replace(true), "unexpected retry");
                Err(io::ErrorKind::ConnectionAborted.into())
            },
        );
        tokio::pin!(server);
        assert!(futures::poll!(&mut server).is_pending());
        assert!(attempted.get());
        stop.send(()).unwrap();
        let outcome = tokio::time::timeout(ACCEPT_ERROR_BACKOFF / 2, server)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(outcome, ShutdownOutcome::Drained);
    }

    async fn exchange(request: &[u8]) -> Vec<u8> {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let (stop, stopped) = tokio::sync::oneshot::channel();
        let server = tokio::spawn(serve_with_shutdown(
            listener,
            Router::new().route(
                "/",
                axum::routing::get(|| async {
                    tokio::time::sleep(Duration::from_secs(20)).await;
                    "finished"
                }),
            ),
            Duration::from_secs(1),
            async move {
                stopped.await.unwrap();
            },
        ));
        let mut client = tokio::net::TcpStream::connect(address).await.unwrap();
        client.write_all(request).await.unwrap();
        let mut response = Vec::new();
        tokio::time::timeout(Duration::from_secs(25), client.read_to_end(&mut response))
            .await
            .unwrap()
            .unwrap();
        stop.send(()).unwrap();
        assert_eq!(server.await.unwrap().unwrap(), ShutdownOutcome::Drained);
        response
    }

    #[tokio::test(start_paused = true)]
    async fn first_request_timeout_includes_protocol_detection() {
        assert!(exchange(b"").await.is_empty());
        assert!(exchange(b"P").await.is_empty());
    }

    #[tokio::test(start_paused = true)]
    async fn incomplete_http1_headers_time_out() {
        let response = exchange(b"GET / HTTP/1.1\r\nHost: localhost\r\n").await;
        assert!(response.is_empty() || response.starts_with(b"HTTP/1.1 408"));
    }

    #[tokio::test(start_paused = true)]
    async fn header_deadline_does_not_cancel_a_slow_response() {
        let response =
            exchange(b"GET / HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n").await;
        assert!(response.starts_with(b"HTTP/1.1 200"));
        assert!(response.ends_with(b"finished"));
    }
}
