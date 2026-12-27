# Desk

Pages, a shared layout and Markdown on an ordinary Axum router.

```sh
cargo run -p proa_desk
```

| URL | What it shows |
| --- | --- |
| [/](http://127.0.0.1:3000/) | A Page with no layout |
| [/w/acme](http://127.0.0.1:3000/w/acme) | A Page inside the Workspace layout |
| [/w/acme/billing](http://127.0.0.1:3000/w/acme/billing) | A Page built from the request |
| [/w/acme/billing.md](http://127.0.0.1:3000/w/acme/billing.md) | The same Page as Markdown |
| [/w/missing](http://127.0.0.1:3000/w/missing) | The layout refuses an unknown account |

Start with [the workspace router](src/app/workspace/mod.rs).

```rust
Router::new()
    .page_html("/", Overview::default())
    .page("/billing", Billing::new)
    .layout(Workspace::new)
```

The layout and Billing both ask for the [account](src/app/site.rs) and share
one lookup. Their constructors take only request data and the layout child,
so an optional CSS class stays a presentation choice.

Open [/w/acme](http://127.0.0.1:3000/w/acme), select Billing, then go Back.
In a browser with Navigation API support, the workspace sidebar stays mounted
through both visits. The [overview](src/app/workspace/overview.rs) uses an
ordinary anchor. `FrameworkBuilder` installs the navigation module for the
layout, and the server checks access to the workspace on each request.

The [Page router guide](../../proa_marketing/src/docs/framework/page-router.mdx)
walks through a smaller app. The [Proa site](../../proa_marketing/src/app/mod.rs)
uses the same registration methods for its blog, documentation and marketing Pages.
