// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

use std::time::Duration;

use axum::{body::Body, routing::get, Router};
use http::{header, Request, StatusCode};
use http_body_util::BodyExt as _;
use hyper::client::conn::{http1, http2};
use hyper_util::rt::{TokioExecutor, TokioIo};
use proa_framework_axum::{serve_with_shutdown, ShutdownOutcome};
use tokio::{
    net::{TcpListener, TcpStream},
    sync::oneshot,
};

#[tokio::test]
async fn serve_accepts_http1_and_http2_on_the_same_listener() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let app = Router::new().route("/ping", get(|| async { "ok" }));
    let (shutdown, signal) = oneshot::channel();
    let server = tokio::spawn(serve_with_shutdown(
        listener,
        app,
        Duration::from_secs(5),
        async move {
            let _ = signal.await;
        },
    ));

    tokio::time::timeout(Duration::from_secs(5), async {
        let uri = format!("http://{address}/ping");
        let io = TokioIo::new(TcpStream::connect(address).await.unwrap());
        let (mut client, connection) = http1::handshake(io).await.unwrap();
        let http1_driver = tokio::spawn(connection);
        let request = Request::get("/ping")
            .header(header::HOST, address.to_string())
            .body(Body::empty())
            .unwrap();
        let response = client.send_request(request).await.unwrap();
        assert_eq!(response.version(), http::Version::HTTP_11);
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response.into_body().collect().await.unwrap().to_bytes(),
            "ok"
        );

        let io = TokioIo::new(TcpStream::connect(address).await.unwrap());
        let (mut client, connection) = http2::handshake(TokioExecutor::new(), io).await.unwrap();
        let http2_driver = tokio::spawn(connection);
        let request = Request::get(uri).body(Body::empty()).unwrap();
        let response = client.send_request(request).await.unwrap();
        assert_eq!(response.version(), http::Version::HTTP_2);
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response.into_body().collect().await.unwrap().to_bytes(),
            "ok"
        );

        shutdown.send(()).unwrap();
        assert_eq!(server.await.unwrap().unwrap(), ShutdownOutcome::Drained);
        http1_driver.await.unwrap().unwrap();
        http2_driver.await.unwrap().unwrap();
    })
    .await
    .expect("both protocols should respond and drain");
}
