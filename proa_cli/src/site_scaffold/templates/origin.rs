// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

//! ORIGIN routing-atlas scaffold. The files under `templates/origin/` are the
//! single source; linked acceptance generates and tests an application from them.

use anyhow::Result;

use crate::capabilities::CapabilitySelection;

use super::super::plan::SitePlan;

const CRATE_IDENT_PLACEHOLDER: &str = "__CRATE_IDENT__";

/// Every non-manifest file of the ORIGIN application, verbatim from
/// `templates/origin/`. `__CRATE_IDENT__` marks the spots that name the crate.
pub const SOURCE_FILES: &[(&str, &str)] = &[
    ("build.rs", include_str!("origin/build.rs")),
    ("proa-fonts.lock", include_str!("origin/proa-fonts.lock")),
    ("proa.lock.json", include_str!("origin/proa.lock.json")),
    (
        "public/favicon.svg",
        include_str!("origin/public/favicon.svg"),
    ),
    ("public/origin.js", include_str!("origin/public/origin.js")),
    (
        "public/proa-logo.svg",
        include_str!("origin/public/proa-logo.svg"),
    ),
    (
        "public/proa/proa-ui/proa-free.css",
        include_str!("origin/public/proa/proa-ui/proa-free.css"),
    ),
    (
        "public/proa/proa-ui/proa-free.js",
        include_str!("origin/public/proa/proa-ui/proa-free.js"),
    ),
    (
        "public/styles.css",
        include_str!("origin/public/styles.css"),
    ),
    ("src/api.rs", include_str!("origin/src/api.rs")),
    (
        "src/app/document.rs",
        include_str!("origin/src/app/document.rs"),
    ),
    ("src/app/home.rs", include_str!("origin/src/app/home.rs")),
    ("src/app/mod.rs", include_str!("origin/src/app/mod.rs")),
    ("src/app/state.rs", include_str!("origin/src/app/state.rs")),
    (
        "src/endpoints/health.rs",
        include_str!("origin/src/endpoints/health.rs"),
    ),
    (
        "src/endpoints/lab.rs",
        include_str!("origin/src/endpoints/lab.rs"),
    ),
    (
        "src/endpoints/mod.rs",
        include_str!("origin/src/endpoints/mod.rs"),
    ),
    (
        "src/endpoints/site.rs",
        include_str!("origin/src/endpoints/site.rs"),
    ),
    (
        "src/components/_proa/anatomy.rs",
        include_str!("origin/src/components/_proa/anatomy.rs"),
    ),
    (
        "src/components/_proa/collection.rs",
        include_str!("origin/src/components/_proa/collection.rs"),
    ),
    (
        "src/components/_proa/component_macros.rs",
        include_str!("origin/src/components/_proa/component_macros.rs"),
    ),
    (
        "src/components/_proa/component_tree.rs",
        include_str!("origin/src/components/_proa/component_tree.rs"),
    ),
    (
        "src/components/_proa/form.rs",
        include_str!("origin/src/components/_proa/form.rs"),
    ),
    (
        "src/components/_proa/free_web.rs",
        include_str!("origin/src/components/_proa/free_web.rs"),
    ),
    (
        "src/components/_proa/md_support.rs",
        include_str!("origin/src/components/_proa/md_support.rs"),
    ),
    (
        "src/components/_proa/mod.rs",
        include_str!("origin/src/components/_proa/mod.rs"),
    ),
    (
        "src/components/_proa/overlay.rs",
        include_str!("origin/src/components/_proa/overlay.rs"),
    ),
    (
        "src/components/_proa/recipe.rs",
        include_str!("origin/src/components/_proa/recipe.rs"),
    ),
    (
        "src/components/_proa/slots.rs",
        include_str!("origin/src/components/_proa/slots.rs"),
    ),
    (
        "src/components/_proa/state.rs",
        include_str!("origin/src/components/_proa/state.rs"),
    ),
    (
        "src/components/_proa/theme.rs",
        include_str!("origin/src/components/_proa/theme.rs"),
    ),
    (
        "src/components/_proa/tokens.rs",
        include_str!("origin/src/components/_proa/tokens.rs"),
    ),
    (
        "src/components/_proa/traits.rs",
        include_str!("origin/src/components/_proa/traits.rs"),
    ),
    (
        "src/components/_proa/variant_spec.rs",
        include_str!("origin/src/components/_proa/variant_spec.rs"),
    ),
    (
        "src/components/agent_surface/agent_surface.rs",
        include_str!("origin/src/components/agent_surface/agent_surface.rs"),
    ),
    (
        "src/components/agent_surface/md.rs",
        include_str!("origin/src/components/agent_surface/md.rs"),
    ),
    (
        "src/components/agent_surface/mod.rs",
        include_str!("origin/src/components/agent_surface/mod.rs"),
    ),
    (
        "src/components/agent_surface/recipe.rs",
        include_str!("origin/src/components/agent_surface/recipe.rs"),
    ),
    (
        "src/components/badge/badge.rs",
        include_str!("origin/src/components/badge/badge.rs"),
    ),
    (
        "src/components/badge/md.rs",
        include_str!("origin/src/components/badge/md.rs"),
    ),
    (
        "src/components/badge/mod.rs",
        include_str!("origin/src/components/badge/mod.rs"),
    ),
    (
        "src/components/badge/recipe.rs",
        include_str!("origin/src/components/badge/recipe.rs"),
    ),
    (
        "src/components/button/button.rs",
        include_str!("origin/src/components/button/button.rs"),
    ),
    (
        "src/components/button/md.rs",
        include_str!("origin/src/components/button/md.rs"),
    ),
    (
        "src/components/button/mod.rs",
        include_str!("origin/src/components/button/mod.rs"),
    ),
    (
        "src/components/button/recipe.rs",
        include_str!("origin/src/components/button/recipe.rs"),
    ),
    (
        "src/components/card/card.rs",
        include_str!("origin/src/components/card/card.rs"),
    ),
    (
        "src/components/card/md.rs",
        include_str!("origin/src/components/card/md.rs"),
    ),
    (
        "src/components/card/mod.rs",
        include_str!("origin/src/components/card/mod.rs"),
    ),
    (
        "src/components/card/recipe.rs",
        include_str!("origin/src/components/card/recipe.rs"),
    ),
    (
        "src/components/dialog/dialog.rs",
        include_str!("origin/src/components/dialog/dialog.rs"),
    ),
    (
        "src/components/dialog/md.rs",
        include_str!("origin/src/components/dialog/md.rs"),
    ),
    (
        "src/components/dialog/mod.rs",
        include_str!("origin/src/components/dialog/mod.rs"),
    ),
    (
        "src/components/dialog/recipe.rs",
        include_str!("origin/src/components/dialog/recipe.rs"),
    ),
    (
        "src/components/dossier/dossier.rs",
        include_str!("origin/src/components/dossier/dossier.rs"),
    ),
    (
        "src/components/dossier/md.rs",
        include_str!("origin/src/components/dossier/md.rs"),
    ),
    (
        "src/components/dossier/mod.rs",
        include_str!("origin/src/components/dossier/mod.rs"),
    ),
    (
        "src/components/dossier/recipe.rs",
        include_str!("origin/src/components/dossier/recipe.rs"),
    ),
    (
        "src/components/flood_lab/flood_lab.rs",
        include_str!("origin/src/components/flood_lab/flood_lab.rs"),
    ),
    (
        "src/components/flood_lab/md.rs",
        include_str!("origin/src/components/flood_lab/md.rs"),
    ),
    (
        "src/components/flood_lab/mod.rs",
        include_str!("origin/src/components/flood_lab/mod.rs"),
    ),
    (
        "src/components/flood_lab/recipe.rs",
        include_str!("origin/src/components/flood_lab/recipe.rs"),
    ),
    (
        "src/components/hero/hero.rs",
        include_str!("origin/src/components/hero/hero.rs"),
    ),
    (
        "src/components/hero/md.rs",
        include_str!("origin/src/components/hero/md.rs"),
    ),
    (
        "src/components/hero/mod.rs",
        include_str!("origin/src/components/hero/mod.rs"),
    ),
    (
        "src/components/hero/recipe.rs",
        include_str!("origin/src/components/hero/recipe.rs"),
    ),
    (
        "src/components/input/input.rs",
        include_str!("origin/src/components/input/input.rs"),
    ),
    (
        "src/components/input/md.rs",
        include_str!("origin/src/components/input/md.rs"),
    ),
    (
        "src/components/input/mod.rs",
        include_str!("origin/src/components/input/mod.rs"),
    ),
    (
        "src/components/input/recipe.rs",
        include_str!("origin/src/components/input/recipe.rs"),
    ),
    (
        "src/components/live_wire/live_wire.rs",
        include_str!("origin/src/components/live_wire/live_wire.rs"),
    ),
    (
        "src/components/live_wire/md.rs",
        include_str!("origin/src/components/live_wire/md.rs"),
    ),
    (
        "src/components/live_wire/mod.rs",
        include_str!("origin/src/components/live_wire/mod.rs"),
    ),
    (
        "src/components/live_wire/recipe.rs",
        include_str!("origin/src/components/live_wire/recipe.rs"),
    ),
    (
        "src/components/mod.rs",
        include_str!("origin/src/components/mod.rs"),
    ),
    (
        "src/components/receipt/md.rs",
        include_str!("origin/src/components/receipt/md.rs"),
    ),
    (
        "src/components/receipt/mod.rs",
        include_str!("origin/src/components/receipt/mod.rs"),
    ),
    (
        "src/components/receipt/receipt.rs",
        include_str!("origin/src/components/receipt/receipt.rs"),
    ),
    (
        "src/components/receipt/recipe.rs",
        include_str!("origin/src/components/receipt/recipe.rs"),
    ),
    (
        "src/components/separator/md.rs",
        include_str!("origin/src/components/separator/md.rs"),
    ),
    (
        "src/components/separator/mod.rs",
        include_str!("origin/src/components/separator/mod.rs"),
    ),
    (
        "src/components/separator/recipe.rs",
        include_str!("origin/src/components/separator/recipe.rs"),
    ),
    (
        "src/components/separator/separator.rs",
        include_str!("origin/src/components/separator/separator.rs"),
    ),
    (
        "src/components/site_header/md.rs",
        include_str!("origin/src/components/site_header/md.rs"),
    ),
    (
        "src/components/site_header/mod.rs",
        include_str!("origin/src/components/site_header/mod.rs"),
    ),
    (
        "src/components/site_header/recipe.rs",
        include_str!("origin/src/components/site_header/recipe.rs"),
    ),
    (
        "src/components/site_header/site_header.rs",
        include_str!("origin/src/components/site_header/site_header.rs"),
    ),
    (
        "src/components/spinner/md.rs",
        include_str!("origin/src/components/spinner/md.rs"),
    ),
    (
        "src/components/spinner/mod.rs",
        include_str!("origin/src/components/spinner/mod.rs"),
    ),
    (
        "src/components/spinner/recipe.rs",
        include_str!("origin/src/components/spinner/recipe.rs"),
    ),
    (
        "src/components/spinner/spinner.rs",
        include_str!("origin/src/components/spinner/spinner.rs"),
    ),
    (
        "src/components/theme_toggle/md.rs",
        include_str!("origin/src/components/theme_toggle/md.rs"),
    ),
    (
        "src/components/theme_toggle/mod.rs",
        include_str!("origin/src/components/theme_toggle/mod.rs"),
    ),
    (
        "src/components/theme_toggle/recipe.rs",
        include_str!("origin/src/components/theme_toggle/recipe.rs"),
    ),
    (
        "src/components/theme_toggle/theme_toggle.rs",
        include_str!("origin/src/components/theme_toggle/theme_toggle.rs"),
    ),
    (
        "src/components/tooltip/md.rs",
        include_str!("origin/src/components/tooltip/md.rs"),
    ),
    (
        "src/components/tooltip/mod.rs",
        include_str!("origin/src/components/tooltip/mod.rs"),
    ),
    (
        "src/components/tooltip/recipe.rs",
        include_str!("origin/src/components/tooltip/recipe.rs"),
    ),
    (
        "src/components/tooltip/tooltip.rs",
        include_str!("origin/src/components/tooltip/tooltip.rs"),
    ),
    ("src/lib.rs", include_str!("origin/src/lib.rs")),
    ("src/loader.rs", include_str!("origin/src/loader.rs")),
    ("src/main.rs", include_str!("origin/src/main.rs")),
    ("src/model.rs", include_str!("origin/src/model.rs")),
    ("styles/input.css", include_str!("origin/styles/input.css")),
    (
        "tests/atlas/dataloader.rs",
        include_str!("origin/tests/atlas/dataloader.rs"),
    ),
    (
        "tests/atlas/main.rs",
        include_str!("origin/tests/atlas/main.rs"),
    ),
    (
        "tests/atlas/origin.rs",
        include_str!("origin/tests/atlas/origin.rs"),
    ),
];

