// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

mod app;
pub(crate) mod origin;
mod ui;

use base16ct::HexDisplay;
use std::collections::BTreeMap;

use anyhow::{Context, Result};
use serde_json::{json, Map};
use sha2::{Digest, Sha256};

use crate::capabilities::{
    CapabilitySelection, DatabaseChoice, DeployChoice, StarterChoice, StylingChoice, UiChoice,
};
use crate::scaffold::rust_string_literal;

use super::plan::SitePlan;

const CLI_DISTRIBUTION_VERSION: &str = match option_env!("PROA_CLI_DISTRIBUTION_VERSION") {
    Some(version) => version,
    None => env!("CARGO_PKG_VERSION"),
};

// A CLI built from this checkout can still generate a site targeting the
// published 0.4.7. Stop emitting the fallback as soon as release-plz raises
// the scaffold's minimum. Rust prefers the inherent method on newer installs.
fn router_source(mut source: String, proa: &str) -> String {
    if proa == "0.4.7" {
        source.push_str(
            r#"
// Remove this fallback once your minimum Proa version is newer than 0.4.7.
#[allow(dead_code)]
trait RoutesCompat {
    fn with_routes(self, routes: Router) -> Self;
}

impl RoutesCompat for FrameworkBuilder {
    fn with_routes(self, routes: Router) -> Self {
        FrameworkBuilder::with_dynamic_routes(self, routes)
    }
}
"#,
        );
    }
    source
}

pub fn populate(
    plan: &mut SitePlan,
    package: &str,
    title: &str,
    selection: CapabilitySelection,
    vscode: bool,
    agents_md: bool,
) -> Result<()> {
    if selection.template == crate::capabilities::SiteTemplate::Origin {
        return origin::populate(plan, package, title, selection, vscode, agents_md);
    }
    let has_database = selection.database == DatabaseChoice::Sqlite;
    let has_ui = selection.ui == UiChoice::Proa;
    let blank = selection.starter == StarterChoice::Blank;
    let mut manifest = cargo_toml(package, has_database);
    let crate_ident = library_ident(package, &mut manifest)?;
    // Test targets import names such as `axum::http::header` that a package
    // name can match, so they name the library from the crate root.
    let library = format!("::{crate_ident}");

    plan.write("Cargo.toml", manifest)?;
    plan.write(
        ".env.example",
        env_example(package, &crate_ident, has_database),
    )?;
    plan.write(".gitignore", gitignore())?;
    plan.write(".gitattributes", "*.sql text eol=lf\n")?;
    plan.write("README.md", readme(package, title, selection, &crate_ident))?;
    if has_database {
        plan.write(
            "build.rs",
            "fn main() {\n    println!(\"cargo:rerun-if-changed=migrations\");\n}\n",
        )?;
    }
    plan.write(
        crate::config::CONFIG_FILE,
        project_config(package, selection)?,
    )?;

    plan.write("src/lib.rs", app::lib_rs(has_database))?;
    plan.write("src/main.rs", app::main_rs(&crate_ident, has_database))?;
    plan.write(
        "src/app/mod.rs",
        router_source(
            app::router_rs(selection.markdown, blank),
            &super::scaffold_version("proa"),
        ),
    )?;
    plan.write("src/app/state.rs", app::app_state(has_database))?;
    plan.write("src/config.rs", app::config_rs(package, has_database))?;
    plan.write("src/error.rs", app::error_rs())?;
    plan.write("src/static_assets.rs", app::static_assets_rs())?;
    plan.write("src/app/document.rs", app::document_rs())?;
    if !blank {
        plan.write("src/app/layout.rs", app::layout_rs())?;
    }
    plan.write(
        "src/app/home.rs",
        app::home_rs(has_database, has_ui, selection.markdown, blank, title),
    )?;
    plan.write("src/endpoints/mod.rs", "pub mod health;\n")?;
    plan.write("src/endpoints/health.rs", app::health_rs(has_database))?;
    plan.write(".github/workflows/ci.yml", github_ci(package))?;
    plan.write("public/favicon.svg", favicon())?;
    plan.write("public/styles.css", css())?;

    if selection.styling == StylingChoice::Tailwind {
        plan.write("styles/input.css", tailwind_input())?;
        plan.write("styles/starter.css", css())?;
    }
    if selection.template == crate::capabilities::SiteTemplate::Docs {
        plan.write(
            "src/docs/index.md",
            "# Introduction\n\nWelcome to your Proa documentation.\n",
        )?;
        plan.write(
            "src/docs/getting-started.md",
            "# Getting started\n\nEdit this collection and run `proa run dev`.\n",
        )?;
    }
    if has_database {
        plan.write("src/db.rs", app::db_rs())?;
        plan.write("src/loader.rs", app::loader_rs())?;
        plan.write("data/.gitkeep", "")?;
        plan.write("migrations/.gitkeep", "")?;
        plan.write("src/components/database_badge.rs", app::database_badge_rs())?;
        plan.write("src/components/database_card.rs", app::database_card_rs())?;
    }

    let mut component_sources = BTreeMap::new();
    if has_ui {
        add_component(
            plan,
            &mut component_sources,
            "badge",
            [
                ("mod.rs", ui::badge_mod_rs()),
                ("badge.rs", ui::badge_rs()),
                ("md.rs", ui::badge_md_rs()),
                ("recipe.rs", ui::badge_recipe_rs()),
            ],
        )?;
        add_component(
            plan,
            &mut component_sources,
            "button",
            [
                ("mod.rs", ui::button_mod_rs()),
                ("button.rs", ui::button_rs()),
                ("md.rs", ui::button_md_rs()),
                ("recipe.rs", ui::button_recipe_rs()),
            ],
        )?;
        add_component(
            plan,
            &mut component_sources,
            "card",
            [
                ("mod.rs", ui::card_mod_rs()),
                ("card.rs", ui::card_rs()),
                ("md.rs", ui::card_md_rs()),
                ("recipe.rs", ui::card_recipe_rs()),
            ],
        )?;
    }
    plan.write(
        "src/components/mod.rs",
        components_mod(has_database, has_ui),
    )?;
    plan.write("proa.lock.json", lock_file(selection, component_sources)?)?;

    if has_database {
        plan.write("tests/database.rs", database_test(&library))?;
        // The blank starter renders no database component to deduplicate.
        if !blank {
            plan.write(
                "tests/dataloader.rs",
                dataloader_test(&library, selection.markdown),
            )?;
        }
    }
    if selection.markdown {
        plan.write(
            "tests/representations.rs",
            representation_test(&library, has_database, selection.starter),
        )?;
    }

    if vscode {
        plan.write(".vscode/extensions.json", vscode_extensions())?;
        plan.write(".vscode/settings.json", vscode_settings())?;
        plan.write(".vscode/tasks.json", vscode_tasks(has_database))?;
    }
    if agents_md {
        plan.write("AGENTS.md", agents())?;
    }
    add_deploy(plan, package, selection.deploy, has_database)?;
    Ok(())
}

