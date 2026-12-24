# Embed an interactive page in a plain Cargo application

The [UI program](src/main.rs) renders a counter and exports the page and its
linked RSJS modules. The [host](host/src/main.rs) is a separate Cargo project.
Its only dependencies are Axum, Tokio, and `include_dir`. You can hand the UI
directory to a release job that has neither Proa nor the UI source installed.

## Try it

From the Proa workspace root, make a fresh copy of the host and export the
page into it.

```sh
demo=$(mktemp -d)
cp -R examples/embedded-ui/host "$demo/host"
cargo proa run --locked --root examples/embedded-ui \
  -p proa_embedded_ui --bin proa_embedded_ui -- "$demo/host/ui"
```

Build the host with ordinary Cargo. Move the exported files away before
launching to check that the executable contains everything it needs.

```sh
(
  cd "$demo/host"
  cargo build --release
  mv ui ../export
  ./target/release/counter-host
)
```

Open [the counter](http://127.0.0.1:5563/). Select **Add one** twice to go
from 41 to 43. Reload to start again at 41. Stop the host with Ctrl-C.

To exercise this in Chromium, leave the host running and run the following
from the workspace root in a second terminal.

```sh
pnpm install --frozen-lockfile
pnpm exec playwright install chromium
node scripts/embedded-ui-smoke.mjs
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
| `_proa/immutable/rsjs/**/*.js` | Serve each file at its root-relative path as JavaScript. Use the request path without the query string. Keep the directory structure and bytes intact for imports and integrity checks. |
| `manifest.json` | Optional input for a host that registers individual routes. Each entry in `files` pairs the canonical module name with its published relative path. `source` identifies the linked JavaScript sources. |

The host can use any HTTP server. This example embeds the export with
`include_dir!` and serves only the page and module routes. The manifest stays
private. A change to the UI requires a fresh export and host build.

Rendering happens once during export. Everyone receives the same initial
HTML and hydration data, so keep personal data and secrets out of the page.
For live data, implement the endpoints used by the page's queries or
mutations in the host. Supply any application CSS, images, and other public
files separately. Per-request server rendering of RSJS components still
requires a linked server build.