/// The vendored fonts that `proa-fonts.lock` records, with their licenses.
/// The build regenerates them offline, so a new project builds without the
/// `fetch` feature of `proa_fonts_build`. Each weight of these variable fonts
/// is the same file under its own name, so each family's bytes are embedded
/// once.
pub const VENDORED_FILES: &[(&str, &[u8])] = &[
    (
        "public/fonts/OFL-AzeretMono.txt",
        include_bytes!("origin/public/fonts/OFL-AzeretMono.txt"),
    ),
    (
        "public/fonts/OFL-InstrumentSans.txt",
        include_bytes!("origin/public/fonts/OFL-InstrumentSans.txt"),
    ),
    (
        "public/fonts/azeret-mono-latin-400-normal.d090ca8b9080094d.woff2",
        AZERET_MONO,
    ),
    (
        "public/fonts/azeret-mono-latin-500-normal.d090ca8b9080094d.woff2",
        AZERET_MONO,
    ),
    (
        "public/fonts/azeret-mono-latin-600-normal.d090ca8b9080094d.woff2",
        AZERET_MONO,
    ),
    (
        "public/fonts/azeret-mono-latin-700-normal.d090ca8b9080094d.woff2",
        AZERET_MONO,
    ),
    (
        "public/fonts/instrument-sans-latin-400-normal.2ee17598a98d8a59.woff2",
        INSTRUMENT_SANS,
    ),
    (
        "public/fonts/instrument-sans-latin-500-normal.2ee17598a98d8a59.woff2",
        INSTRUMENT_SANS,
    ),
    (
        "public/fonts/instrument-sans-latin-600-normal.2ee17598a98d8a59.woff2",
        INSTRUMENT_SANS,
    ),
    (
        "public/fonts/instrument-sans-latin-700-normal.2ee17598a98d8a59.woff2",
        INSTRUMENT_SANS,
    ),
];