fn add_component<const N: usize>(
    plan: &mut SitePlan,
    sources: &mut BTreeMap<String, BTreeMap<String, String>>,
    name: &str,
    files: [(&str, &str); N],
) -> Result<()> {
    let mut hashes = BTreeMap::new();
    for (file, source) in files {
        let path = format!("src/components/{name}/{file}");
        hashes.insert(path.clone(), sha256(source));
        plan.write(path, source)?;
    }
    sources.insert(name.to_string(), hashes);
    Ok(())
}

fn sha256(source: &str) -> String {
    format!(
        "sha256:{:x}",
        HexDisplay(&Sha256::digest(source.as_bytes()))
    )
}

/// Keep the usual Cargo import name unless it would shadow a dependency or Rust crate.
fn library_ident(package: &str, manifest: &mut String) -> Result<String> {
    let name = origin::crate_ident(package);
    let table: toml::Table = toml::from_str(manifest).context("parse scaffold dependencies")?;
    let shadows_dependency = ["dependencies", "build-dependencies", "dev-dependencies"]
        .iter()
        .filter_map(|section| table.get(*section)?.as_table())
        .flat_map(|dependencies| dependencies.keys())
        .any(|dep| dep.replace('-', "_") == name);
    if shadows_dependency
        || ["std", "core", "alloc", "proc_macro", "test"].contains(&name.as_str())
        || syn::parse_str::<syn::Ident>(&name).is_err()
    {
        manifest.push_str("\n[lib]\nname = \"proa_site_app\"\n");
        return Ok("proa_site_app".into());
    }
    Ok(name)
}

fn cargo_toml(package: &str, has_database: bool) -> String {
    let proa = super::scaffold_version("proa");

    let database = if has_database {
        "sqlx = { version = \"0.9.1\", features = [\"runtime-tokio\", \"sqlite\", \"migrate\"] }\n"
    } else {
        ""
    };
    format!(
        r#"[package]
name = "{package}"
version = "0.1.0"
edition = "2021"
rust-version = "1.98"

[dependencies]
proa = {{ version = "{proa}", features = ["axum", "rt-tokio"] }}
anyhow = {{ version = "1" }}
axum = {{ version = "0.8.9" }}
dotenvy = {{ version = "0.15" }}
serde = {{ version = "1", features = ["derive"] }}
{database}thiserror = {{ version = "2" }}
tokio = {{ version = "1", features = ["macros", "rt-multi-thread", "signal"] }}
tower-http = {{ version = "0.7.1", features = ["fs", "trace"] }}
tracing = {{ version = "0.1" }}
tracing-subscriber = {{ version = "0.3", features = ["env-filter"] }}

[dev-dependencies]
http-body-util = {{ version = "0.1" }}
tower = {{ version = "0.5", features = ["util"] }}

[profile.dev.package."*"]
debug = 0

[profile.release]
lto = "thin"
codegen-units = 16
"#
    )
}

fn env_example(package: &str, crate_ident: &str, has_database: bool) -> String {
    let database = if has_database {
        format!("DATABASE_URL=sqlite://data/{package}.db\n")
    } else {
        String::new()
    };
    format!(
        "{database}PROA_HOST=127.0.0.1\nPORT=3000\nRUST_LOG={crate_ident}=debug,tower_http=info\n"
    )
}

fn gitignore() -> &'static str {
    ".env\n/target/\n/data/*.db\n/data/*.db-shm\n/data/*.db-wal\n"
}

fn project_config(package: &str, selection: CapabilitySelection) -> Result<String> {
    use crate::config::{
        ApplicationConfig, BuildConfig, DatabaseConfig, DatabaseDriver, DeployConfig, ProjectConfig,
    };

    let database = (selection.database == DatabaseChoice::Sqlite).then(|| DatabaseConfig {
        driver: DatabaseDriver::Sqlite,
        ..Default::default()
    });
    crate::config::generated_rust_config(&ProjectConfig {
        application: Some(ApplicationConfig {
            binary: package.into(),
        }),
        database,
        deploy: (selection.deploy != crate::capabilities::DeployChoice::None).then(|| {
            DeployConfig {
                provider: selection.deploy.as_str().into(),
                ..Default::default()
            }
        }),
        build: BuildConfig {
            assets: (selection.styling != StylingChoice::Tailwind).then(Vec::new),
            ..Default::default()
        },
        registries: crate::config::RegistriesConfig::public_only(),
        ..Default::default()
    })
}

fn scaffold_metadata(selection: CapabilitySelection) -> serde_json::Value {
    json!({
        "cliVersion": CLI_DISTRIBUTION_VERSION,
        "release": CLI_DISTRIBUTION_VERSION,
        "capabilities": selection.capabilities()
    })
}

fn lock_file(
    selection: CapabilitySelection,
    sources: BTreeMap<String, BTreeMap<String, String>>,
) -> Result<String> {
    let mut components = Map::new();
    for (name, files) in sources {
        let installed_files = files.keys().cloned().collect::<Vec<_>>();
        let aggregate_hash = sha256(
            &files
                .iter()
                .map(|(path, hash)| format!("{path}:{hash}"))
                .collect::<Vec<_>>()
                .join("\n"),
        );
        components.insert(
            format!("@proa/{name}"),
            json!({
                "sourceVersion": env!("CARGO_PKG_VERSION"),
                "version": env!("CARGO_PKG_VERSION"),
                "registry": "@proa",
                "mode": "source",
                "sourceHash": aggregate_hash.clone(),
                "localHashAtInstall": aggregate_hash,
                "installedFiles": installed_files,
                "dependencies": [],
                "rustModules": [],
                "cargoDependencies": [],
                "files": files
            }),
        );
    }
    let value = json!({
        "schemaVersion": 1,
        "scaffold": scaffold_metadata(selection),
        "components": components
    });
    Ok(format!("{}\n", serde_json::to_string_pretty(&value)?))
}

