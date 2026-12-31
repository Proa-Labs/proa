// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

//! Chunk timeline trace for streaming SSR.
//!
//! This focuses on an eBay-like marketplace PDP where several page sections
//! resolve at different times. It compares:
//! - buffered async SSR (`RouteResponse::ssr_async`)
//! - out-of-order and in-order SSR, including in-order with and without preloads
//!
//! Run with:
//! `cargo run -p proa_bench --release --bin stream_trace -- --iterations 25`

use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;
use std::time::Instant;

use axum::{
    body::Body,
    http::{Request, StatusCode},
    routing::get,
};
use base64::{engine::general_purpose::STANDARD, Engine as _};
use http_body_util::BodyExt as _;
use proa_bench::streaming_marketplace::{
    marketplace_loader, marketplace_preload_keys, MarketplaceBufferedPage, MarketplacePanelSpec,
    MarketplaceStreamPage, MARKETPLACE_PANEL_SPECS, MARKETPLACE_SHELL_MARKER,
};
use proa_framework_axum::{router_from_spec, Route, RouteContextLayer, RouteResponse};
use serde_json::json;
use tower::ServiceExt;

const DEFAULT_ITERATIONS: usize = 20;
const DEFAULT_WARMUP: usize = 3;

#[derive(Clone, Copy, Debug)]
enum Mode {
    Buffered,
    OutOfOrder,
    InOrder,
    InOrderWithoutPreloads,
}

#[derive(Debug, Clone)]
struct TraceIteration {
    response_ready_ms: f64,
    first_chunk_ms: f64,
    complete_ms: f64,
    shell_visible_ms: Option<f64>,
    fallback_visible_ms: BTreeMap<String, f64>,
    ready_visible_ms: BTreeMap<String, f64>,
}

#[derive(Debug, Clone)]
struct StatSummary {
    avg_ms: f64,
    p50_ms: f64,
    p95_ms: f64,
    min_ms: f64,
    max_ms: f64,
}

#[tokio::main(flavor = "multi_thread")]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let iterations = parse_iterations(std::env::args().skip(1));

    let routes = vec![
        Route::endpoint(
            "/buffered",
            get(|| async {
                RouteResponse::ssr_async_with_loader_dyn(
                    MarketplaceBufferedPage,
                    marketplace_loader(1),
                )
            }),
        ),
        Route::endpoint(
            "/streamed",
            get(|| async {
                RouteResponse::ssr_stream_with_loader_dyn(
                    MarketplaceStreamPage,
                    marketplace_loader(1),
                )
            }),
        ),
        Route::endpoint(
            "/streamed-in-order-no-preloads",
            get(|| async {
                RouteResponse::ssr_stream_with_loader_dyn(
                    MarketplaceStreamPage,
                    marketplace_loader(1),
                )
                .with_render_mode(proa_core::RenderMode::ChunkedInOrder)
            }),
        ),
        Route::endpoint(
            "/streamed-in-order",
            get(|| async {
                RouteResponse::ssr_stream_with_loader_dyn(
                    MarketplaceStreamPage,
                    marketplace_loader(1),
                )
                .with_preload_keys(marketplace_preload_keys())
                .with_render_mode(proa_core::RenderMode::ChunkedInOrder)
            }),
        ),
    ];

    let (router, computed_metadata) = router_from_spec(routes);
    let app = router.layer(RouteContextLayer::new(computed_metadata));

    println!("Streaming trace: marketplace PDP");
    println!("Warmup iterations: {}", DEFAULT_WARMUP);
    println!("Measured iterations: {}", iterations);
    println!();

    warmup(&app).await?;

    let buffered = run_mode(&app, Mode::Buffered, iterations).await?;
    let out_of_order = run_mode(&app, Mode::OutOfOrder, iterations).await?;
    let in_order = run_mode(&app, Mode::InOrder, iterations).await?;
    let automatic = run_mode(&app, Mode::InOrderWithoutPreloads, iterations).await?;

    print_summary("Buffered async SSR", &buffered);
    println!();
    print_summary("Out-of-order streamed SSR", &out_of_order);
    println!();
    print_summary("In-order streamed SSR (explicit preloads)", &in_order);
    println!();
    print_summary("In-order streamed SSR (no preloads)", &automatic);
    println!();
    print_comparison(&buffered, &out_of_order, &automatic);

    let results_path = PathBuf::from("proa_bench/results/proa-stream-marketplace.json");
    let payload = json!({
        "scenario": "marketplace_pdp_stream_trace",
        "warmup_iterations": DEFAULT_WARMUP,
        "iterations": iterations,
        "panels": MARKETPLACE_PANEL_SPECS.iter().map(panel_json).collect::<Vec<_>>(),
        "buffered": summary_json(&buffered),
        "out_of_order": summary_json(&out_of_order),
        "in_order": summary_json(&in_order),
        "in_order_without_preloads": summary_json(&automatic),
    });
    fs::write(&results_path, serde_json::to_vec_pretty(&payload)?)?;
    println!("Results written to {}", results_path.display());

    Ok(())
}