const AZERET_MONO: &[u8] =
    include_bytes!("origin/public/fonts/azeret-mono-latin-400-normal.d090ca8b9080094d.woff2");
const INSTRUMENT_SANS: &[u8] =
    include_bytes!("origin/public/fonts/instrument-sans-latin-400-normal.2ee17598a98d8a59.woff2");

pub fn populate(
    plan: &mut SitePlan,
    package: &str,
    title: &str,
    selection: CapabilitySelection,
    vscode: bool,
    agents_md: bool,
) -> Result<()> {
    let mut manifest = manifest(package);
    let ident = super::library_ident(package, &mut manifest)?;

    plan.write("Cargo.toml", manifest)?;
    plan.write("Cargo.lock", "# Generated by Proa.\nversion = 4\n")?;
    plan.write(".env.example", env_example(&ident))?;
    plan.write(".gitignore", super::gitignore())?;
    plan.write(".gitattributes", "*.sql text eol=lf\n")?;
    plan.write("README.md", format!("{}\n## Dependency access\n\nProa dependencies resolve from crates.io. No GitHub credentials or Cargo registry token is required to build the generated project.\n", readme(package, title)))?;
    plan.write(".github/workflows/ci.yml", super::github_ci(package))?;
    plan.write(
        crate::config::CONFIG_FILE,
        super::project_config(package, selection)?,
    )?;

    for (path, source) in SOURCE_FILES {
        let mut content = render_source(source, &ident);
        if *path == "src/app/mod.rs" {
            content = super::router_source(content, &super::super::scaffold_version("proa"));
        }
        if *path == "proa.lock.json" {
            // Keep ORIGIN's source-installed catalog while recording the same
            // capabilities that page generation reads for the other presets.
            let mut lock: serde_json::Value = serde_json::from_str(&content)?;
            lock["scaffold"] = super::scaffold_metadata(selection);
            content = format!("{}\n", serde_json::to_string_pretty(&lock)?);
        }
        plan.write(*path, content)?;
    }
    for (path, bytes) in VENDORED_FILES {
        plan.write_binary(*path, bytes)?;
    }

    if vscode {
        plan.write(".vscode/extensions.json", super::vscode_extensions())?;
        plan.write(".vscode/settings.json", super::vscode_settings())?;
        plan.write(".vscode/tasks.json", super::vscode_tasks(false))?;
    }
    if agents_md {
        plan.write("AGENTS.md", super::agents())?;
    }
    super::add_deploy(plan, package, selection.deploy, false)?;
    Ok(())
}

