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

Start with [the workspace router](src/app/workspace/mod.rs). The layout and
Billing both ask for the [account](src/app/site.rs), and share one lookup.