async fn warmup(app: &axum::Router) -> Result<(), Box<dyn std::error::Error>> {
    for _ in 0..DEFAULT_WARMUP {
        let _ = trace_iteration(app.clone(), Mode::Buffered).await?;
        let _ = trace_iteration(app.clone(), Mode::OutOfOrder).await?;
        let _ = trace_iteration(app.clone(), Mode::InOrder).await?;
        let _ = trace_iteration(app.clone(), Mode::InOrderWithoutPreloads).await?;
    }
    Ok(())
}

async fn run_mode(
    app: &axum::Router,
    mode: Mode,
    iterations: usize,
) -> Result<Vec<TraceIteration>, Box<dyn std::error::Error>> {
    let mut traces = Vec::with_capacity(iterations);
    for _ in 0..iterations {
        traces.push(trace_iteration(app.clone(), mode).await?);
    }
    Ok(traces)
}

async fn trace_iteration(
    app: axum::Router,
    mode: Mode,
) -> Result<TraceIteration, Box<dyn std::error::Error>> {
    let uri = match mode {
        Mode::Buffered => "/buffered",
        Mode::OutOfOrder => "/streamed",
        Mode::InOrder => "/streamed-in-order",
        Mode::InOrderWithoutPreloads => "/streamed-in-order-no-preloads",
    };

    let start = Instant::now();
    let response = app
        .oneshot(Request::builder().uri(uri).body(Body::empty())?)
        .await?;
    if response.status() != StatusCode::OK {
        return Err(format!("expected 200 OK, got {}", response.status()).into());
    }
    let response_ready_ms = elapsed_ms(start);

    let mut body = response.into_body();
    let mut frames = Vec::new();
    while let Some(frame) = body.frame().await {
        if let Ok(data) = frame?.into_data() {
            frames.push((elapsed_ms(start), data));
        }
    }
    let complete_ms = elapsed_ms(start);

    // Keep assembly, decoding and marker checks outside the HTTP body timer.
    // These timestamps describe arrival, not when a browser paints a swap.
    let first_chunk_ms = frames.first().ok_or("empty marketplace response")?.0;
    let mut buffer = Vec::new();
    let mut arrivals = Vec::new();
    for (ms, data) in frames {
        buffer.extend_from_slice(&data);
        arrivals.push((buffer.len(), ms));
    }
    let html = std::str::from_utf8(&buffer)?;
    let arrival = |end| arrivals[arrivals.partition_point(|&(offset, _)| offset < end)].1;
    let seen = |marker: &str| html.find(marker).map(|start| arrival(start + marker.len()));
    let shell_visible_ms = seen(MARKETPLACE_SHELL_MARKER);
    let mut fallback_visible_ms = BTreeMap::new();
    let mut ready_visible_ms = BTreeMap::new();
    for panel in MARKETPLACE_PANEL_SPECS {
        if let Some(ms) = seen(&format!(r#"data-panel-fallback="{}""#, panel.key)) {
            fallback_visible_ms.insert(panel.key.to_owned(), ms);
        }
        if let Some(ms) = seen(&format!(r#"data-panel-ready="{}""#, panel.key)) {
            ready_visible_ms.insert(panel.key.to_owned(), ms);
        }
    }

    // Swap payloads are encoded, so searching the raw body for a panel's
    // ready marker would otherwise report missing data as zero milliseconds.
    const OPEN: &str = r#" data-proa-encoding="base64-v1">"#;
    const CLOSE: &str = "</template>";
    for (offset, _) in html.match_indices(OPEN) {
        let start = offset + OPEN.len();
        let (payload, _) = html[start..]
            .split_once(CLOSE)
            .ok_or("incomplete swap template")?;
        let ms = arrival(start + payload.len() + CLOSE.len());
        let decoded = String::from_utf8(STANDARD.decode(payload)?)?;
        for panel in MARKETPLACE_PANEL_SPECS {
            if decoded.contains(&format!(r#"data-panel-ready="{}""#, panel.key)) {
                ready_visible_ms.entry(panel.key.to_owned()).or_insert(ms);
            }
        }
    }
    if shell_visible_ms.is_none() || ready_visible_ms.len() != MARKETPLACE_PANEL_SPECS.len() {
        return Err("marketplace response is missing its shell or a panel".into());
    }
    if matches!(mode, Mode::InOrder | Mode::InOrderWithoutPreloads)
        && (!fallback_visible_ms.is_empty() || html.contains(OPEN))
    {
        return Err("in-order stream must deliver all panels inline without fallbacks".into());
    }

    Ok(TraceIteration {
        response_ready_ms,
        first_chunk_ms,
        complete_ms,
        shell_visible_ms,
        fallback_visible_ms,
        ready_visible_ms,
    })
}

fn print_summary(label: &str, traces: &[TraceIteration]) {
    println!("{label}");
    println!(
        "  response ready: {}",
        fmt_stat(&summarize(traces.iter().map(|t| t.response_ready_ms)))
    );
    println!(
        "  first chunk:    {}",
        fmt_stat(&summarize(traces.iter().map(|t| t.first_chunk_ms)))
    );
    println!(
        "  complete:       {}",
        fmt_stat(&summarize(traces.iter().map(|t| t.complete_ms)))
    );

    if traces.iter().any(|t| t.shell_visible_ms.is_some()) {
        println!(
            "  shell visible:  {}",
            fmt_stat(&summarize(traces.iter().filter_map(|t| t.shell_visible_ms)))
        );
    }

    if traces.iter().any(|t| !t.fallback_visible_ms.is_empty()) {
        println!("  panel fallbacks:");
        for panel in MARKETPLACE_PANEL_SPECS {
            let values = traces
                .iter()
                .filter_map(|trace| trace.fallback_visible_ms.get(panel.key).copied());
            let stat = summarize(values);
            println!("    {:<12} {}", panel.key, fmt_stat(&stat));
        }
    }

    println!("  panel ready:");
    for panel in MARKETPLACE_PANEL_SPECS {
        let values = traces
            .iter()
            .filter_map(|trace| trace.ready_visible_ms.get(panel.key).copied());
        let stat = summarize(values);
        println!("    {:<12} {}", panel.key, fmt_stat(&stat));
    }
}

fn print_comparison(
    buffered: &[TraceIteration],
    out_of_order: &[TraceIteration],
    in_order: &[TraceIteration],
) {
    let buffered_complete = summarize(buffered.iter().map(|t| t.complete_ms));
    let out_of_order_shell = summarize(out_of_order.iter().filter_map(|t| t.shell_visible_ms));
    let out_of_order_complete = summarize(out_of_order.iter().map(|t| t.complete_ms));
    let in_order_shell = summarize(in_order.iter().filter_map(|t| t.shell_visible_ms));
    let in_order_complete = summarize(in_order.iter().map(|t| t.complete_ms));

    println!("Marketplace takeaways");
    println!(
        "  out-of-order shell lead vs buffered complete: {:.2} ms",
        buffered_complete.avg_ms - out_of_order_shell.avg_ms
    );
    println!(
        "  in-order (no preloads) shell lead vs buffered complete: {:.2} ms",
        buffered_complete.avg_ms - in_order_shell.avg_ms
    );
    println!(
        "  out-of-order complete overhead vs buffered complete: {:.2} ms",
        out_of_order_complete.avg_ms - buffered_complete.avg_ms
    );
    println!(
        "  in-order (no preloads) complete overhead vs buffered complete: {:.2} ms",
        in_order_complete.avg_ms - buffered_complete.avg_ms
    );
    for panel in MARKETPLACE_PANEL_SPECS {
        let out_of_order_ready = summarize(
            out_of_order
                .iter()
                .filter_map(|trace| trace.ready_visible_ms.get(panel.key).copied()),
        );
        let in_order_ready = summarize(
            in_order
                .iter()
                .filter_map(|trace| trace.ready_visible_ms.get(panel.key).copied()),
        );
        println!(
            "  {:<12} reveal lead vs buffered complete: {:.2} ms (out-of-order) / {:.2} ms (in-order, no preloads)",
            panel.key,
            buffered_complete.avg_ms - out_of_order_ready.avg_ms,
            buffered_complete.avg_ms - in_order_ready.avg_ms
        );
    }
}

fn summary_json(traces: &[TraceIteration]) -> serde_json::Value {
    let fallback = MARKETPLACE_PANEL_SPECS
        .iter()
        .filter(|panel| {
            traces
                .iter()
                .any(|t| t.fallback_visible_ms.contains_key(panel.key))
        })
        .map(|panel| {
            (
                panel.key.to_string(),
                stat_json(&summarize(traces.iter().filter_map(|trace| {
                    trace.fallback_visible_ms.get(panel.key).copied()
                }))),
            )
        })
        .collect::<serde_json::Map<_, _>>();

    let ready = MARKETPLACE_PANEL_SPECS
        .iter()
        .map(|panel| {
            (
                panel.key.to_string(),
                stat_json(&summarize(traces.iter().filter_map(|trace| {
                    trace.ready_visible_ms.get(panel.key).copied()
                }))),
            )
        })
        .collect::<serde_json::Map<_, _>>();

    json!({
        "response_ready_ms": stat_json(&summarize(traces.iter().map(|t| t.response_ready_ms))),
        "first_chunk_ms": stat_json(&summarize(traces.iter().map(|t| t.first_chunk_ms))),
        "complete_ms": stat_json(&summarize(traces.iter().map(|t| t.complete_ms))),
        "shell_visible_ms": stat_json(&summarize(traces.iter().filter_map(|t| t.shell_visible_ms))),
        "fallback_visible_ms": fallback,
        "ready_visible_ms": ready,
        "samples": traces.iter().map(|trace| json!({
            "response_ready_ms": trace.response_ready_ms,
            "first_chunk_ms": trace.first_chunk_ms,
            "complete_ms": trace.complete_ms,
            "shell_visible_ms": trace.shell_visible_ms,
            "fallback_visible_ms": trace.fallback_visible_ms,
            "ready_visible_ms": trace.ready_visible_ms,
        })).collect::<Vec<_>>(),
    })
}

fn panel_json(panel: &MarketplacePanelSpec) -> serde_json::Value {
    json!({
        "key": panel.key,
        "title": panel.title,
        "delay_ms": panel.delay_ms,
        "fallback_label": panel.fallback_label,
    })
}

fn stat_json(stat: &StatSummary) -> serde_json::Value {
    json!({
        "avg_ms": stat.avg_ms,
        "p50_ms": stat.p50_ms,
        "p95_ms": stat.p95_ms,
        "min_ms": stat.min_ms,
        "max_ms": stat.max_ms,
    })
}

fn summarize(values: impl IntoIterator<Item = f64>) -> StatSummary {
    let mut values: Vec<f64> = values.into_iter().collect();
    if values.is_empty() {
        return StatSummary {
            avg_ms: 0.0,
            p50_ms: 0.0,
            p95_ms: 0.0,
            min_ms: 0.0,
            max_ms: 0.0,
        };
    }

    values.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let len = values.len();
    let avg_ms = values.iter().sum::<f64>() / len as f64;

    StatSummary {
        avg_ms,
        p50_ms: percentile(&values, 0.50),
        p95_ms: percentile(&values, 0.95),
        min_ms: values[0],
        max_ms: values[len - 1],
    }
}

fn percentile(sorted_values: &[f64], percentile: f64) -> f64 {
    let idx = ((sorted_values.len() - 1) as f64 * percentile).round() as usize;
    sorted_values[idx]
}

fn fmt_stat(stat: &StatSummary) -> String {
    format!(
        "avg {:.2} ms | p50 {:.2} | p95 {:.2} | min {:.2} | max {:.2}",
        stat.avg_ms, stat.p50_ms, stat.p95_ms, stat.min_ms, stat.max_ms
    )
}

fn elapsed_ms(start: Instant) -> f64 {
    start.elapsed().as_secs_f64() * 1000.0
}

fn parse_iterations(args: impl Iterator<Item = String>) -> usize {
    let args: Vec<String> = args.collect();
    args.windows(2)
        .find_map(|window| {
            if window[0] == "--iterations" {
                window[1].parse::<usize>().ok()
            } else {
                None
            }
        })
        .unwrap_or(DEFAULT_ITERATIONS)
}