pub fn render_source(source: &str, ident: &str) -> String {
    source.replace(CRATE_IDENT_PLACEHOLDER, ident)
}

pub fn crate_ident(package: &str) -> String {
    package.replace('-', "_")
}

fn env_example(ident: &str) -> String {
    format!(
        "PROA_HOST=127.0.0.1\nPORT=3000\nPROA_BASE_PATH=\nRUST_LOG={ident}=info,tower_http=info\n"
    )
}

// proa-perf-ok(scope): scaffolding writes a Markdown file with trusted HTML framing, outside request rendering
fn readme(package: &str, title: &str) -> String {
    format!(
        r#"<div align="center">

# {title}

**ORIGIN** — a live routing atlas, scaffolded as the Proa `origin` reference
application. Enter any domain, IP, prefix, or ASN and watch one lookup walk
through DNS, addressing, and BGP on real RIPEstat data.

[Proa docs](https://proa.so/docs) ·
[Component catalog](https://ui.proa.so) ·
[Framework source](https://github.com/Proa-Labs/proa)

</div>

---

## Run it

```console
cp .env.example .env
proa run dev --open
```

`proa run build` produces the release binary; `proa test` runs the suite through
the linked island pipeline (plain `cargo test` rejects island binaries at
link time by design).

For a proxy that strips a public mount such as `/apps/demo`, start the binary
with `PROA_BASE_PATH=/apps/demo`. Fonts, document assets, island imports,
navigation, and the browser's lab request stay under that mount; server routes
remain unprefixed.

## How this app fits together

| Path | What lives there |
| --- | --- |
| `src/app/mod.rs` | Registers pages, the HTML document and endpoint routes |
| `src/app/home.rs` | Resolves the lookup and renders the atlas as HTML or Markdown |
| `src/endpoints/` | Handles `/site/<host>.md`, `/lab/rows` and health checks |
| `src/loader.rs` | The RIPEstat `DataLoader`: request-scoped dedup + 60s TTL cache |
| `src/api.rs` | RIPEstat client with per-widget timeout budgets |
| `src/model.rs` | Curated dossiers, carrier names, collector locations |
| `src/components/` | One directory per component: `mod.rs`, `recipe.rs`, the component, and `md.rs` |
| `src/components/_proa/` | Vendored proa-ui foundation (owned source, edit like any file) |
| `src/app/document.rs` | Document shell: fonts, theme bootstrap, cache-busted assets |
| `public/fonts/`, `proa-fonts.lock` | Vendored fonts (SIL OFL-1.1). Builds regenerate them offline; after adding or changing a `google_font!`, run `proa font sync` |
| `styles/input.css` | Tailwind v4 entry: ORIGIN palette tokens, keyframes, responsive layer |
| `public/origin.js` | Progressive engine: RIS Live socket, feeds, render lab |

## Editing guide (read this before changing anything, humans and agents alike)

1. **Every visible component renders twice.** HTML lives in the component
   file (`html_sync!` for sync, `html!` for async); the Markdown twin lives
   next to it in `md.rs` (`md_sync!`). If you change one surface, change the
   other, and review `/site/<host>.md` alongside the browser page.
2. **Classes belong in `recipe.rs`.** Components use Tailwind utilities via
   recipe constants; run `proa run dev` and the pipeline recompiles
   `public/styles.css` from `styles/input.css`. New colors go in the
   `@theme` block as tokens, not as hex literals in markup.
3. **Interactivity is an rsjs island only when it needs a typed browser
   API** (clipboard, signals, dialogs). Everything else is server-rendered
   or lives in `public/origin.js` as progressive enhancement.
4. **Data flows through the loader.** Panes request one shared
   `ripestat:dossier:<query>` key; the resolver collapses a whole render
   into one upstream fan-out and the TTL cache serves reloads. Never fetch
   from a component.
5. **Before you finish:** `proa fmt`, `proa lint`, `proa run build`. Intentional
   allocations need a `// proa-perf-ok: reason` marker; the lint fails the
   build on unannotated warnings.

## Full documentation for agents

Fetch these as plain text — they are written to be read by tooling:

- `https://proa.so/llms-full.txt` — the complete Proa framework docs
- `https://ui.proa.so/llms-full.txt` — the complete proa-ui component docs

To add a catalog component: `proa ui add <name>` vendors its source into
`src/components/<name>/` where you own it.

---

Package: `{package}`
"#
    )
}

pub fn manifest(package: &str) -> String {
    let proa = super::super::scaffold_version("proa");
    let proa_fonts = super::super::scaffold_version("proa_fonts");
    let proa_fonts_macros = super::super::scaffold_version("proa_fonts_macros");
    let proa_fonts_build = super::super::scaffold_version("proa_fonts_build");

    format!(
        r#"[package]
name = "{package}"
version = "0.1.0"
edition = "2021"
rust-version = "1.98"
description = "ORIGIN: a live routing atlas built with Proa and RIPE data"

[dependencies]
proa = {{ version = "{proa}", features = ["axum", "actions", "rt-tokio"] }}
anyhow = {{ version = "1" }}
axum = {{ version = "0.8.9" }}
const_format = {{ version = "0.2" }}
heapless = {{ version = "0.9.4" }}
proa_fonts = {{ version = "{proa_fonts}" }}
proa_fonts_macros = {{ version = "{proa_fonts_macros}" }}
reqwest = {{ version = "0.13.5", features = ["json"] }}
serde = {{ version = "1", features = ["derive"] }}
serde_json = {{ version = "1" }}
thiserror = {{ version = "2" }}
tokio = {{ version = "1", features = ["macros", "net", "rt-multi-thread", "time"] }}
tower-http = {{ version = "0.7.1", features = ["fs", "trace"] }}
tracing = {{ version = "0.1" }}
tracing-subscriber = {{ version = "0.3", features = ["env-filter"] }}

[build-dependencies]
proa_fonts_build = {{ version = "{proa_fonts_build}", default-features = false }}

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

#[cfg(test)]
mod tests {
    use super::*;

    /// Every file under `templates/origin/` reaches a generated project, and
    /// each vendored entry holds the bytes of the file it is named after.
    #[test]
    fn every_template_file_is_scaffolded_verbatim() {
        let template = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("src/site_scaffold/templates/origin");
        let planned: std::collections::BTreeSet<_> = SOURCE_FILES
            .iter()
            .map(|(path, _)| *path)
            .chain(VENDORED_FILES.iter().map(|(path, _)| *path))
            .collect();
        for entry in walkdir::WalkDir::new(&template)
            .into_iter()
            .filter_entry(|entry| !entry.file_name().to_string_lossy().starts_with('.'))
        {
            let entry = entry.unwrap();
            if !entry.file_type().is_file() {
                continue;
            }
            let relative = entry.path().strip_prefix(&template).unwrap();
            let relative = relative.to_str().unwrap().replace('\\', "/");
            assert!(
                planned.contains(relative.as_str()),
                "`templates/origin/{relative}` is never written to a generated project"
            );
        }
        for (path, bytes) in VENDORED_FILES {
            assert_eq!(
                std::fs::read(template.join(path)).unwrap(),
                *bytes,
                "{path} does not match its template file"
            );
        }
    }

    #[test]
    fn crate_ident_replaces_hyphens() {
        assert_eq!(crate_ident("origin-demo"), "origin_demo");
        assert_eq!(
            render_source("use __CRATE_IDENT__::app;", "origin_demo"),
            "use origin_demo::app;"
        );
    }
}