fn components_mod(has_database: bool, has_ui: bool) -> String {
    let mut source = String::new();
    if has_ui {
        source.push_str("pub mod badge;\npub mod button;\npub mod card;\n\npub use badge::Badge;\npub use button::Button;\npub use card::Card;\n");
    }
    if has_database {
        source.push_str("\nmod database_badge;\nmod database_card;\n\npub use database_badge::DatabaseBadge;\npub use database_card::DatabaseCard;\n");
    }
    source
}

fn readme(package: &str, title: &str, selection: CapabilitySelection, crate_ident: &str) -> String {
    format!(
        "# {title}\n\nA production-shaped Proa `{}` site.\n\n```console\ncp .env.example .env\nproa run dev --open\n```\n\nProa dependencies resolve from crates.io. No GitHub credentials or Cargo registry token is required to build the generated project.\n\nThe first dependency-resolving command creates the real `Cargo.lock`; commit it before deployment. Use `proa run build` for a linked release build and `proa start` to run that exported release.\n\nThe HTML page is available at `/`{}. Prefer keyed loading through `cx` when several components may request the same resource, the work should deduplicate, or sections can render independently. Use an extractor for data the page needs before rendering can begin.\n\n## Layout\n\nEdit the home page in `src/app/home.rs`. Register pages and endpoints in `src/app/mod.rs`. Shared navigation belongs in a `.layout` and the HTML shell lives in `src/app/document.rs`. Run `proa generate page about` to add a page at `/about`.\n\nThe site is a library crate. `src/lib.rs` declares the modules, `src/main.rs` starts the process, and the targets under `tests/` import the library as `{crate_ident}`. Declare each new top-level module in `src/lib.rs`, never in `src/main.rs`: once the binary itself contains an RSJS component, `proa test` cannot build the `tests/` targets.\n\n`proa test` runs the binary and every `tests/` target through the linked pipeline. Unit tests written inside `src/` belong to the library; run them with `cargo test --lib`.\n\nPackage: `{package}`.\n",
        selection.template.as_str(),
        if selection.markdown { " and the same typed resource has semantic Markdown at `/index.md`" } else { "" }
    )
}

fn agents() -> &'static str {
    r#"# Proa application instructions

- Use `WebRenderSync<L>` unless a component awaits; then use `WebRender<L>` and `html!`.
- Use `cx.load_typed(...)` for shared reads. `PageState` in `src/app/state.rs` already creates the request scope for sites with a data loader.
- Register pages in `src/app/mod.rs`. Use `.page` for HTML and Markdown or `.page_html` for HTML alone. Keep the `proa:pages` and `proa:endpoints` comments so the generators can add routes.
- Keep `src/app/document.rs` HTML-only. Use `.layout` for shared content inside the body and `render_head` for page metadata. The router supplies the roles. Keep explicit roles for components also rendered outside the router with a managed head.
- Put Markdown on the page with `MdRenderSync` or `MdRender`. Share its data and copy with the HTML view.
- Configure dev/build scripts, asset tasks, and `paths.public` in `proa.config.rs`. Reference managed public files with `cx.url("public/...")` so they resolve to fingerprinted URLs.
- Static classes stay in constants and hot render paths must not allocate.
- Every component root has a stable `data-*` marker.
- The site is a library crate. Declare each new top-level module in `src/lib.rs`; `src/main.rs` only starts the process, and `tests/*.rs` import the library by crate name. Never declare application modules in `src/main.rs`: once the binary itself contains an RSJS component, `proa test` cannot build the `tests/` targets.
- Run `cargo fmt`, `proa fmt --check`, `proa lint --deny warnings`, `proa config validate`, `cargo test --lib`, and `proa test` before merging render changes. `proa test` runs the binary and the `tests/` targets through the linked pipeline. Unit tests written inside `src/` run only under `cargo test --lib`.

## RSJS islands

- Browser behavior is an RSJS island: `#[rsjs(component, client)]` on a real `impl WebRenderSync<L>` or `impl WebRender<L>` block. RSJS is re-exported by `proa`, so `use proa::rsjs::{self, event_handler, rsjs, signal};` needs no extra dependency. Then write `signal(...)` and `event_handler(...)`, or `rsjs::signal(...)` and `rsjs::event_handler(...)`: the analyzer matches those spellings and does not recognize `proa::rsjs::signal(...)` or `proa::rsjs::event_handler(...)`.
- The body is `let` bindings followed by one `html_sync!` or `html!` template with exactly one top-level element. A bare `{expression}` or component at the root, or two sibling elements, is rejected: wrap them in an element. Render an island like any component; inside an async `html!` page, lift a sync island with `{proa::to_async(Island)}`.
- `on_*` handlers and every slot that reads a signal are compiled to browser JavaScript, so they accept only a subset of Rust: literals, `signal.get()`, `signal.is_non_empty()` on a `Signal<String>`, `.set(...)`, `.update(|v| ...)`, binary operators and `!`, value `if`/`else`, `text!("...", ...)`, the string methods `.is_empty()`, `.to_lowercase()`, `.to_uppercase()`, `.trim()`, `.contains(...)`, `.starts_with(...)`, `.ends_with(...)`, and calls to functions marked `#[rsjs::client]`.
- Outside that subset: `format!` (use `text!`), `match` (use `if`/`else`), `.into()`, iterator adapters, and ordinary function or method calls on a signal value. Compute server-only values in the `let` bindings and render the local, or move portable logic into a `#[rsjs::client]` function. `cargo check` and `proa lint` cannot see every limit: some surface as `unsupported_shapes` only when the whole project links, so run `proa check` after each island change and reduce the failing component instead of restructuring working server code.
- If `proa lint` reports `render/content-coverage` for an island on a page that also has a Markdown view, render the island in `render_md` or declare `proa::omit!(IslandType);` there.
- Agent-readable docs: `https://proa.so/docs/llms.txt` indexes every active documentation page. Fetch any docs page as Markdown by appending `.md` to its URL or sending `Accept: text/markdown`, for example `https://proa.so/docs/rsjs/handlers.md`.
"#
}

fn favicon() -> &'static str {
    r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64"><rect width="64" height="64" fill="#0b0b0c"/><path d="M13 46V18h22c10 0 16 5 16 14s-6 14-16 14H25v-8h10c3 0 5-2 5-6s-2-6-5-6H24v20z" fill="#3de1e8"/></svg>"##
}

