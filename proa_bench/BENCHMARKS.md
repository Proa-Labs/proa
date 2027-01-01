# Proa internal performance benchmarks

This crate contains Proa-only regression guards and diagnostic fixtures that
should evolve with the framework implementation. Cross-framework and
cross-language comparisons, parity gates, external adapters, and historical
results live in
[`Proa-Labs/framework-benchmarks`](https://github.com/Proa-Labs/framework-benchmarks).

Keeping that boundary prevents ordinary Proa workspace Clippy and test jobs
from compiling Leptos, Dioxus, Yew, Sailfish, Askama, Topcoat, and the
non-Rust comparison toolchains.

## Durable render gate

`render_memcpy_floor` compares a complete Proa render with a cache-hot memcpy
of the exact same bytes:

```bash
cargo bench --locked -p proa_bench --bench render_memcpy_floor
```

The Criterion identifiers remain stable for the performance-report policy:

- `render_memcpy_floor/proa_html_safetext_stack`
- `render_memcpy_floor/memcpy_page_floor`

Set `PROA_PERF_FIXTURE_OUTPUT` to retain the rendered bytes outside the timed
loop. The benchmark asserts byte identity before measuring either row.

## Component façade guard

`component_facade` compares `#[derive(ProaComponent)]` with an equivalent
authored `WebRenderSync` component:

```bash
cargo bench --locked -p proa_bench --bench component_facade
```

All rows render the same concrete child and byte-identical HTML into a reused
stack `WriteCursor`. Its preflight rejects output drift, render-path heap
allocation, loss of static dispatch, or component layout drift. Treat those
contracts—not a workstation-local point estimate—as the durable evidence.

## Framework request dispatch

```bash
cargo bench --locked -p proa_bench --bench context_parts_page -- '^framework_request/'
```

The `framework_request` group measures a dynamic route through `FrameworkBuilder`
with a plain 204 handler, synchronous SSR, and synchronous SSR with strict CSP.
The `ssr_strict_csp_resolved` row also calls `with_state(())` before timing to
model the handler setup that `axum::serve` performs once per connection.
Each iteration times `runtime.block_on(app.clone().oneshot(request))` through
response construction. Request setup, body collection and response drop stay
outside the timer. The preflight checks the status and CSP header, compares
each SSR body with a direct render, and reports allocation calls and requested
bytes for one warmed dispatch on the current thread.

## Streaming and buffer regressions

The remaining Criterion targets isolate implementation behavior within Proa:

```bash
cargo bench --locked -p proa_bench --bench streaming_buffer_comparison
cargo bench --locked -p proa_bench --bench streaming_pure_render
cargo bench --locked -p proa_bench --bench suspense_boundary_scaling
cargo bench --locked -p proa_bench --bench in_order_streaming_pages
cargo bench --locked -p proa_bench --bench context_parts_page
```

Other focused targets cover closure overhead, sync-path coverage, authored
component structure, legacy button paths, and complex control flow. Run a
target on a quiet host and retain the complete Criterion output whenever a
performance claim depends on it.

For an HTTP-body chunk timeline rather than a Criterion microbenchmark:

```bash
cargo run --locked --release -p proa_bench --bin stream_trace -- --iterations 25
```

The trace compares buffered, out-of-order, and two in-order responses for
the same six panels. `in_order` keeps the existing explicit key list.
`in_order_without_preloads` lets each `Suspense` child discover its own key.
Complete time runs from constructing the in-process HTTP request through
draining the body, including the simulated waits and recording arrival
times. Marker checks and swap decoding run after the timer. A panel time
measures arrival of its marker or encoded template, before browser paint.
The ignored `proa_bench/results/` directory holds summary statistics and
individual samples.

## Suspense adapter architecture benchmark

`suspense_adapter_bench` measures the real Axum adapter from router dispatch
through complete body collection. It records response-ready, first-byte, and
completion latency for buffered rendering and 0, 1, 8, 32, and 128 immediate
out-of-order boundaries at multiple runtime worker and concurrency counts:

```bash
cargo run --locked --release -p proa_bench --bin suspense_adapter_bench -- \
  --iterations 10000 \
  --warmup 250 \
  --repeats 3 \
  --workers 1,4 \
  --concurrency 1,32,128
```

Ordinary runs write ignored JSON under `proa_bench/results/`. Attach
commit-specific results to the pull request or release so comparisons
remain reviewable without adding historical dumps to the source tree.
