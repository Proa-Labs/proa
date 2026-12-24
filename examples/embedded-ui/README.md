# Embed an interactive page in a plain Cargo application

The [UI program](src/main.rs) renders a counter and exports the page and its
linked RSJS modules and [stylesheet](public/styles.css). The
[host](host/src/main.rs) is a separate Cargo project. It uses `include_dir`
to embed the files, Serde to read the manifest, and Axum and Tokio to serve
the page. The host release job needs neither Proa nor the UI source.

## Try it

From the Proa workspace root, make a fresh copy of the host and export the
page into it.

```sh
demo=$(mktemp -d)
cp -R examples/embedded-ui/host "$demo/host"
cp rust-toolchain.toml "$demo/host/"
cargo proa run --locked --root examples/embedded-ui \
  -p proa_embedded_ui --bin proa_embedded_ui -- "$demo/host/ui"
```

Build the host with ordinary Cargo. Move the exported files away before
launching to check that the executable contains everything it needs.

```sh
(
  cd "$demo/host"
  cargo build --locked --release
  mv ui ../export
  ./target/release/counter-host
)
```

Open [the counter](http://127.0.0.1:5563/). Select **Add one** twice to go
from 41 to 43. Reload to start again at 41. Stop the host with Ctrl-C.

To exercise the complete build and browser test in Chromium, run the
following from the workspace root. The test starts its own host on a free
port, verifies the stylesheet and counter, and shuts down the host.

```sh
pnpm install --frozen-lockfile
pnpm exec playwright install chromium
cargo build --locked -p proa-cli --bin proa
scripts/check_embedded_ui.sh
```

## Use it in your own build

Enable the `axum` feature of `proa` in the UI program. Keep the island
implementations and their dependencies in that program. Call
`proa::axum::RouteResponse::ssr(document).export_embedded_ui(output)?`
from a synchronous `main` and run it with `cargo proa run`. Choose a fresh
output directory each time. Pass the whole directory to the host build as
one artifact.

| Exported file | Host behavior |
| --- | --- |
| `index.html` | Serve at `/` as UTF-8 HTML. The rendered state and module URLs are already in the page. |
| `_proa/immutable/` | Serve the content-hashed modules and public files at their published URLs. Keep their bytes intact for imports and integrity checks. |
| `_proa/mutable/` | Serve files that retain their names with revalidation. This directory exists only when needed. |
| `manifest.json` | Use the `routes` map to serve the export. Each URL path maps to a relative file `path`, `content_type`, and `cache_control`. The `files` and `source` fields describe the linked JavaScript modules. |

The host can use any HTTP server. Match the request path without the
query string. The example serves only the page and the listed routes,
including root aliases such as `/favicon.ico`. The manifest stays private.

Put CSS, images, and other public files in the UI program's `public/`
directory. Link them as usual with `cx.url("public/styles.css")`. The exporter
copies the full published catalog, including references rewritten inside
stylesheets. URLs use the host's origin even when the exporting process sets
`PROA_ASSET_PREFIX`. A UI change requires a fresh export and host build.

Rendering happens once during export. Everyone receives the same initial
HTML and hydration data, so keep personal data and secrets out of the page.
For live data, implement the endpoints used by the page's queries or
mutations in the host. Per-request server rendering of RSJS components
still requires a linked server build.