fn css() -> &'static str {
    r#":root{color-scheme:dark;--ink:#0b0b0c;--bone:#e5e1d6;--cyan:#3de1e8;--red:#ff3b30}*{box-sizing:border-box}body{margin:0;background:var(--ink);color:var(--bone);font-family:ui-monospace,SFMono-Regular,Menlo,monospace}a{color:inherit}.topbar{height:58px;border-bottom:1px solid #ffffff2b;display:flex;align-items:center;justify-content:space-between;padding:0 4vw;font-size:11px;letter-spacing:.15em}.wordmark{font-size:22px;font-weight:900;color:var(--cyan);text-decoration:none}.hero{min-height:62vh;padding:8vh 4vw 6vh;display:grid;align-content:center;background-image:linear-gradient(#ffffff0a 1px,transparent 1px),linear-gradient(90deg,#ffffff0a 1px,transparent 1px);background-size:48px 48px}.kicker,.metric-label,.card-eyebrow{color:var(--cyan);font-size:11px;letter-spacing:.18em}.hero h1{max-width:1050px;margin:.4em 0 .25em;font-family:Arial,sans-serif;font-size:clamp(54px,8vw,124px);line-height:.84;text-transform:uppercase;letter-spacing:-.065em}.lede{max-width:760px;color:#aaa69e;font-family:Arial,sans-serif;font-size:20px;line-height:1.5}.badges{display:flex;gap:10px;flex-wrap:wrap;margin-top:24px}.status-pill{display:inline-flex;align-items:center;gap:8px;border:1px solid #ffffff45;padding:8px 10px;font-size:10px;letter-spacing:.12em}.status-dot{width:7px;height:7px;border-radius:50%;background:var(--cyan);box-shadow:0 0 12px var(--cyan)}.hero-action{margin-top:28px}.metrics{display:grid;grid-template-columns:repeat(3,1fr);border-top:1px solid #ffffff2b}.metric-card{min-height:210px;padding:28px;border-right:1px solid #ffffff2b}.metric-card h2,.metric-value{font-family:Arial,sans-serif;font-size:40px;font-weight:800;margin:20px 0}.metric-note,.metric-card>p:last-child{color:#96938c;line-height:1.5}.receipt{position:sticky;bottom:0;display:flex;gap:28px;justify-content:flex-end;background:var(--bone);color:var(--ink);padding:12px 4vw;font-size:10px;letter-spacing:.08em}.receipt strong{color:#b44e00}@media(max-width:760px){.metrics{grid-template-columns:1fr}.hero h1{font-size:52px}.receipt{position:static;flex-wrap:wrap;justify-content:flex-start}}
"#
}

/// A distilled CI pipeline for scaffolded sites, carrying over what the
/// framework repository's own pipeline learned the hard way: compiler
/// caching via sccache for plain cargo steps, incremental compilation and
/// debuginfo off in CI, and the linked `proa` steps running without a
/// compiler wrapper because cargo-proa rejects `RUSTC_WRAPPER` by design
/// (descriptor/final cache identity must never be bypassed by a compiler
/// cache).
fn github_ci(package: &str) -> String {
    github_ci_for_version(package, CLI_DISTRIBUTION_VERSION)
}

fn github_ci_for_version(package: &str, cli_version: &str) -> String {
    let cli_download_base = cli_download_base(cli_version);
    format!(
        r#"name: CI

on:
  push:
    branches: [main]
  pull_request:
  workflow_dispatch:

permissions:
  contents: read

# A superseded run spends nothing: force-pushes and rapid PR updates cancel
# the previous run instead of queueing behind it.
concurrency:
  group: ci-${{{{ github.event.pull_request.number || github.ref }}}}
  cancel-in-progress: true

env:
  CARGO_TERM_COLOR: always
  # The scaffold generator pins the exact CLI release it was built from.
  PROA_CLI_VERSION: "{cli_version}"
  # Incremental artifacts and debuginfo only slow CI down.
  CARGO_INCREMENTAL: "0"
  CARGO_PROFILE_DEV_DEBUG: "0"
  CARGO_PROFILE_TEST_DEBUG: "0"
  RUST_TEST_THREADS: "2"

jobs:
  ci:
    name: fmt, lint, build, test
    runs-on: ubuntu-latest
    timeout-minutes: 45
    steps:
      - uses: actions/checkout@34e114876b0b11c390a56381ad16ebd13914f8d5 # v4.3.1
        with:
          persist-credentials: false

      # Download immutable release artifacts and verify them before execution.
      # Cargo.toml declares rust-version = "1.98"; CI uses the runner's installed Rust toolchain.
      - name: Install the Proa CLI and Tailwind
        shell: bash
        run: |
          set -euo pipefail
          install_dir="$RUNNER_TEMP/proa-bin"
          temp_dir="$RUNNER_TEMP/proa-install"
          target="x86_64-unknown-linux-gnu"
          archive="proa-cli-$PROA_CLI_VERSION-$target.tar.gz"
          sums="proa-cli-$PROA_CLI_VERSION-SHA256SUMS"
          base="{cli_download_base}"
          tailwind_version="4.3.3"
          tailwind_asset="tailwindcss-linux-x64"
          tailwind_sha256="dc61b3ac6b8c9ca874c0cc4c57b2409791a64c5540404ca5f5367360babc313a"

          mkdir -p "$install_dir" "$temp_dir"
          curl --fail --location --proto '=https' --proto-redir '=https' \
            --silent --show-error --tlsv1.2 \
            --output "$temp_dir/$archive" "$base/$archive"
          curl --fail --location --proto '=https' --proto-redir '=https' \
            --silent --show-error --tlsv1.2 \
            --output "$temp_dir/$sums" "$base/$sums"
          awk -v archive="$archive" '
            ($2 == archive || $2 == "*" archive) &&
            length($1) == 64 && $1 !~ /[^0-9a-fA-F]/ {{
              print tolower($1) "  " archive
              found = 1
            }}
            END {{ exit found ? 0 : 1 }}
          ' "$temp_dir/$sums" > "$temp_dir/selected-SHA256SUMS"
          (cd "$temp_dir" && sha256sum --check --strict selected-SHA256SUMS)
          tar -xzf "$temp_dir/$archive" -C "$temp_dir"
          release_dir="$temp_dir/proa-cli-$PROA_CLI_VERSION-$target"
          install -m 0755 "$release_dir/proa" "$install_dir/proa"
          install -m 0755 "$release_dir/cargo-proa" "$install_dir/cargo-proa"

          curl --fail --location --proto '=https' --proto-redir '=https' \
            --silent --show-error --tlsv1.2 \
            --output "$temp_dir/$tailwind_asset" \
            "https://github.com/tailwindlabs/tailwindcss/releases/download/v$tailwind_version/$tailwind_asset"
          printf '%s  %s\n' "$tailwind_sha256" "$tailwind_asset" \
            > "$temp_dir/tailwind-SHA256SUMS"
          (cd "$temp_dir" && sha256sum --check --strict tailwind-SHA256SUMS)
          install -m 0755 "$temp_dir/$tailwind_asset" "$install_dir/tailwindcss"

          echo "$install_dir" >> "$GITHUB_PATH"

      - name: Format
        run: |
          cargo fmt --all -- --check
          proa fmt --check

      - name: Validate config
        run: proa config validate

      - name: Lint
        run: proa lint

      # cargo-proa refuses RUSTC_WRAPPER by design (a compiler cache must
      # never bypass its descriptor/final compilation), so any wrapper the
      # runner environment sets is dropped here.
      - name: Test ({package}, linked pipeline)
        run: env -u RUSTC_WRAPPER proa test

      # The linked pipeline runs the binary and the tests/ targets. Unit tests
      # written inside src/ belong to the library crate, which plain Cargo runs.
      - name: Test ({package}, library unit tests)
        run: cargo test --lib

      - name: Release build
        run: env -u RUSTC_WRAPPER proa run build
"#
    )
}

