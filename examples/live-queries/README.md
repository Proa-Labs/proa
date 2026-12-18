# Live cart

Open the cart in two tabs. Both show the same item count in the header and
beside the checkout controls. Adding an item in either tab updates all four
counts.

From the workspace root, run

```sh
cargo proa run --locked --root examples/live-queries -p proa_live_queries --bin proa_live_queries
```

Visit [the cart](http://127.0.0.1:5562/) in both tabs. Open the Network panel
in the second tab and filter for `/api/`.

| Action in the first tab | What to look for in the second tab |
| --- | --- |
| **Add and refetch** | An `invalidate` event followed by one GET for both counters |
| **Add and push** | A `set` event that replaces the count with no extra GET |
| **Print receipt** | Only the first tab receives text and progress on its POST |
| **Cancel** | Only the first tab stops reading the receipt |

[Count](src/count.rs) subscribes to the cart summary.
[Actions](src/page.rs) declares the three mutations.
[The Axum handlers](src/main.rs) read the cart, publish changes and stream the receipt.

Each browser session gets a private cart. This loopback demo stores up to
1,024 carts in memory until the process exits. In an application, use your
session extractor on every route and derive the event scope from the
authenticated user. Every subscriber in a scope receives every event in it.
See the [guide](../../proa_marketing/src/docs/rsjs/live-queries.mdx) for
revision ordering and multi-server deployments.

## Browser test

With the app running and Playwright Chromium installed, run the following
from the repository root.

```sh
pnpm install --frozen-lockfile
pnpm exec playwright install chromium
node scripts/live-queries-smoke.mjs
```

The test uses a local proxy to interrupt the connections and commits a write
before the tabs reconnect. It checks recovery, session isolation, request
counts, cancellation and cleanup on navigation.
