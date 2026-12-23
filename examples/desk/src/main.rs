// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

use proa::{
    axum::{serve, FrameworkBuilder, DEFAULT_GRACEFUL_SHUTDOWN_TIMEOUT},
    HeadConfig,
};
use proa_desk::app::{routes, Site};
use tokio::net::TcpListener;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let head = HeadConfig::default().with_defaults(|head| {
        head.title_template("%s | Desk")?;
        head.description("Manage your workspace and plan.")
    })?;
    let app = FrameworkBuilder::new()
        .with_head(head)
        .with_dynamic_routes(routes(Site::demo()))
        .try_build()?;

    let listener = TcpListener::bind("127.0.0.1:3000").await?;
    println!("http://{}", listener.local_addr()?);
    serve(listener, app, DEFAULT_GRACEFUL_SHUTDOWN_TIMEOUT).await?;
    Ok(())
}