fn tailwind_input() -> &'static str {
    "@layer theme, base, proa-compat, components, utilities;\n@import \"tailwindcss\";\n@import \"./starter.css\" layer(components);\n@source \"../src/**/*.rs\";\n"
}

fn dataloader_test(library: &str, markdown: bool) -> String {
    let markdown_test = if markdown {
        r#"
#[tokio::test]
async fn markdown_exposes_the_same_database_value_and_deduplicates_its_children() {
    let origin_loads = Arc::new(AtomicUsize::new(0));
    let loader = Arc::new(InstrumentedLoader { origin_loads: Arc::clone(&origin_loads) });
    let resolver = DataResolver::request_scope(loader);
    let mut cx = WebContext::with_loader(resolver);
    app::home::HomePage.render_md(&mut cx).resolve().await.unwrap();
    let markdown = cx.into_output().into_string();
    assert!(markdown.contains(r"9\.9\-test"), "{markdown}");
    assert!(!markdown.contains("<html"));
    assert_eq!(origin_loads.load(Ordering::SeqCst), 1);
}
"#
    } else {
        ""
    };
    r#"use std::{future::Future, sync::{Arc, atomic::{AtomicUsize, Ordering}}};

use proa::{DataLoader, LoadError, LoadRequest, LoadValue, __MD_RENDER__WebContext, WebRender};
use proa::stream::DataResolver;

use __LIBRARY__::{app, loader};

struct InstrumentedLoader {
    origin_loads: Arc<AtomicUsize>,
}

impl DataLoader for InstrumentedLoader {
    fn load(
        &self,
        request: &LoadRequest,
    ) -> impl Future<Output = Result<LoadValue, LoadError>> + Send {
        assert_eq!(request.key().to_string(), "system:database-status");
        self.origin_loads.fetch_add(1, Ordering::SeqCst);
        async {
            Ok(LoadValue::typed(loader::DatabaseStatus {
                driver: "SQLite",
                version: "9.9-test".to_string(),
            }))
        }
    }
}

async fn render_request(loader: Arc<InstrumentedLoader>) -> String {
    let resolver = DataResolver::request_scope(loader);
    let mut cx = WebContext::with_loader(resolver);
    app::home::HomePage
        .render(&mut cx)
        .resolve()
        .await
        .unwrap();
    cx.into_output().into_string()
}

#[tokio::test]
async fn real_guided_page_deduplicates_two_components_per_request() {
    let origin_loads = Arc::new(AtomicUsize::new(0));
    let loader = Arc::new(InstrumentedLoader {
        origin_loads: Arc::clone(&origin_loads),
    });

    let first = render_request(Arc::clone(&loader)).await;
    assert!(first.contains("data-database-badge"));
    assert!(first.contains("data-database-card"));
    assert!(first.contains("9.9-test"));
    assert_eq!(origin_loads.load(Ordering::SeqCst), 1);

    let second = render_request(loader).await;
    assert!(second.contains("data-database-badge"));
    assert_eq!(origin_loads.load(Ordering::SeqCst), 2);
}
__MARKDOWN_TEST__"#
        .replace("__MD_RENDER__", if markdown { "MdRender, " } else { "" })
        .replace("__LIBRARY__", library)
        .replace("__MARKDOWN_TEST__", markdown_test)
}

/// Startup must open the configured database from any working directory, so
/// connect against a directory that does not exist yet, and an in-memory URL.
fn database_test(library: &str) -> String {
    r#"use __LIBRARY__::db;

#[tokio::test]
async fn connect_creates_a_missing_database_directory() {
    let root = std::env::temp_dir().join(format!("proa-database-test-{}", std::process::id()));
    let file = root.join("nested/data/app.db");
    let pool = db::connect(&format!("sqlite://{}", file.display())).await.unwrap();
    pool.close().await;
    assert!(file.is_file());
    std::fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn connect_opens_an_in_memory_database() {
    db::connect("sqlite::memory:").await.unwrap().close().await;
}
"#
    .replace("__LIBRARY__", library)
}

fn representation_test(library: &str, has_database: bool, starter: StarterChoice) -> String {
    let arc_import = if has_database {
        "use std::sync::Arc;\n\n"
    } else {
        ""
    };
    let modules = if has_database {
        "app, db, loader"
    } else {
        "app"
    };
    let state = if has_database {
        r#"let database_url = std::env::var("DATABASE_URL").expect("proa test supplies DATABASE_URL");
    let pool = db::connect(&database_url).await.unwrap();
    let loader = Arc::new(loader::AppLoader::new(pool.clone()));
    let app = app::router(app::AppState { db: pool.clone(), loader }, proa::BasePath::new("/apps/demo").unwrap()).unwrap();"#
    } else {
        "let app = app::router(app::AppState, proa::BasePath::new(\"/apps/demo\").unwrap()).unwrap();"
    };
    let close = if has_database {
        "pool.close().await;"
    } else {
        ""
    };
    let navigation_assertions = if starter == StarterChoice::Guided {
        r#"    assert!(document.contains("href=\"/apps/demo/\""));
    assert!(document.contains("href=\"/apps/demo/index.md\""));
"#
    } else {
        ""
    };
    r#"__ARC_IMPORT__use axum::{body::Body, http::{header, Request, StatusCode}, response::Response};
use http_body_util::BodyExt;
use tower::ServiceExt;

use __LIBRARY__::{__MODULES__};

async fn body(response: Response) -> Vec<u8> {
    response.into_body().collect().await.unwrap().to_bytes().to_vec()
}

#[tokio::test(flavor = "multi_thread")]
async fn canonical_and_explicit_markdown_share_one_page_policy() {
    __STATE__

    let html = app.clone().oneshot(Request::builder().uri("/").body(Body::empty()).unwrap()).await.unwrap();
    assert_eq!(html.status(), StatusCode::OK);
    assert!(html.headers()[header::CONTENT_TYPE].to_str().unwrap().starts_with("text/html"));
    assert_eq!(html.headers()[header::VARY], "Accept");
    assert!(html.headers()[header::LINK].to_str().unwrap().contains("/apps/demo/index.md"));
    let document = String::from_utf8(body(html).await).unwrap();
    // A published stylesheet is named after its bytes, so read its URL from the page.
    let stylesheet = if std::env::var_os("PROA_PUBLIC_ASSETS").is_some() {
        let start = document.find("href=\"/apps/demo/_proa/immutable/styles.").expect("hashed stylesheet link") + "href=\"/apps/demo".len();
        &document[start..start + document[start..].find('"').unwrap()]
    } else {
        assert!(document.contains("href=\"/apps/demo/static/styles.css\""));
        "/static/styles.css"
    };
    let css = app.clone().oneshot(Request::builder().uri(stylesheet).body(Body::empty()).unwrap()).await.unwrap();
    assert_eq!(css.status(), StatusCode::OK);
    assert!(css.headers()[header::CONTENT_TYPE].to_str().unwrap().starts_with("text/css"));
    if std::env::var_os("PROA_PUBLIC_ASSETS").is_some() {
        let unmanaged = app.clone().oneshot(Request::builder().uri("/static/styles.css").body(Body::empty()).unwrap()).await.unwrap();
        assert_eq!(unmanaged.status(), StatusCode::NOT_FOUND);
    }
__NAVIGATION_ASSERTIONS__
    let refused_markdown = app.clone().oneshot(
        Request::builder().uri("/").header(header::ACCEPT, "text/markdown;q=0, text/html").body(Body::empty()).unwrap()
    ).await.unwrap();
    assert!(refused_markdown.headers()[header::CONTENT_TYPE].to_str().unwrap().starts_with("text/html"));

    let negotiated = app.clone().oneshot(
        Request::builder().uri("/").header(header::ACCEPT, "text/markdown").body(Body::empty()).unwrap()
    ).await.unwrap();
    assert!(negotiated.headers()[header::CONTENT_TYPE].to_str().unwrap().starts_with("text/markdown"));
    let negotiated = body(negotiated).await;

    let explicit = app.oneshot(Request::builder().uri("/index.md").body(Body::empty()).unwrap()).await.unwrap();
    assert!(explicit.headers()[header::CONTENT_TYPE].to_str().unwrap().starts_with("text/markdown"));
    let explicit = body(explicit).await;
    assert_eq!(negotiated, explicit);
    let markdown = String::from_utf8(explicit).unwrap();
    assert!(!markdown.contains("<html"));
    assert!(!markdown.contains("/static/"));

    __CLOSE__
}

#[tokio::test(flavor = "multi_thread")]
async fn probes_are_never_stored() {
    __STATE__

    for path in ["/healthz", "/readyz"] {
        let probe = app.clone().oneshot(Request::builder().uri(path).body(Body::empty()).unwrap()).await.unwrap();
        assert_eq!(probe.status(), StatusCode::OK, "{path}");
        assert_eq!(probe.headers()[header::CACHE_CONTROL], "no-store", "{path}");
    }
    __CLOSE__
}
"#
    .replace("__ARC_IMPORT__", arc_import)
    .replace("__LIBRARY__", library)
    .replace("__MODULES__", modules)
    .replace("__STATE__", state)
    .replace("__CLOSE__", close)
    .replace("__NAVIGATION_ASSERTIONS__", navigation_assertions)
}

fn vscode_extensions() -> &'static str {
    "{\n  \"recommendations\": [\n    \"rust-lang.rust-analyzer\",\n    \"proa-labs.proa\",\n    \"tamasfe.even-better-toml\",\n    \"bradlc.vscode-tailwindcss\"\n  ]\n}\n"
}

fn vscode_settings() -> &'static str {
    "{\n  \"rust-analyzer.check.command\": \"clippy\",\n  \"editor.formatOnSave\": true,\n  \"files.exclude\": { \"target\": true, \"data/*.db*\": true }\n}\n"
}

fn vscode_tasks(has_database: bool) -> String {
    let mut tasks = vec![
        json!({ "label": "proa: dev", "type": "process", "command": "proa", "args": ["run", "dev", "--open"], "problemMatcher": [] }),
        json!({ "label": "proa: check", "type": "process", "command": "proa", "args": ["check", "--all"], "problemMatcher": ["$rustc"] }),
    ];
    if has_database {
        tasks.push(json!({ "label": "proa: db status", "type": "process", "command": "proa", "args": ["db", "status"], "problemMatcher": [] }));
    }
    format!(
        "{}\n",
        serde_json::to_string_pretty(&json!({ "version": "2.0.0", "tasks": tasks })).unwrap()
    )
}

fn add_deploy(
    plan: &mut SitePlan,
    package: &str,
    deploy: DeployChoice,
    has_database: bool,
) -> Result<()> {
    if deploy == DeployChoice::None {
        return Ok(());
    }
    plan.write("Dockerfile", current_deployment_dockerfile(has_database))?;
    plan.write(
        ".dockerignore",
        "target\n.git\n.env\n.env.*\n!.env.example\ndata/*.db*\n",
    )?;
    let mut deployment = "# Deployment\n\nBuild the generated Dockerfile. Proa dependencies resolve from crates.io without credentials:\n\n```bash\ndocker build .\n```\n\nUse `/readyz` for readiness and `/healthz` for liveness.\n".to_string();
    if has_database {
        deployment.push_str("\nMount persistent storage at `/app/data`, run one replica, and configure tested backups.\n");
    }
    plan.write("DEPLOYMENT.md", deployment)?;
    if deploy == DeployChoice::Railway {
        plan.write(
            "railway.json",
            "{\n  \"$schema\": \"https://railway.com/railway.schema.json\",\n  \"deploy\": {\n    \"healthcheckPath\": \"/readyz\",\n    \"healthcheckTimeout\": 120,\n    \"restartPolicyType\": \"ON_FAILURE\"\n  }\n}\n",
        )?;
        plan.write(
            "RAILWAY.md",
            if has_database {
                "# Railway\n\nRun `railway up`, attach a volume at `/app/data`, use one replica, then verify `/readyz`.\n"
            } else {
                "# Railway\n\nRun `railway up`, then verify `/readyz`.\n"
            },
        )?;
    }
    if deploy == DeployChoice::Coolify {
        plan.write(
            "coolify.env.example",
            if has_database {
                format!("PORT=3000\nPROA_HOST=0.0.0.0\nDATABASE_URL=sqlite://data/{package}.db\n")
            } else {
                "PORT=3000\nPROA_HOST=0.0.0.0\n".to_string()
            },
        )?;
        plan.write(
            "COOLIFY.md",
            if has_database {
                "# Coolify\n\nBuild the Dockerfile, persist `/app/data`, use one replica, and configure `/readyz` as the readiness check.\n"
            } else {
                "# Coolify\n\nBuild the Dockerfile and configure `/readyz` as the readiness check.\n"
            },
        )?;
    }
    Ok(())
}

pub(super) fn database_module() -> &'static str {
    app::db_rs()
}

pub(crate) fn app_document() -> &'static str {
    app::document_rs()
}

/// The Dockerfile `proa new site` and `proa add <deployment>` both write.
pub(super) fn current_deployment_dockerfile(has_database: bool) -> String {
    let mut copies = String::new();
    if has_database {
        copies.push_str("COPY --from=build /app/migrations ./migrations\n");
    }
    deployment_dockerfile(&copies, CLI_DISTRIBUTION_VERSION)
}

fn cli_download_base(version: &str) -> String {
    let snapshot = version
        .split_once('-')
        .is_some_and(|(_, prerelease)| prerelease.starts_with("main."));
    if snapshot {
        format!("https://proa.so/downloads/cli/main/{version}")
    } else {
        format!("https://proa.so/downloads/cli/{version}")
    }
}

fn deployment_dockerfile(migration_copy: &str, cli_version: &str) -> String {
    let cli_download_base = cli_download_base(cli_version);
    format!(
        r#"FROM rust:1.98-bookworm AS rust-toolchain
FROM ubuntu:24.04 AS build
ENV RUSTUP_HOME="/usr/local/rustup" CARGO_HOME="/usr/local/cargo" PATH="/usr/local/cargo/bin:$PATH" DEBIAN_FRONTEND="noninteractive"
COPY --from=rust-toolchain /usr/local/rustup /usr/local/rustup
COPY --from=rust-toolchain /usr/local/cargo /usr/local/cargo
RUN apt-get update && apt-get install -y --no-install-recommends build-essential ca-certificates curl git libssl-dev pkg-config && rm -rf /var/lib/apt/lists/*
WORKDIR /app
ENV PROA_CLI_VERSION="{cli_version}"
# Proa publishes a prebuilt CLI for x86-64 only. An ARM64 build compiles the
# same published version from crates.io, so the image matches its builder.
RUN set -eux; \
    install_dir="/usr/local/bin"; \
    temp_dir="$(mktemp -d)"; \
    case "$(uname -m)" in \
        x86_64) \
            target="x86_64-unknown-linux-gnu"; \
            archive="proa-cli-$PROA_CLI_VERSION-$target.tar.gz"; \
            sums="proa-cli-$PROA_CLI_VERSION-SHA256SUMS"; \
            base="{cli_download_base}"; \
            curl --fail --location --proto '=https' --proto-redir '=https' --silent --show-error --tlsv1.2 --output "$temp_dir/$archive" "$base/$archive"; \
            curl --fail --location --proto '=https' --proto-redir '=https' --silent --show-error --tlsv1.2 --output "$temp_dir/$sums" "$base/$sums"; \
            awk -v archive="$archive" '($2 == archive || $2 == "*" archive) && length($1) == 64 && $1 !~ /[^0-9a-fA-F]/ {{ print tolower($1) "  " archive; found = 1 }} END {{ exit found ? 0 : 1 }}' "$temp_dir/$sums" > "$temp_dir/selected-SHA256SUMS"; \
            (cd "$temp_dir" && sha256sum --check --strict selected-SHA256SUMS); \
            tar -xzf "$temp_dir/$archive" -C "$temp_dir"; \
            release_dir="$temp_dir/proa-cli-$PROA_CLI_VERSION-$target"; \
            install -m 0755 "$release_dir/proa" "$install_dir/proa"; \
            tailwind_asset="tailwindcss-linux-x64"; \
            tailwind_sha256="dc61b3ac6b8c9ca874c0cc4c57b2409791a64c5540404ca5f5367360babc313a"; \
            ;; \
        aarch64) \
            case "$PROA_CLI_VERSION" in \
                *-main.*) echo "Proa main snapshots have no ARM64 CLI. Build this image with --platform linux/amd64, or use a published Proa version." >&2; exit 1 ;; \
            esac; \
            cargo install --locked proa-cli --registry crates-io --version "=$PROA_CLI_VERSION" --root "$temp_dir/cargo"; \
            install -m 0755 "$temp_dir/cargo/bin/proa" "$install_dir/proa"; \
            tailwind_asset="tailwindcss-linux-arm64"; \
            tailwind_sha256="55fd0b241214eff3de1e8ee4f22796662f2d2e7a49bcfca7477cfd0bac398195"; \
            ;; \
        *) echo "Proa has no CLI for $(uname -m)." >&2; exit 1 ;; \
    esac; \
    tailwind_version="4.3.3"; \
    curl --fail --location --proto '=https' --proto-redir '=https' --silent --show-error --tlsv1.2 --output "$temp_dir/$tailwind_asset" "https://github.com/tailwindlabs/tailwindcss/releases/download/v$tailwind_version/$tailwind_asset"; \
    printf '%s  %s\n' "$tailwind_sha256" "$tailwind_asset" > "$temp_dir/tailwind-SHA256SUMS"; \
    (cd "$temp_dir" && sha256sum --check --strict tailwind-SHA256SUMS); \
    install -m 0755 "$temp_dir/$tailwind_asset" "$install_dir/tailwindcss"; \
    rm -rf "$temp_dir"
COPY . .
RUN set -eu; \
    if [ -f Cargo.lock ]; then \
        proa build --locked --artifact-out /out/app; \
    else \
        proa build --artifact-out /out/app; \
    fi
FROM ubuntu:24.04
WORKDIR /app
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates libssl3t64 && rm -rf /var/lib/apt/lists/*
# The build output is the executable and its public asset catalog, side by side.
COPY --from=build /out/ /app/
{migration_copy}ENV PROA_HOST=0.0.0.0 PORT=3000
EXPOSE 3000
CMD ["/app/app"]
"#
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_old_scaffold_requirement_needs_the_routes_fallback() {
        let source = app::router_rs(true, false);
        assert!(router_source(source.clone(), "0.4.7").contains("impl RoutesCompat"));
        assert_eq!(router_source(source.clone(), "0.4.8"), source);
    }

    #[test]
    fn standalone_manifests_use_crates_io_without_git_credentials() {
        for source in [
            cargo_toml("minimal", false),
            cargo_toml("app", true),
            origin::manifest("atlas"),
        ] {
            let manifest: toml::Value = toml::from_str(&source).unwrap();
            for section in ["dependencies", "build-dependencies", "dev-dependencies"] {
                if let Some(dependencies) = manifest.get(section).and_then(toml::Value::as_table) {
                    assert!(
                        !dependencies.contains_key("rsjs"),
                        "starters should use proa::rsjs"
                    );
                    for (name, dependency) in dependencies {
                        if name.starts_with("proa_") || name == "proa" {
                            assert_eq!(
                                dependency.get("version").and_then(toml::Value::as_str),
                                Some(super::super::scaffold_version(name).as_str()),
                                "{name} must use the Cargo dependency version"
                            );
                            assert!(
                                dependency.get("git").is_none(),
                                "{name} must resolve from crates.io"
                            );
                            assert!(dependency.get("registry").is_none());
                            assert!(dependency.get("path").is_none());
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn generated_ci_uses_versioned_verified_binaries() {
        let workflow = github_ci("demo");
        assert!(workflow.contains(&format!(
            "PROA_CLI_VERSION: \"{}\"",
            CLI_DISTRIBUTION_VERSION
        )));
        assert!(workflow.contains("sha256sum --check --strict"));
        assert!(
            workflow.contains("dc61b3ac6b8c9ca874c0cc4c57b2409791a64c5540404ca5f5367360babc313a")
        );
        assert!(!workflow.contains("install.sh"));
        assert!(!workflow.contains("/latest"));
    }

    #[test]
    fn generated_ci_preserves_a_main_snapshot_distribution_identity() {
        let version = "0.1.1-main.0123456789abcdef0123456789abcdef01234567";
        let workflow = github_ci_for_version("demo", version);
        assert!(workflow.contains(&format!("PROA_CLI_VERSION: \"{version}\"")));
        assert!(workflow.contains(&format!(
            "base=\"https://proa.so/downloads/cli/main/{version}\""
        )));
        assert!(workflow.contains("proa-cli-$PROA_CLI_VERSION-$target.tar.gz"));
        assert!(!workflow.contains("PROA_GITHUB_TOKEN"));
        assert!(!workflow.contains("PROA_CLI_VERSION: \"0.1.1\""));
        assert_eq!(
            cli_download_base("0.1.1"),
            "https://proa.so/downloads/cli/0.1.1"
        );
    }

    #[test]
    fn deployment_uses_the_verified_linked_build_and_exported_artifact() {
        let version = "0.1.1-main.0123456789abcdef0123456789abcdef01234567";
        let dockerfile = deployment_dockerfile("", version);

        assert!(dockerfile.contains(&format!("ENV PROA_CLI_VERSION=\"{version}\"")));
        assert!(dockerfile.contains("FROM ubuntu:24.04 AS build"));
        assert!(dockerfile.contains(&format!(
            "base=\"https://proa.so/downloads/cli/main/{version}\""
        )));
        assert!(dockerfile.contains("sha256sum --check --strict"));
        // The builder's own architecture decides how the CLI is obtained.
        assert!(dockerfile.contains("case \"$(uname -m)\" in"));
        assert!(dockerfile.contains(
            "cargo install --locked proa-cli --registry crates-io --version \"=$PROA_CLI_VERSION\""
        ));
        assert!(dockerfile.contains("tailwindcss-linux-arm64"));
        assert!(dockerfile.contains("proa build --locked --artifact-out /out/app;"));
        assert!(dockerfile.contains("proa build --artifact-out /out/app;"));
        // One copy carries the executable and the catalog bundled beside it,
        // and the server finds that catalog without being told where it is.
        assert!(dockerfile.contains("COPY --from=build /out/ /app/"));
        assert!(dockerfile.contains("CMD [\"/app/app\"]"));
        assert!(!dockerfile.contains("PROA_PUBLIC_ASSETS"));
        assert!(!dockerfile.contains("COPY --from=build /app/public ./public"));
        // Vendored fonts are in the catalog with every other public file.
        assert!(!dockerfile.contains("/app/public/fonts"));
        assert!(!dockerfile.contains("cargo build --release"));
        assert!(!dockerfile.contains("/app/target/release/"));
        assert!(!dockerfile.contains("install.sh"));
    }

    #[test]
    fn rust_string_literals_escape_source_syntax() {
        let value = "Sam\"s\nRouting Atlas";
        let literal = rust_string_literal(value);
        let parsed: syn::LitStr = syn::parse_str(&literal).unwrap();
        assert_eq!(parsed.value(), value);
    }
}

#[cfg(test)]
mod markdown_fragment_contracts {
    use super::{app, ui};
    use proa_dsl::md::{MdTemplateInput, TplNode};
    use syn::visit::Visit;

    #[test]
    fn generated_card_fragments_do_not_add_a_trailing_newline() {
        struct Markdown(Vec<Vec<TplNode>>);
        impl<'ast> Visit<'ast> for Markdown {
            fn visit_macro(&mut self, mac: &'ast syn::Macro) {
                if mac
                    .path
                    .segments
                    .last()
                    .is_some_and(|s| s.ident == "md_sync")
                {
                    self.0.push(
                        syn::parse2::<MdTemplateInput>(mac.tokens.clone())
                            .unwrap()
                            .parse_nodes()
                            .unwrap(),
                    );
                }
                syn::visit::visit_macro(self, mac);
            }
        }
        for (source, expected) in [
            (ui::card_md_rs(), "<value>\n\n## <value>\n\n<value>"),
            (app::database_card_rs(), "## DATA ORIGIN\n\n<value>\n\nTwo component requests resolve through one keyed origin query."),
        ] {
            let mut markdown = Markdown(Vec::new());
            markdown.visit_file(&syn::parse_file(source).unwrap());
            assert_eq!(markdown.0.len(), 1);
            let output: String = markdown.0[0].iter().map(|node| match node {
                TplNode::Text(text) => text.as_str(),
                TplNode::Expr(_) => "<value>",
            }).collect();
            assert_eq!(output, expected);
        }
    }
}
