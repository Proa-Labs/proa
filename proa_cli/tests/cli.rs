// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

//! End-to-end tests for the `proa` binary: exit codes, output formats, and
//! the fmt/lint/check/config command surface.

mod support;

use std::fs;
use std::path::Path;
#[cfg(unix)]
use std::process::Stdio;
use std::process::{Command, Output};

fn proa(args: &[&str], dir: &Path) -> Output {
    support::cli(env!("CARGO_BIN_EXE_proa"))
        .args(args)
        .current_dir(dir)
        .output()
        .expect("run proa binary")
}

#[cfg(unix)]
fn proa_without_tailwind(args: &[&str], dir: &Path) -> Output {
    proa_with_path(args, dir, "/usr/bin:/bin")
}

#[cfg(unix)]
fn proa_with_path(args: &[&str], dir: &Path, path: &str) -> Output {
    support::cli(env!("CARGO_BIN_EXE_proa"))
        .args(args)
        .current_dir(dir)
        .env("PATH", path)
        .stdin(Stdio::null())
        .output()
        .expect("run proa binary without tailwindcss on PATH")
}

fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

const CANONICAL_SOURCE: &str = r#"fn render() {
    html_sync! {
        <div class="card">"hi"</div>
    }
}
"#;

const NONCANONICAL_SOURCE: &str = r#"fn render() {
    html_sync! { <div   class="card">"hi"</div> }
}
"#;

#[cfg(unix)]
#[test]
fn new_site_noninteractive_uses_the_bundled_prebuilt_stylesheet() {
    let temp = tempfile::tempdir().unwrap();
    let output = proa_without_tailwind(&["new", "site", "demo", "--no-git"], temp.path());

    assert!(output.status.success(), "{}", stderr(&output));
    assert!(!stderr(&output).contains("Tailwind CSS CLI v4 was not found on PATH"));
    assert!(temp.path().join("demo/styles/input.css").exists());
    assert!(temp.path().join("demo/public/styles.css").exists());
    let app = temp.path().join("demo");
    let authored = fs::read_to_string(app.join("proa.config.rs")).unwrap();
    assert!(authored.contains("application: Some(proa::config::ApplicationConfig"));
    assert!(authored.contains("database: Some(proa::config::DatabaseConfig"));
    assert!(!authored.contains("json!"));
    assert!(!authored.contains(".into()"));
    let added = proa(&["add", "docs", "--yes"], &app);
    assert!(added.status.success(), "{}", stderr(&added));
    assert_eq!(
        fs::read_to_string(app.join("proa.config.rs")).unwrap(),
        authored
    );
    assert!(app.join("src/docs/index.md").is_file());
    let lock: serde_json::Value =
        serde_json::from_slice(&fs::read(app.join("proa.lock.json")).unwrap()).unwrap();
    assert!(lock["scaffold"]["capabilities"]
        .as_array()
        .unwrap()
        .iter()
        .any(|item| item["id"] == "content:docs"));
    let effective = proa(&["config", "show"], &app);
    assert!(effective.status.success(), "{}", stderr(&effective));
    let config: serde_json::Value = serde_json::from_str(&stdout(&effective)).unwrap();
    assert_eq!(config["application"]["binary"], "demo");
    assert_eq!(config["scripts"]["dev"], "proa dev");
    assert_eq!(config["scripts"]["build"], "proa build");
    assert_eq!(config["database"]["driver"], "sqlite");
    assert_eq!(config["build"]["assets"][0]["kind"], "tailwind");
    assert_eq!(
        config["registries"],
        serde_json::json!({"@proa": "https://ui.proa.so/r/{name}.json"})
    );
}

#[cfg(unix)]
#[test]
fn adding_markdown_changes_page_scaffolding_without_rewriting_config() {
    let temp = tempfile::tempdir().unwrap();
    let generated = proa(
        &["new", "site", "demo", "--template", "minimal", "--no-git"],
        temp.path(),
    );
    assert!(generated.status.success(), "{}", stderr(&generated));
    let root = temp.path().join("demo");
    let before = fs::read(root.join("proa.config.rs")).unwrap();
    let unavailable = proa(&["generate", "page", "about", "--markdown"], &root);
    assert!(!unavailable.status.success());
    assert!(stderr(&unavailable).contains("proa add representation markdown"));
    let added = proa(&["add", "representation", "markdown", "--yes"], &root);
    assert!(added.status.success(), "{}", stderr(&added));
    let page = proa(&["generate", "page", "about"], &root);
    assert!(page.status.success(), "{}", stderr(&page));
    let router = fs::read_to_string(root.join("src/app/mod.rs")).unwrap();
    assert!(router.contains(r#".page("/about", about::AboutPage)"#));
    assert!(router.contains(r#".page_html("/", home::HomePage)"#));
    let routes = proa(&["site", "routes", "--json"], &root);
    assert!(routes.status.success(), "{}", stderr(&routes));
    assert!(stdout(&routes).contains("/about.md"));
    assert!(!stdout(&routes).contains("/index.md"));
    assert_eq!(fs::read(root.join("proa.config.rs")).unwrap(), before);
}

/// `src/layouts/root.rs` as `proa new site` wrote it before sites used the
/// managed head: the layout takes the page title and writes `<title>` itself.
const LEGACY_ROOT_LAYOUT: &str = r#"// proa:document-root
use std::future::Future;

use proa::html;
use proa::{raw_text_ok, DataLoader, RenderOutcome, WebContext, WebRender, WriteError};

pub struct RootDocument<C> {
    pub title: &'static str,
    pub content: C,
}

impl<L, C> WebRender<L> for RootDocument<C>
where
    L: DataLoader,
    C: WebRender<L> + Send + 'static,
{
    fn render(
        self,
        cx: &mut WebContext<L>,
    ) -> RenderOutcome<impl Future<Output = Result<(), WriteError>>> {
        RenderOutcome::pending(async move {
            let RootDocument { title, content } = self;
            let (favicon, stylesheet) = if cx.request().has_public_assets() {
                ("public/favicon.svg", "public/styles.css")
            } else {
                ("/static/favicon.svg", "/static/styles.css")
            };
            let favicon = cx.url(favicon);
            let stylesheet = cx.url(stylesheet);
            html! {
                <!DOCTYPE html>
                <html lang="en">
                    <head>
                        <meta charset="utf-8" />
                        <meta name="viewport" content="width=device-width, initial-scale=1" />
                        <meta name="color-scheme" content="dark" />
                        <title>{raw_text_ok(title)}</title>
                        <link rel="icon" href={favicon} />
                        <link rel="stylesheet" href={stylesheet} />
                    </head>
                    <body>{content}</body>
                </html>
            }
            .render(cx)
            .resolve()
            .await
        })
    }
}
"#;

/// The blank `src/pages/home.rs` that matches [`LEGACY_ROOT_LAYOUT`].
const LEGACY_HOME_PAGE: &str = r#"use axum::response::IntoResponse;
use proa::axum::RouteResponse;
use proa::{html_sync, DataLoader, WebContext, WebRenderSync, WriteError};

use crate::{error::AppError, layouts::RootDocument};

const READY_HEADING: &str = "Ready.";

#[derive(Debug, Clone, Copy)]
pub struct HomePage;

impl<L: DataLoader> WebRenderSync<L> for HomePage {
    fn render(self, cx: &mut WebContext<L>) -> Result<(), WriteError> {
        html_sync! {
            <main class="blank-page">
                <h1>{READY_HEADING}</h1>
            </main>
        }
        .render(cx)
    }
}

pub async fn handler() -> Result<impl IntoResponse, AppError> {
    let html = RouteResponse::ssr_async(RootDocument {
        title: "Demo",
        content: proa::to_async(HomePage),
    });
    Ok(html)
}
"#;

const MANAGED_HEAD_BUILDER: &str = "        .with_head(proa::HeadConfig::default())\n";

fn new_minimal_site(parent: &Path) -> std::path::PathBuf {
    let new = proa(
        &["new", "site", "demo", "--template", "minimal", "--no-git"],
        parent,
    );
    assert!(new.status.success(), "{}", stderr(&new));
    parent.join("demo")
}

/// Only the old generator inputs are needed. Keep them independent of what
/// the current CLI puts in an app/ project.
fn legacy_minimal_site(parent: &Path) -> std::path::PathBuf {
    let root = new_minimal_site(parent);
    fs::remove_dir_all(root.join("src/app")).unwrap();
    fs::create_dir(root.join("src/pages")).unwrap();
    fs::create_dir(root.join("src/layouts")).unwrap();
    fs::write(root.join("src/pages/mod.rs"), "pub mod home;\n").unwrap();
    fs::write(root.join("src/pages/home.rs"), LEGACY_HOME_PAGE).unwrap();
    fs::write(root.join("src/layouts/mod.rs"), "pub mod root;\n").unwrap();
    fs::write(
        root.join("src/layouts/root.rs"),
        r#"// proa:document-root
impl<L, C> WebRender<L> for RootDocument<C> {
    const ROLE: ComponentRole = ComponentRole::LAYOUT;
    fn render(self, cx: &mut WebContext<L>) { html! { <head>{cx.head()}</head> }; }
}
"#,
    )
    .unwrap();
    fs::write(
        root.join("src/routes.rs"),
        r#"fn router() {
    let (router, metadata) = router_from_spec(vec![
        // proa:route-specs:start
        Route::endpoint("/", get(pages::home::handler)),
        // proa:route-specs:end
    ]);
    let router = router
        .route("/healthz", get(endpoints::health::live))
        // proa:explicit-routes:start
        // proa:explicit-routes:end
        .with_state(state);
    FrameworkBuilder::new()
        .with_head(proa::HeadConfig::default())
        .with_dynamic_routes_and_metadata(router, metadata);
}
"#,
    )
    .unwrap();
    root
}

fn generate(args: &[&str], root: &Path) {
    let output = proa(args, root);
    assert!(output.status.success(), "{}", stderr(&output));
}

#[test]
fn generated_pages_and_documents_follow_a_managed_head_site() {
    let temp = tempfile::tempdir().unwrap();
    let root = legacy_minimal_site(temp.path());
    generate(&["generate", "page", "about"], &root);
    let about = fs::read_to_string(root.join("src/pages/about.rs")).unwrap();
    assert!(about.contains("RouteResponse::ssr_stream("), "{about}");
    assert!(about.contains("ComponentRole::PAGE"), "{about}");
    assert!(about.contains("cx.head_mut().title(\"About\")"), "{about}");
    assert!(!about.contains("title: \"About\""), "{about}");

    generate(
        &[
            "generate",
            "layout",
            "marketing",
            "--document",
            "--replace-root",
        ],
        &root,
    );
    let document = fs::read_to_string(root.join("src/layouts/marketing.rs")).unwrap();
    assert!(document.starts_with("// proa:document-root"), "{document}");
    assert!(
        document.contains("const ROLE: ComponentRole = ComponentRole::LAYOUT;"),
        "{document}"
    );
    assert!(document.contains("{cx.head()}"), "{document}");
    assert!(!document.contains("<title>"), "{document}");
    let previous = fs::read_to_string(root.join("src/layouts/root.rs")).unwrap();
    assert!(
        previous.starts_with("// proa:document-layout"),
        "{previous}"
    );

    // The site's root layout decides, so moving the builder call out of
    // src/routes.rs, or handing the document marker to another layout, keeps
    // generated pages managed.
    let routes = root.join("src/routes.rs");
    let source = fs::read_to_string(&routes).unwrap();
    assert!(source.contains(MANAGED_HEAD_BUILDER), "{source}");
    fs::write(&routes, source.replace(MANAGED_HEAD_BUILDER, "")).unwrap();
    generate(&["generate", "page", "contact"], &root);
    let contact = fs::read_to_string(root.join("src/pages/contact.rs")).unwrap();
    assert!(contact.contains("ComponentRole::PAGE"), "{contact}");
}

#[test]
fn generated_pages_and_documents_follow_an_older_manual_head_site() {
    let temp = tempfile::tempdir().unwrap();
    let root = legacy_minimal_site(temp.path());
    fs::write(root.join("src/layouts/root.rs"), LEGACY_ROOT_LAYOUT).unwrap();
    fs::write(root.join("src/pages/home.rs"), LEGACY_HOME_PAGE).unwrap();
    // A commented-out builder call does not enable the managed head.
    let routes = root.join("src/routes.rs");
    let source = fs::read_to_string(&routes).unwrap();
    assert!(source.contains(MANAGED_HEAD_BUILDER), "{source}");
    fs::write(
        &routes,
        source.replace(
            MANAGED_HEAD_BUILDER,
            "        // .with_head(proa::HeadConfig::default())\n",
        ),
    )
    .unwrap();

    generate(&["generate", "page", "contact"], &root);
    let contact = fs::read_to_string(root.join("src/pages/contact.rs")).unwrap();
    assert!(contact.contains("RouteResponse::ssr_stream("), "{contact}");
    assert!(contact.contains("title: \"Contact\","), "{contact}");
    assert!(!contact.contains("ComponentRole"), "{contact}");

    generate(
        &[
            "generate",
            "layout",
            "marketing",
            "--document",
            "--replace-root",
        ],
        &root,
    );
    let document = fs::read_to_string(root.join("src/layouts/marketing.rs")).unwrap();
    assert!(
        document.contains("<title>{raw_text_ok(self.title)}</title>"),
        "{document}"
    );
    assert!(!document.contains("ComponentRole"), "{document}");
    assert!(!document.contains("cx.head()"), "{document}");
}

/// Rewrite a fresh site into the layout proa-cli 0.2.2 generated: no
/// `src/lib.rs`, and the binary declares every module.
fn make_binary_only(root: &Path) {
    let library = fs::read_to_string(root.join("src/lib.rs")).unwrap();
    let modules: String = library
        .lines()
        .filter_map(|line| line.strip_prefix("pub "))
        .map(|declaration| format!("{declaration}\n"))
        .collect();
    let main = fs::read_to_string(root.join("src/main.rs")).unwrap();
    let import = main
        .lines()
        .find(|line| line.starts_with("use demo::"))
        .expect("the binary imports the library")
        .to_string();
    fs::write(root.join("src/main.rs"), main.replace(&import, &modules)).unwrap();
    fs::remove_file(root.join("src/lib.rs")).unwrap();
}

#[test]
fn generators_and_capabilities_follow_where_a_site_declares_its_modules() {
    let temp = tempfile::tempdir().unwrap();
    for binary_only in [false, true] {
        let parent = temp
            .path()
            .join(if binary_only { "earlier" } else { "current" });
        fs::create_dir(&parent).unwrap();
        let root = new_minimal_site(&parent);
        if binary_only {
            make_binary_only(&root);
        }
        let main = fs::read(root.join("src/main.rs")).unwrap();
        let library = fs::read(root.join("src/lib.rs")).ok();
        assert_eq!(library.is_none(), binary_only);

        generate(&["generate", "page", "about"], &root);
        generate(
            &[
                "generate",
                "endpoint",
                "status",
                "--method",
                "get",
                "--response",
                "json",
            ],
            &root,
        );
        generate(&["generate", "component", "notice"], &root);
        generate(&["site", "check"], &root);
        let routes = proa(&["site", "routes"], &root);
        assert!(routes.status.success(), "{}", stderr(&routes));
        assert!(stdout(&routes).contains("/about"), "{}", stdout(&routes));
        assert!(stdout(&routes).contains("/status"), "{}", stdout(&routes));

        // The database capability leaves the module declaration to the
        // author and says where this site keeps them.
        let added = proa(&["add", "database", "sqlite", "--yes"], &root);
        assert!(added.status.success(), "{}", stderr(&added));
        let declaration = if binary_only {
            "add `mod db;` to `src/main.rs`"
        } else {
            "add `pub mod db;` to `src/lib.rs`"
        };
        assert!(stderr(&added).contains(declaration), "{}", stderr(&added));
        let checked = proa(&["site", "check"], &root);
        assert!(checked.status.success(), "{}", stderr(&checked));
        assert!(
            stderr(&checked).contains(declaration),
            "{}",
            stderr(&checked)
        );

        // No command rewrote or created the crate roots.
        assert_eq!(fs::read(root.join("src/main.rs")).unwrap(), main);
        assert_eq!(fs::read(root.join("src/lib.rs")).ok(), library);
    }
}

#[test]
fn generate_page_reuses_one_section_layout_for_sibling_routes() {
    let temp = tempfile::tempdir().unwrap();
    let root = new_minimal_site(temp.path());
    generate(&["add", "representation", "markdown", "--yes"], &root);
    for name in ["workspace", "public"] {
        generate(&["generate", "layout", name, "--section"], &root);
    }
    let app = root.join("src/app");
    let router = app.join("mod.rs");
    let register = |path, layout, flag| {
        generate(&["generate", "page", path, "--layout", layout, flag], &root);
    };
    register("issues", "workspace", "--markdown");
    register("news", "public", "--no-markdown");
    let before = fs::read(&router).unwrap();
    register("issues/{id}", "workspace", "--dry-run");
    assert_eq!(fs::read(&router).unwrap(), before);
    assert!(!app.join("issues_id.rs").exists());
    register("issues/{id}", "workspace", "--markdown");
    register("archive", "workspace", "--no-markdown");
    let source = fs::read_to_string(&router).unwrap();
    let workspace = ".layout(workspace_layout::WorkspaceLayout)";
    assert_eq!(source.matches(workspace).count(), 1, "{source}");
    let group = source
        .split_once(workspace)
        .unwrap()
        .0
        .rsplit_once("Router::new()")
        .unwrap()
        .1;
    assert!(group.contains(r#".page("/issues", issues::IssuesPage)"#));
    assert!(group.contains(r#".page("/issues/{id}", issues_id::IssuesIdPage)"#));
    assert!(group.contains(r#".page_html("/archive", archive::ArchivePage)"#));
    assert!(!group.contains("/news"));
    assert_eq!(
        source
            .matches(".layout(public_layout::PublicLayout)")
            .count(),
        1
    );
    generate(&["site", "check"], &root);
    let listed = proa(&["site", "routes", "--json"], &root);
    assert!(listed.status.success(), "{}", stderr(&listed));
    let routes: Vec<serde_json::Value> = serde_json::from_slice(&listed.stdout).unwrap();
    assert!(routes.iter().any(|r| r["path"] == "/issues/{id}/index.md"));
    assert!(!routes.iter().any(|r| r["path"] == "/archive.md"));
    let duplicate = proa(
        &[
            "generate",
            "page",
            "issues/{other}",
            "--layout",
            "workspace",
        ],
        &root,
    );
    assert!(!duplicate.status.success());
    assert!(!app.join("issues_other.rs").exists());
    assert_eq!(fs::read_to_string(&router).unwrap(), source);

    // Older generators emitted a separate group for each page.
    let split = source.replace(".layout(public_layout::PublicLayout)", workspace);
    fs::write(&router, &split).unwrap();
    let ambiguous = proa(
        &["generate", "page", "history", "--layout", "workspace"],
        &root,
    );
    assert!(!ambiguous.status.success());
    assert!(stderr(&ambiguous).contains("without `--layout`"));
    assert!(!app.join("history.rs").exists());
    assert_eq!(fs::read_to_string(&router).unwrap(), split);
}

#[test]
fn app_generators_register_pages_layouts_and_endpoints_in_one_router() {
    let temp = tempfile::tempdir().unwrap();
    let root = new_minimal_site(temp.path());
    let router = root.join("src/app/mod.rs");
    let before = fs::read(&router).unwrap();
    generate(&["generate", "page", "about", "--dry-run", "--json"], &root);
    assert_eq!(fs::read(&router).unwrap(), before);
    assert!(!root.join("src/app/about.rs").exists());
    generate(&["generate", "page", "about"], &root);
    generate(&["generate", "layout", "docs", "--section"], &root);
    generate(&["add", "representation", "markdown", "--yes"], &root);
    generate(
        &["generate", "page", "guide/:slug", "--layout", "docs"],
        &root,
    );
    generate(
        &[
            "generate",
            "endpoint",
            "api/contact",
            "--method",
            "post",
            "--response",
            "json",
        ],
        &root,
    );
    let source = fs::read_to_string(&router).unwrap();
    assert!(source.contains(r#".page_html("/about", about::AboutPage)"#));
    let imports = source.find("use axum").unwrap();
    for name in ["about", "guide_slug", "docs_layout"] {
        let declaration = format!("pub mod {name};");
        assert!(source[..imports].contains(&declaration), "{source}");
        assert_eq!(source.matches(&declaration).count(), 1);
    }
    assert!(source.contains(r#".page("/guide/{slug}", guide_slug::GuideSlugPage)"#));
    assert!(source.contains(".layout(docs_layout::DocsLayout)"));
    assert!(source.contains("axum::routing::post(endpoints::api_contact::handler)"));
    let guide = fs::read_to_string(root.join("src/app/guide_slug.rs")).unwrap();
    assert!(guide.contains("fn render_head(") && guide.contains("fn render_md("));
    for old in [
        "ComponentRole",
        "fn handler",
        "RouteResponse",
        "MarkdownAlternate",
    ] {
        assert!(!guide.contains(old), "{guide}");
    }
    generate(&["site", "check"], &root);
    let listed = proa(&["site", "routes", "--json"], &root);
    assert!(listed.status.success(), "{}", stderr(&listed));
    let routes: Vec<serde_json::Value> = serde_json::from_slice(&listed.stdout).unwrap();
    assert!(routes
        .iter()
        .any(|r| r["path"] == "/guide/{slug}/index.md" && r["kind"] == "representation"));
    assert!(!routes.iter().any(|r| r["path"] == "/about.md"));
    assert!(routes
        .iter()
        .any(|r| r["path"] == "/api/contact" && r["method"] == "POST"));
    assert!(routes
        .iter()
        .all(|r| root.join(r["file"].as_str().unwrap()).is_file()));
    let inspected = proa(&["site", "inspect", "/guide/{slug}", "--json"], &root);
    assert!(inspected.status.success(), "{}", stderr(&inspected));
    let details: serde_json::Value = serde_json::from_slice(&inspected.stdout).unwrap();
    assert_eq!(details["markdownTrait"], "MdRenderSync");
    assert_eq!(
        Path::new(details["source"].as_str().unwrap()),
        Path::new("src/app/guide_slug.rs")
    );
    assert!(details.get("additionalHandlers").is_none());

    let combined = source.replace(
        "axum::routing::post(endpoints::api_contact::handler)",
        "get(endpoints::health::live).post(endpoints::api_contact::handler)",
    );
    fs::write(&router, combined).unwrap();
    let inspect = proa(&["site", "inspect", "/api/contact", "--json"], &root);
    assert!(inspect.status.success(), "{}", stderr(&inspect));
    let details: serde_json::Value = serde_json::from_slice(&inspect.stdout).unwrap();
    assert_eq!(details["method"], "GET");
    let other = &details["additionalHandlers"][0];
    assert_eq!(other["method"], "POST");
    assert_eq!(
        Path::new(other["source"].as_str().unwrap()),
        Path::new("src/endpoints/api_contact.rs")
    );
    let plain = proa(&["site", "inspect", "/api/contact"], &root);
    assert!(stdout(&plain).contains("GET /api/contact"));
    assert!(stdout(&plain).contains("POST /api/contact"));

    let shared = source.replace("/api/contact", "/guide/{slug}");
    fs::write(&router, shared).unwrap();
    let inspect = proa(&["site", "inspect", "/guide/{slug}", "--json"], &root);
    assert!(inspect.status.success(), "{}", stderr(&inspect));
    let details: serde_json::Value = serde_json::from_slice(&inspect.stdout).unwrap();
    assert_eq!(details["method"], "GET");
    assert_eq!(details["kind"], "page");
    assert_eq!(details["markdownTrait"], "MdRenderSync");
    assert_eq!(details["additionalHandlers"][0]["method"], "POST");

    generate(
        &[
            "generate",
            "layout",
            "custom",
            "--document",
            "--replace-root",
        ],
        &root,
    );
    let doc = fs::read_to_string(root.join("src/app/custom_document.rs")).unwrap();
    assert!(doc.starts_with("// proa:document-root") && doc.contains("{cx.head()}"));
    assert!(doc.contains("WebRender<L> for CustomDocument<C>") && !doc.contains("ComponentRole"));
    assert!(!root.join("src/routes.rs").exists());
    assert!(!root.join("src/pages").exists());
}

#[test]
fn section_layout_and_page_can_share_a_name_without_overwriting_modules() {
    let temp = tempfile::tempdir().unwrap();
    let root = new_minimal_site(temp.path());
    // Even a partly migrated project with an older document shell needs
    // section wrappers that work with .layout() in the new router.
    fs::create_dir(root.join("src/layouts")).unwrap();
    fs::write(root.join("src/layouts/root.rs"), LEGACY_ROOT_LAYOUT).unwrap();
    generate(&["generate", "layout", "docs", "--section"], &root);
    generate(
        &["generate", "layout", "docs", "--section", "--force"],
        &root,
    );
    let router = fs::read_to_string(root.join("src/app/mod.rs")).unwrap();
    assert_eq!(router.matches("pub mod docs_layout;").count(), 1);
    fs::remove_dir_all(root.join("src/layouts")).unwrap();
    fs::rename(root.join("public/styles.css"), root.join("public/site.css")).unwrap();
    let document = root.join("src/app/document.rs");
    fs::write(
        &document,
        fs::read_to_string(&document)
            .unwrap()
            .replace("styles.css", "site.css"),
    )
    .unwrap();
    generate(&["site", "check"], &root);
    generate(&["generate", "page", "docs", "--layout", "docs"], &root);
    let app = root.join("src/app");
    assert!(app.join("docs.rs").is_file() && app.join("docs_layout.rs").is_file());
    generate(&["generate", "page", "state"], &root);
    assert!(app.join("state_page.rs").is_file());
    let before = fs::read(app.join("mod.rs")).unwrap();
    for name in ["docs/inner", "endpoints/sidebar", "state/table"] {
        let result = proa(&["generate", "layout", name, "--section"], &root);
        assert!(!result.status.success(), "{name}");
    }
    assert_eq!(fs::read(app.join("mod.rs")).unwrap(), before);
    assert!(!app.join("docs/mod.rs").exists());
    generate(&["generate", "layout", "shop/cart", "--section"], &root);
    generate(
        &["generate", "page", "orders", "--layout", "shop/cart"],
        &root,
    );
    assert!(app.join("shop/cart_layout.rs").is_file());
    let nested = fs::read(app.join("shop/mod.rs")).unwrap();
    let section = fs::read(app.join("docs_layout.rs")).unwrap();
    generate(&["generate", "page", "shop"], &root);
    generate(&["generate", "page", "docs/layout"], &root);
    let router = fs::read_to_string(app.join("mod.rs")).unwrap();
    assert!(router.contains(r#".page_html("/shop", shop_page::ShopPage)"#));
    assert!(router.contains(r#".page_html("/docs/layout", docs_layout_page::DocsLayoutPage)"#));
    assert_eq!(fs::read(app.join("shop/mod.rs")).unwrap(), nested);
    assert_eq!(fs::read(app.join("docs_layout.rs")).unwrap(), section);
    assert!(!app.join("shop.rs").exists());
    generate(&["site", "check"], &root);
    // A second collision must leave the router and both existing files alone.
    fs::write(app.join("team.rs"), "pub struct Team;").unwrap();
    fs::write(app.join("team_page.rs"), "pub struct TeamPage;").unwrap();
    let failed = proa(&["generate", "page", "team"], &root);
    assert!(!failed.status.success() && stderr(&failed).contains("team_page"));
    assert_eq!(fs::read_to_string(app.join("mod.rs")).unwrap(), router);
    assert_eq!(
        fs::read_to_string(app.join("team.rs")).unwrap(),
        "pub struct Team;"
    );
    assert_eq!(
        fs::read_to_string(app.join("team_page.rs")).unwrap(),
        "pub struct TeamPage;"
    );
    generate(
        &[
            "generate",
            "layout",
            "shell",
            "--document",
            "--replace-root",
        ],
        &root,
    );
    let result = proa(&["generate", "page", "offers", "--layout", "shell"], &root);
    assert!(!result.status.success() && !app.join("offers.rs").exists());
    let result = proa(&["generate", "layout", "shop", "--section"], &root);
    assert!(result.status.success(), "{}", stderr(&result));
    let legacy_parent = temp.path().join("legacy");
    fs::create_dir(&legacy_parent).unwrap();
    let old = legacy_minimal_site(&legacy_parent);
    let result = proa(&["generate", "page", "news", "--layout", "docs"], &old);
    assert!(!result.status.success() && stderr(&result).contains("--layout"));
    assert!(!old.join("src/pages/news.rs").exists());
}

#[test]
fn route_reports_deduplicate_after_resolving_unknown_handler_files() {
    let temp = tempfile::tempdir().unwrap();
    let root = new_minimal_site(temp.path());
    let router = root.join("src/app/mod.rs");
    fs::write(
        &router,
        r#"
        fn router() {
            let site = Router::new().page_html("/", Home);
            if configured() {
                site.route("/send", get(crate::handlers::live::form))
            } else {
                site.route("/send", get(crate::handlers::local::form))
            }
        }
    "#,
    )
    .unwrap();
    let listed = proa(&["site", "routes", "--json"], &root);
    assert!(listed.status.success(), "{}", stderr(&listed));
    let routes: serde_json::Value = serde_json::from_slice(&listed.stdout).unwrap();
    let send: Vec<_> = routes
        .as_array()
        .unwrap()
        .iter()
        .filter(|route| route["path"] == "/send")
        .collect();
    assert_eq!(send.len(), 1);
    assert_eq!(
        Path::new(send[0]["file"].as_str().unwrap()),
        Path::new("src/app/mod.rs")
    );
}

#[test]
fn reassigned_router_reserves_only_the_mounted_page_before_writing_files() {
    let temp = tempfile::tempdir().unwrap();
    let root = new_minimal_site(temp.path());
    let router = root.join("src/app/mod.rs");
    let source = fs::read_to_string(&router).unwrap().replace(
        "let router = Router::new()",
        r#"let mut blog = Router::new().page_html("/one", home::HomePage);
    blog = blog.page_html("/two", home::HomePage);
    let router = Router::new().nest("/blog", blog)"#,
    );
    fs::write(&router, &source).unwrap();
    let result = proa(&["generate", "page", "blog/two", "--no-markdown"], &root);
    assert!(
        !result.status.success(),
        "a duplicate GET route would break startup"
    );
    assert!(stderr(&result).contains("already registered: /blog/two"));
    assert_eq!(fs::read_to_string(&router).unwrap(), source);
    assert!(!root.join("src/app/blog_two.rs").exists());
    generate(&["generate", "page", "two", "--no-markdown"], &root);
}

#[test]
fn generators_leave_navigation_routes_to_the_page_router() {
    let temp = tempfile::tempdir().unwrap();
    let root = new_minimal_site(temp.path());
    let router = root.join("src/app/mod.rs");
    let before = fs::read(&router).unwrap();
    let result = proa(
        &["generate", "page", ".proa-layout", "--no-markdown"],
        &root,
    );
    assert!(!result.status.success());
    assert!(stderr(&result).contains("already registered: /.proa-layout"));
    assert_eq!(fs::read(&router).unwrap(), before);
    assert!(!root.join("src/app/proa_layout.rs").exists());

    // The inverse order is also unsafe. A new page would register an extra
    // GET route on top of this endpoint, even with Markdown turned off.
    generate(
        &[
            "generate",
            "endpoint",
            "shop/.proa-layout",
            "--method",
            "get",
            "--response",
            "json",
        ],
        &root,
    );
    let before = fs::read(&router).unwrap();
    let result = proa(&["generate", "page", "shop", "--no-markdown"], &root);
    assert!(!result.status.success());
    assert!(stderr(&result).contains("already registered: /shop/.proa-layout"));
    assert_eq!(fs::read(&router).unwrap(), before);
    assert!(!root.join("src/app/shop.rs").exists());
}

#[test]
fn app_generator_rejects_conflicts_and_missing_markers_without_partial_files() {
    let temp = tempfile::tempdir().unwrap();
    let root = new_minimal_site(temp.path());
    generate(&["add", "representation", "markdown", "--yes"], &root);
    generate(&["generate", "page", "blog/{slug}"], &root);
    let router = root.join("src/app/mod.rs");
    let before = fs::read_to_string(&router).unwrap();
    let modules = root.join("src/endpoints/mod.rs");
    let modules_before = fs::read(&modules).unwrap();
    for path in [
        "healthz",
        "blog/{id}",
        "blog/{id}/index.md",
        "blog/{id}/.proa-layout",
    ] {
        let result = proa(
            &[
                "generate",
                "endpoint",
                path,
                "--method",
                "get",
                "--response",
                "json",
            ],
            &root,
        );
        assert!(!result.status.success(), "{path}");
        assert!(
            stderr(&result).contains("already registered"),
            "{}",
            stderr(&result)
        );
        assert_eq!(fs::read(&modules).unwrap(), modules_before);
    }
    let wildcard = proa(&["generate", "page", "files/*path"], &root);
    assert!(!wildcard.status.success() && stderr(&wildcard).contains("--no-markdown"));
    assert_eq!(fs::read_to_string(&router).unwrap(), before);
    let missing = before.replace("// proa:pages:end", "");
    fs::write(&router, &missing).unwrap();
    let result = proa(&["generate", "page", "about"], &root);
    assert!(!result.status.success() && stderr(&result).contains("ownership marker"));
    assert_eq!(fs::read_to_string(&router).unwrap(), missing);
    assert!(!root.join("src/app/about.rs").exists());
}

#[test]
fn legacy_route_generators_reject_collisions_before_writing_files() {
    let temp = tempfile::tempdir().unwrap();
    let root = legacy_minimal_site(temp.path());
    let added = proa(&["add", "representation", "markdown", "--yes"], &root);
    assert!(added.status.success(), "{}", stderr(&added));
    let endpoint = |path: &str| {
        proa(
            &[
                "generate",
                "endpoint",
                path,
                "--method",
                "get",
                "--response",
                "json",
            ],
            &root,
        )
    };
    let routes = root.join("src/routes.rs");
    let source = fs::read_to_string(&routes).unwrap();
    let source = format!(
        "// Accept a literal \" in the query.\n{source}\n//        Route::endpoint(\"/about\", get(pages::about::handler)),\n"
    );
    fs::write(&routes, &source).unwrap();

    let endpoints = root.join("src/endpoints/mod.rs");
    let modules_before = fs::read(&endpoints).unwrap();
    let duplicate = endpoint("healthz");
    assert!(!duplicate.status.success());
    assert!(
        stderr(&duplicate).contains("already registered: /healthz"),
        "{}",
        stderr(&duplicate)
    );
    assert_eq!(fs::read_to_string(&routes).unwrap(), source);
    assert_eq!(fs::read(endpoints).unwrap(), modules_before);
    assert!(!root.join("src/endpoints/healthz.rs").exists());

    let alias = endpoint("about.md");
    assert!(alias.status.success(), "{}", stderr(&alias));
    let pages = root.join("src/pages/mod.rs");
    let routes_before = fs::read(&routes).unwrap();
    let pages_before = fs::read(&pages).unwrap();
    let duplicate = proa(&["generate", "page", "about"], &root);
    assert!(!duplicate.status.success());
    assert!(
        stderr(&duplicate).contains("already registered: /about.md"),
        "{}",
        stderr(&duplicate)
    );
    assert_eq!(fs::read(&routes).unwrap(), routes_before);
    assert_eq!(fs::read(pages).unwrap(), pages_before);
    assert!(!root.join("src/pages/about.rs").exists());

    let html = proa(&["generate", "page", "about", "--no-markdown"], &root);
    assert!(html.status.success(), "{}", stderr(&html));
    assert!(fs::read_to_string(&routes)
        .unwrap()
        .lines()
        .any(|line| line.trim() == r#"Route::endpoint("/about", get(pages::about::handler)),"#));

    // Axum 0.8 cannot mount a literal suffix after a capture. A legacy
    // page handles the suffix inside its single {slug} route.
    let alias = endpoint("blog/{slug}.md");
    assert!(!alias.status.success(), "{}", stdout(&alias));
    assert!(stderr(&alias).contains("invalid route path"));
    assert!(!root.join("src/endpoints/blog_slug_md.rs").exists());
    let captured = proa(&["generate", "page", "blog/:slug"], &root);
    assert!(captured.status.success(), "{}", stderr(&captured));
    let source = fs::read_to_string(routes).unwrap();
    assert!(!source.contains(r#""/blog/{slug}.md""#));
    assert!(source.contains(
        r#"Route::endpoint("/blog/{slug}", get(pages::blog_slug::handler_with_markdown_alias))"#
    ));
}

#[cfg(unix)]
#[test]
fn new_site_dry_run_never_checks_or_installs_tailwind() {
    let temp = tempfile::tempdir().unwrap();
    let output = proa_without_tailwind(
        &["new", "site", "demo", "--dry-run", "--json", "--no-git"],
        temp.path(),
    );

    assert!(output.status.success(), "{}", stderr(&output));
    assert!(!stderr(&output).contains("Tailwind CSS CLI v4 was not found"));
    assert!(stdout(&output).contains("\"operationId\": \"site.create\""));
    assert!(stdout(&output).contains("\"plannedFilesystemOperations\""));
    assert!(!temp.path().join("demo").exists());
}

#[test]
fn fmt_check_exits_nonzero_and_prints_diff_on_drift() {
    let temp = tempfile::tempdir().unwrap();
    fs::write(temp.path().join("page.rs"), NONCANONICAL_SOURCE).unwrap();

    let output = proa(&["fmt", "--check", "page.rs"], temp.path());
    assert!(!output.status.success());
    assert!(
        stdout(&output).contains("-    html_sync! { <div   class=\"card\">\"hi\"</div> }"),
        "expected a unified diff on stdout:\n{}",
        stdout(&output)
    );
    let message = stderr(&output);
    assert_eq!(message.matches("Proa macro formatting differs").count(), 1);
    assert!(message.contains("warning[format]:"));
    assert!(message.contains("--> page.rs:"));
    assert!(message.contains("^^^^^^^^^"));
    assert!(message.contains("= help:"));
    assert!(!stderr(&output).contains('✓'));
}

#[test]
fn check_and_fmt_report_each_invalid_template_once_in_source_order() {
    let temp = tempfile::tempdir().unwrap();
    let source = r#"fn page() {
    let _ = html_sync! { <p>"A"</span> }; let _ = html! { <h2>"B"</h3> };
    let _ = md_sync! { "Hello {name" };
}"#;
    let file = temp.path().join("page.rs");
    fs::write(&file, source).unwrap();
    for args in [
        &["check", "page.rs"][..],
        &["lint", "page.rs"],
        &["fmt", "--check", "--verify", "page.rs"],
        &["fmt", "page.rs"],
    ] {
        let output = proa(args, temp.path());
        let message = stderr(&output);
        assert!(!output.status.success());
        assert_eq!(
            message.matches("error[parse/template]").count(),
            3,
            "{args:?}: {message}"
        );
        assert!(!message.contains("format/verify"), "{message}");
        let mut blocks = message.split("\n\n");
        for (line, name) in [(2, "span"), (2, "h3"), (3, "\"Hello {name\"")] {
            let text = source.lines().nth(line - 1).unwrap();
            let column = text.find(name).unwrap() + 1;
            let block = blocks.next().unwrap();
            assert!(
                block.contains(&format!("--> page.rs:{line}:{column}\n")),
                "{message}"
            );
            assert!(block.contains(&format!("\n{line} | {text}\n")));
            assert!(
                block.contains(&format!(
                    "\n  | {}{}",
                    " ".repeat(column - 1),
                    "^".repeat(name.len())
                )),
                "{message}"
            );
        }
        assert!(message.contains("expected `</h2>`, found `</h3>`"));
        assert_eq!(fs::read_to_string(&file).unwrap(), source);
    }
}

#[test]
fn check_prefers_specific_format_help_and_keeps_failures_in_skipped_test_code() {
    let temp = tempfile::tempdir().unwrap();
    fs::write(temp.path().join("page.rs"), NONCANONICAL_SOURCE).unwrap();
    fs::write(
        temp.path().join("tests.rs"),
        "fn f() { html_sync! {<p></span>} }",
    )
    .unwrap();
    let output = proa(&["check", "page.rs", "tests.rs"], temp.path());
    let text = stderr(&output);
    assert!(!output.status.success());
    assert_eq!(text.matches("error[parse/template]").count(), 1, "{text}");
    assert_eq!(text.matches("warning[format").count(), 1, "{text}");
    assert!(!text.contains("info[format/macro-body]"), "{text}");
    assert!(text.contains("--> tests.rs:1:"));
    assert!(text.contains("--> page.rs:"));
    assert!(!text.contains("page.rs:1:1:"));
}

#[test]
fn fmt_rewrites_then_check_passes() {
    let temp = tempfile::tempdir().unwrap();
    fs::write(temp.path().join("page.rs"), NONCANONICAL_SOURCE).unwrap();

    let rewrite = proa(&["fmt", "page.rs"], temp.path());
    assert!(rewrite.status.success(), "{}", stderr(&rewrite));
    assert_eq!(stderr(&rewrite).trim(), "✓ Formatted 1 file");

    let check = proa(&["fmt", "--check", "page.rs"], temp.path());
    assert!(check.status.success(), "{}", stderr(&check));
}

#[test]
fn fmt_check_passes_on_canonical_source() {
    let temp = tempfile::tempdir().unwrap();
    fs::write(temp.path().join("page.rs"), CANONICAL_SOURCE).unwrap();

    let output = proa(&["fmt", "--check", "page.rs"], temp.path());
    assert!(output.status.success(), "{}", stderr(&output));
}

#[test]
fn human_checks_report_the_number_of_selected_rust_files() {
    let temp = tempfile::tempdir().unwrap();
    let src = temp.path().join("src");
    fs::create_dir_all(src.join("pages")).unwrap();
    fs::write(src.join("lib.rs"), CANONICAL_SOURCE).unwrap();
    fs::write(src.join("pages/index.rs"), CANONICAL_SOURCE).unwrap();
    fs::write(src.join("input.css"), "body {}").unwrap();

    let fmt = proa(&["fmt", "--check", "--verify", "src"], temp.path());
    assert!(fmt.status.success(), "{}", stderr(&fmt));
    assert!(fmt.stdout.is_empty());
    assert_eq!(stderr(&fmt).trim(), "✓ Verified formatting in 2 files");

    let lint = proa(&["lint", "src", "--deny", "warnings"], temp.path());
    assert!(lint.status.success(), "{}", stderr(&lint));
    assert!(lint.stdout.is_empty());
    assert_eq!(
        stderr(&lint).trim(),
        "✓ No lint errors or warnings in 2 files"
    );

    let annotations = proa(&["lint", "src", "--github"], temp.path());
    assert!(annotations.status.success());
    assert!(annotations.stdout.is_empty() && annotations.stderr.is_empty());
}

#[test]
fn lint_counts_only_the_files_it_checks() {
    let temp = tempfile::tempdir().unwrap();
    for dir in ["src", "tests"] {
        fs::create_dir(temp.path().join(dir)).unwrap();
        fs::write(temp.path().join(dir).join("page.rs"), CANONICAL_SOURCE).unwrap();
    }

    let mixed = proa(&["lint", "src", "tests"], temp.path());
    assert!(mixed.status.success(), "{}", stderr(&mixed));
    assert_eq!(
        stderr(&mixed).trim(),
        "✓ No lint errors or warnings in 1 file\n  Skipped 1 file of test code (pass --include-tests to lint it)"
    );

    let tests_only = proa(&["lint", "tests"], temp.path());
    assert!(tests_only.status.success(), "{}", stderr(&tests_only));
    assert!(stderr(&tests_only).starts_with("No Rust files to lint\n"));
    assert!(!stderr(&tests_only).contains('✓'));

    let included = proa(&["lint", "tests", "--include-tests"], temp.path());
    assert!(included.status.success(), "{}", stderr(&included));
    assert_eq!(
        stderr(&included).trim(),
        "✓ No lint errors or warnings in 1 file"
    );
}

#[test]
fn empty_selection_never_reports_a_successful_scan() {
    let temp = tempfile::tempdir().unwrap();
    fs::create_dir(temp.path().join("src")).unwrap();
    fs::write(temp.path().join("other.rs"), NONCANONICAL_SOURCE).unwrap();
    for args in [&["fmt", "--check", "src"][..], &["lint", "src"]] {
        let output = proa(args, temp.path());
        assert!(output.status.success(), "{}", stderr(&output));
        assert!(stderr(&output).contains("No Rust files"));
        assert!(!stderr(&output).contains('✓'));
    }
}

#[test]
fn lint_never_prints_a_clean_summary_when_warnings_exist() {
    let temp = tempfile::tempdir().unwrap();
    fs::write(
        temp.path().join("page.rs"),
        CANONICAL_SOURCE.replace("\"hi\"", "{count.to_string()}"),
    )
    .unwrap();
    let denied = proa(&["lint", "page.rs", "--deny", "warnings"], temp.path());
    assert!(!denied.status.success());
    assert!(stderr(&denied).contains("perf/to-string"));
    assert!(!stderr(&denied).contains('✓'));
    let hidden = proa(&["lint", "page.rs", "--min-severity", "error"], temp.path());
    assert!(hidden.status.success());
    assert!(!stderr(&hidden).contains('✓'));
}

#[test]
fn lint_frames_distinguish_a_warning_and_an_error_on_the_same_line() {
    let temp = tempfile::tempdir().unwrap();
    let source = r#"#[rsjs(component, client)]
impl<L: DataLoader> WebRenderSync<L> for Actions {
    fn render(self, cx: &mut WebContext<L>) -> Result<(), WriteError> {
        let open = rsjs::signal(false);

        html_sync! {
            <ul>
                <li>"Menu"</li>
                <li>"Settings"</li>
                <button type="button" on_click={open.set(true)}>"Show filters"</button>
            </ul>
        }
        .render(cx)
    }
}
"#;
    fs::write(temp.path().join("actions.rs"), source).unwrap();
    let run = |args: &[&str]| proa(args, temp.path());
    let output = run(&["lint", "actions.rs"]);
    assert!(!output.status.success());
    assert!(output.stdout.is_empty());
    let text = stderr(&output);
    let line = source.lines().nth(9).unwrap();
    for (heading, column, token) in [
        ("warning[html/invalid-nesting]", 18, "button"),
        ("error[slot/invalid-expression]", 49, "open.set(true)"),
    ] {
        let block = text
            .split("\n\n")
            .find(|b| b.starts_with(heading))
            .unwrap_or_else(|| panic!("{text}"));
        assert!(
            block.contains(&format!(
                "  --> actions.rs:10:{column}\n   |\n10 | {line}\n   | {}{}\n   |\n   = help: ",
                " ".repeat(column - 1),
                "^".repeat(token.len())
            )),
            "{block}"
        );
    }
    let checked = run(&["check", "actions.rs"]);
    assert!(!checked.status.success());
    assert_eq!(
        stderr(&checked).split("Error: Proa check failed").next(),
        text.split("Error: Proa lint failed").next()
    );
    let filtered = run(&["lint", "actions.rs", "--min-severity", "error"]);
    assert!(!filtered.status.success());
    assert_eq!(stderr(&filtered).matches("--> actions.rs:").count(), 1);
    assert!(!stderr(&filtered).contains("warning["));

    let json = run(&["lint", "actions.rs", "--json"]);
    let rows: Vec<serde_json::Value> = serde_json::from_slice(&json.stdout).unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0]["column"], 18);
    assert_eq!(rows[1]["column"], 49);
    assert!(rows.iter().all(|row| row.get("labels").is_none()));
    let github = run(&["lint", "actions.rs", "--github"]);
    assert!(stdout(&github)
        .contains("::error file=actions.rs,line=10,col=49,title=slot/invalid-expression::"));
    for machine in [&json, &github] {
        assert!(!machine.status.success());
        assert!(!stdout(machine).contains(line.trim()));
        assert!(!stderr(machine).contains("-->"));
    }

    let multiline = source.replace(
        "open.set(true)",
        "open.set(   \n                    true,\n                )",
    );
    fs::write(temp.path().join("actions.rs"), multiline).unwrap();
    let output = run(&["lint", "actions.rs", "--min-severity", "error"]);
    assert!(!output.status.success());
    let text = stderr(&output);
    assert!(text.contains("--> actions.rs:10:49"));
    let marker = text.lines().find(|s| s.contains('^')).unwrap();
    assert_eq!(
        marker,
        format!("   | {}{}", " ".repeat(48), "^".repeat("open.set(".len()))
    );
}

#[cfg(unix)]
#[test]
fn lint_keeps_a_selected_symlink_name_with_its_source() {
    let temp = tempfile::tempdir().unwrap();
    let source = r#"fn f() { html_sync! { <ul><button>"Run"</button></ul> } }"#;
    fs::write(temp.path().join("real.rs"), source).unwrap();
    std::os::unix::fs::symlink("real.rs", temp.path().join("alias.rs")).unwrap();
    let output = proa(&["lint", "alias.rs"], temp.path());
    assert!(output.status.success(), "{}", stderr(&output));
    let text = stderr(&output);
    assert!(text.contains(&format!(
        "--> alias.rs:1:{}",
        source.find("button").unwrap() + 1
    )));
    assert!(text.contains(&format!("1 | {source}")));
    assert!(!text.contains("real.rs"));
}

#[test]
fn lint_bounds_excerpts_without_changing_large_source_columns() {
    let temp = tempfile::tempdir().unwrap();
    let line = r#"fn f() { let _ = "PADDING"; html_sync! { <ul><button>"x"</button></ul> } }"#
        .replace("PADDING", &"a".repeat(70_000));
    let column = line.find("button").unwrap() + 1;
    fs::write(temp.path().join("long.rs"), line).unwrap();
    let output = proa(&["lint", "long.rs"], temp.path());
    let text = stderr(&output);
    assert!(output.status.success());
    assert!(text.contains(&format!("--> long.rs:1:{column}")));
    assert!(text.len() < 1000);
    let snippet = text.lines().find(|s| s.starts_with("1 |")).unwrap();
    let carets = text.lines().find(|s| s.ends_with("^^^^^^")).unwrap();
    assert_eq!(
        snippet.split_once("button").unwrap().0.chars().count(),
        carets.find('^').unwrap()
    );
}

#[test]
fn lint_json_emits_valid_json_array() {
    let temp = tempfile::tempdir().unwrap();
    fs::write(temp.path().join("page.rs"), CANONICAL_SOURCE).unwrap();

    let output = proa(&["lint", "page.rs", "--json"], temp.path());
    assert!(output.status.success(), "{}", stderr(&output));
    let parsed: serde_json::Value = serde_json::from_str(&stdout(&output)).unwrap();
    assert!(parsed.is_array());
    assert!(output.stderr.is_empty());
}

#[test]
fn lint_strategy_cache_discovers_virtual_workspace_root() {
    let temp = tempfile::tempdir().unwrap();
    fs::write(
        temp.path().join("Cargo.toml"),
        "[workspace]\nresolver = \"2\"\n",
    )
    .unwrap();
    fs::write(temp.path().join("page.rs"), CANONICAL_SOURCE).unwrap();

    let output = proa(
        &["lint", "page.rs", "--use-rsjs-strategy-cache"],
        temp.path(),
    );
    assert!(output.status.success(), "{}", stderr(&output));
}

#[test]
fn lint_reports_perf_finding_with_location_in_json() {
    let temp = tempfile::tempdir().unwrap();
    fs::write(
        temp.path().join("page.rs"),
        r#"impl<B: WriteBuf> WebRenderSync<::proa_core::NoLoader, B> for Card {
    fn render(self, cx: &mut WebContext<::proa_core::NoLoader, B>) -> Result<(), WriteError> {
        let label = format!("{}", self.title);
        label.render(cx)
    }
}
"#,
    )
    .unwrap();

    let output = proa(&["lint", "page.rs", "--json"], temp.path());
    let parsed: serde_json::Value = serde_json::from_str(&stdout(&output)).unwrap();
    let findings = parsed.as_array().unwrap();
    assert!(
        findings.iter().any(|finding| {
            finding["code"]
                .as_str()
                .unwrap_or_default()
                .starts_with("perf/")
                && finding["line"].as_u64().is_some()
        }),
        "expected a perf finding: {findings:?}"
    );
}

#[test]
fn lint_accepts_rsjs_event_attrs_inside_rsjs_items() {
    let temp = tempfile::tempdir().unwrap();
    fs::write(
        temp.path().join("island.rs"),
        r#"#[rsjs(component, client)]
impl<B: WriteBuf> WebRenderSync<::proa_core::NoLoader, B> for Counter {
    fn render(self, cx: &mut WebContext<::proa_core::NoLoader, B>) -> Result<(), WriteError> {
        let count = signal(0_i64);
        let increment = rsjs::event_handler(|_| count.update(|n| n + 1));
        html_sync! {
            <button type="button" on_click={increment()}>{count.get()}</button>
        }.render(cx)
    }
}
"#,
    )
    .unwrap();
    fs::write(
        temp.path().join("plain.rs"),
        r#"fn render() {
    html_sync! {
        <button on_click={handler}>"Save"</button>
    };
}
"#,
    )
    .unwrap();

    let island = proa(&["lint", "island.rs", "--deny-warnings"], temp.path());
    assert!(island.status.success(), "{}", stderr(&island));

    let plain = proa(&["lint", "plain.rs", "--deny-warnings"], temp.path());
    assert!(!plain.status.success());
    assert!(stderr(&plain).contains("attr/event-name"));
}

#[test]
fn lint_errors_on_nonexistent_path() {
    let temp = tempfile::tempdir().unwrap();
    let output = proa(&["lint", "does/not/exist.rs"], temp.path());
    assert!(!output.status.success());
}

#[test]
fn check_fails_on_warning_unless_allowed() {
    let temp = tempfile::tempdir().unwrap();
    fs::write(
        temp.path().join("page.rs"),
        r#"impl<B: WriteBuf> WebRenderSync<::proa_core::NoLoader, B> for Card {
    fn render(self, cx: &mut WebContext<::proa_core::NoLoader, B>) -> Result<(), WriteError> {
        let label = format!("{}", self.title);
        label.render(cx)
    }
}
"#,
    )
    .unwrap();

    let strict = proa(&["check", "page.rs"], temp.path());
    assert!(!strict.status.success());

    let allowed = proa(&["check", "page.rs", "--allow-warnings"], temp.path());
    assert!(allowed.status.success(), "{}", stderr(&allowed));
}

#[test]
fn config_validate_checks_typed_fields_and_asset_kinds() {
    let temp = tempfile::tempdir().unwrap();
    fs::write(temp.path().join("Cargo.toml"), "[workspace]\n").unwrap();
    let authored = temp.path().join("proa.config.rs");
    fs::write(
        &authored,
        r#"use proa::config::{AssetConfig, BuildConfig, Config, Result, ScriptsConfig};
pub async fn config() -> Result<Config> {
    Ok(Config {
        scripts: ScriptsConfig {
            dev: "cargo run",
            build: "",
            ..Default::default()
        },
        build: BuildConfig {
            assets: Some(vec![AssetConfig {
                kind: "webpack",
                input: "a",
                output: "b",
                ..Default::default()
            }]),
            ..Default::default()
        },
        ..Config::default()
    })
}
"#,
    )
    .unwrap();
    let output = proa(&["config", "validate"], temp.path());
    assert!(!output.status.success());
    assert!(stdout(&output).contains("webpack"), "{}", stderr(&output));
    assert!(stdout(&output).contains("scripts.build must specify a command"));

    let source = fs::read_to_string(&authored).unwrap();
    fs::write(&authored, source.replace("assets:", "asseets:")).unwrap();
    let output = proa(&["config", "validate"], temp.path());
    assert!(!output.status.success());
    assert!(stderr(&output).contains("asseets"));
}

#[test]
fn config_validate_json_is_machine_readable() {
    let temp = tempfile::tempdir().unwrap();
    fs::write(temp.path().join("Cargo.toml"), "[package]\nname=\"demo\"\n").unwrap();
    fs::create_dir_all(temp.path().join("src")).unwrap();

    let output = proa(&["config", "validate", "--json"], temp.path());
    assert!(output.status.success(), "{}", stderr(&output));
    let parsed: serde_json::Value = serde_json::from_str(&stdout(&output)).unwrap();
    assert!(parsed["warnings"].is_array());
    assert!(parsed["errors"].is_array());
}

#[test]
fn authored_config_defaults_to_builtin_workflows_and_rejects_empty_overrides() {
    let temp = tempfile::tempdir().unwrap();
    fs::write(temp.path().join("Cargo.toml"), "[workspace]\n").unwrap();
    fs::write(
        temp.path().join("proa.config.rs"),
        r#"
use proa::config::{Config, Result};

pub async fn config() -> Result<Config> {
    Ok(Config::default())
}
"#,
    )
    .unwrap();

    let show = proa(&["config", "show", "--json"], temp.path());
    assert!(show.status.success(), "{}", stderr(&show));
    let config: serde_json::Value = serde_json::from_slice(&show.stdout).unwrap();
    assert_eq!(config["scripts"]["dev"], "proa dev");
    assert_eq!(config["scripts"]["build"], "proa build");

    fs::write(
        temp.path().join("proa.config.rs"),
        r#"
use proa::config::{Config, Result, ScriptsConfig};

pub async fn config() -> Result<Config> {
    Ok(Config {
        scripts: ScriptsConfig {
            dev: "",
            build: "",
            ..Default::default()
        },
        ..Config::default()
    })
}
"#,
    )
    .unwrap();
    let validation = proa(&["config", "validate", "--json"], temp.path());
    assert!(!validation.status.success());
    let report: serde_json::Value = serde_json::from_slice(&validation.stdout).unwrap();
    assert_eq!(
        report["errors"],
        serde_json::json!([
            "scripts.dev must specify a command",
            "scripts.build must specify a command"
        ])
    );

    let run = proa(&["run", "dev"], temp.path());
    assert!(!run.status.success());
    assert!(stderr(&run).contains("scripts.dev must specify a command"));
}

#[test]
fn completions_generate_for_zsh() {
    let temp = tempfile::tempdir().unwrap();
    let output = proa(&["completions", "zsh"], temp.path());
    assert!(output.status.success());
    assert!(stdout(&output).contains("#compdef proa"));
}

#[test]
fn check_staged_with_an_empty_selection_ignores_unselected_failures() {
    let temp = tempfile::tempdir().unwrap();
    assert!(Command::new("git")
        .args(["init", "-q"])
        .current_dir(temp.path())
        .status()
        .unwrap()
        .success());
    fs::create_dir(temp.path().join("src")).unwrap();
    fs::write(
        temp.path().join("src/lib.rs"),
        r#"use proa::{html_sync, md_sync, WebRenderSync, MdRenderSync};
struct Card { title: String }
impl WebRenderSync for Card {
    fn render(self, cx: &mut Cx) -> Result {
        html_sync! {
            <p>{self.title}</p>
        }
        .render(cx)
    }
}
impl MdRenderSync for Card {
    fn render_md(self, cx: &mut Cx) -> Result {
        md_sync! { "Missing" }.render_md(cx)
    }
}
"#,
    )
    .unwrap();
    let all = proa(&["check", "src"], temp.path());
    assert!(!all.status.success());
    assert!(
        stderr(&all).contains("render/content-coverage"),
        "{}",
        stderr(&all)
    );
    let staged = proa(&["check", "--staged"], temp.path());
    assert!(staged.status.success(), "{}", stderr(&staged));
    assert!(staged.stdout.is_empty() && staged.stderr.is_empty());
}

#[test]
fn head_and_content_spans_stay_out_of_machine_diagnostics() {
    let temp = tempfile::tempdir().unwrap();
    let source = r#"use proa::{WebRenderSync, html_sync};
struct Page;
#[proa_macros::content(require="markdown")]
impl WebRenderSync for Page {
    const ROLE: ComponentRole = ComponentRole::COMPONENT;
    fn render_head(&self, cx: &mut Cx) -> Result { Ok(()) }
    fn render(self, cx: &mut Cx) -> Result {
        html_sync! {
            <p>"Example"</p>
        }
        .render(cx)
    }
}
"#;
    fs::write(temp.path().join("page.rs"), source).unwrap();
    let plain = proa(&["lint", "page.rs"], temp.path());
    let text = stderr(&plain);
    let machine = proa(&["lint", "page.rs", "--json"], temp.path());
    let rows: Vec<serde_json::Value> = serde_json::from_slice(&machine.stdout).unwrap();
    for (code, token) in [
        ("render/head-role-required", "render_head"),
        ("render/content-policy-invalid", "require"),
    ] {
        let row = rows
            .iter()
            .find(|row| row["code"] == code)
            .unwrap_or_else(|| panic!("{rows:?}"));
        assert!(row.get("labels").is_none());
        let pos = row["column"].as_u64().unwrap() as usize;
        let line = row["line"].as_u64().unwrap() as usize;
        assert!(
            text.contains(&format!("--> page.rs:{line}:{pos}")),
            "{text}"
        );
        assert!(
            text.contains(&format!(
                "| {}{}",
                " ".repeat(pos - 1),
                "^".repeat(token.len())
            )),
            "{text}"
        );
    }
}

#[test]
fn unresolved_render_trait_points_to_the_trait_in_text_and_json() {
    let temp = tempfile::tempdir().unwrap();
    let source = "use proa::*;\nstruct Page;\nimpl WebRenderSync for Page {}\n";
    fs::write(temp.path().join("page.rs"), source).unwrap();
    let machine = proa(&["lint", "page.rs", "--json"], temp.path());
    let rows: Vec<serde_json::Value> = serde_json::from_slice(&machine.stdout).unwrap();
    let row = rows
        .iter()
        .find(|row| row["code"] == "render/content-coverage-unchecked")
        .unwrap();
    assert_eq!(row["line"], 3);
    assert_eq!(row["column"], 6);
    assert!(row.get("labels").is_none());

    let text = stderr(&proa(&["lint", "page.rs"], temp.path()));
    assert!(text.contains("--> page.rs:3:6"), "{text}");
    assert!(text.contains("|      ^^^^^^^^^^^^^\n"), "{text}");
}

#[test]
fn lint_changed_errors_outside_a_git_repository() {
    let temp = tempfile::tempdir().unwrap();
    let output = proa(&["lint", "--changed"], temp.path());
    assert!(
        !output.status.success(),
        "git selection outside a repo must not report a false clean"
    );
}

#[test]
fn update_preview_does_not_install_and_invalid_versions_fail_before_network_access() {
    let temp = tempfile::tempdir().unwrap();
    let preview = proa(&["update", "--check", "--version", "9.8.7"], temp.path());
    assert!(preview.status.success(), "{}", stderr(&preview));
    assert!(stdout(&preview).contains("Requested: 9.8.7"));
    assert_eq!(fs::read_dir(temp.path()).unwrap().count(), 0);
    let invalid = proa(&["update", "--version", "../../other"], temp.path());
    assert!(!invalid.status.success());
    assert!(stderr(&invalid).contains("invalid release version"));
    let snapshot = proa(&["update", "--version", "0.1.4-main.abc123"], temp.path());
    assert!(!snapshot.status.success());
    assert!(stderr(&snapshot).contains("stable releases only"));
    assert!(!stdout(&snapshot).contains("Downloading"));
    assert!(!stdout(&snapshot).contains("Building"));
    assert_eq!(fs::read_dir(temp.path()).unwrap().count(), 0);
}

#[test]
fn standalone_bundles_switch_together_while_the_previous_binary_is_running() {
    let temp = tempfile::Builder::new()
        .prefix("proa bundles with spaces ")
        .tempdir()
        .unwrap();
    let public = temp.path().join("bin");
    let fixture = temp.path().join("fixture.rs");
    let executable_module = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/util/executable.rs");
    fs::write(
        &fixture,
        format!("#[path={executable_module:?}] mod executable;\n")
            + r#"fn main() {
        executable::current_executable().unwrap();
        let mut args = std::env::args_os().skip(1);
        if args.next().as_deref() == Some(std::ffi::OsStr::new("--hold")) {
            let ready = args.next().unwrap();
            let resume = std::path::PathBuf::from(args.next().unwrap());
            std::fs::write(ready, b"ready").unwrap();
            for _ in 0..1200 {
                if resume.exists() {
                    let output = std::process::Command::new(executable::current_executable().unwrap())
                        .arg("--version").output().unwrap();
                    assert!(output.status.success());
                    print!("{}", String::from_utf8(output.stdout).unwrap());
                    return;
                }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            panic!("resume signal timed out");
        }
        println!("proa {}", env!("FIXTURE_VERSION"));
    }"#,
    )
    .unwrap();
    let names =
        ["proa", "cargo-proa"].map(|name| format!("{name}{}", std::env::consts::EXE_SUFFIX));
    let mut sources = Vec::new();
    for version in ["1.2.3", "1.3.0"] {
        let source = temp.path().join(version);
        fs::create_dir(&source).unwrap();
        let output = Command::new("rustc")
            .arg(&fixture)
            .arg("-o")
            .arg(source.join(&names[0]))
            .env("FIXTURE_VERSION", version)
            .output()
            .unwrap();
        assert!(output.status.success(), "{}", stderr(&output));
        fs::copy(source.join(&names[0]), source.join(&names[1])).unwrap();
        sources.push(source);
    }
    let install = |source: &Path, downgrade: bool| {
        #[cfg(unix)]
        let mut command = {
            let mut command = Command::new("sh");
            command
                .args(["-c", "umask 077; exec \"$@\"", "--"])
                .arg(env!("CARGO_BIN_EXE_proa"));
            command
        };
        #[cfg(not(unix))]
        let mut command = Command::new(env!("CARGO_BIN_EXE_proa"));
        command
            .args(["install-self", "--source"])
            .arg(source)
            .arg("--bin-dir")
            .arg(&public);
        if downgrade {
            command.arg("--allow-downgrade");
        }
        command.current_dir(temp.path()).output().unwrap()
    };
    // Reinstalling the same version must still migrate a legacy flat layout.
    fs::create_dir(&public).unwrap();
    for name in &names {
        fs::copy(sources[0].join(name), public.join(name)).unwrap();
    }
    // Retry a migration into an existing shared root under a restrictive umask.
    // Access to retained executables must not depend on the updater's umask.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let root = public.with_file_name("bin.proa");
        fs::create_dir_all(root.join("releases")).unwrap();
        for path in [&root, &root.join("releases")] {
            fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
        }
    }
    let legacy_path = public.join(&names[0]).canonicalize().unwrap();
    let output = install(&sources[0], false);
    assert!(output.status.success(), "{}", stderr(&output));
    let previous = public.join(&names[0]).canonicalize().unwrap();
    assert_ne!(previous, legacy_path);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let legacy = fs::read_dir(public.with_file_name("bin.proa"))
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .find(|path| {
                path.file_name()
                    .unwrap()
                    .to_string_lossy()
                    .starts_with("legacy-")
            })
            .unwrap();
        // Shared installations must retain access for users already running
        // the old CLI, which reopens its renamed executable during builds.
        assert_eq!(
            fs::metadata(&legacy).unwrap().permissions().mode() & 0o111,
            0o111
        );
        for name in &names {
            let output = Command::new(legacy.join(name))
                .arg("--version")
                .output()
                .unwrap();
            assert!(output.status.success());
            assert_eq!(stdout(&output).trim(), "proa 1.2.3");
        }
    }
    struct Running(std::process::Child);
    impl Drop for Running {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
    let ready = temp.path().join("ready");
    let resume = temp.path().join("resume");
    let mut running = Running(
        Command::new(public.join(&names[0]))
            .arg("--hold")
            .arg(&ready)
            .arg(&resume)
            .stdout(std::process::Stdio::piped())
            .spawn()
            .unwrap(),
    );
    for _ in 0..500 {
        if ready.exists() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert!(ready.exists(), "old process did not start");
    let output = install(&sources[1], false);
    assert!(output.status.success(), "{}", stderr(&output));
    let selected = public.join(&names[0]).canonicalize().unwrap();
    assert_ne!(previous, selected);
    assert!(previous.exists());
    assert!(running.0.try_wait().unwrap().is_none());
    // Reopening a public launcher after selection changes must still use the
    // running process's original bundle, as later dev rebuilds do.
    fs::write(&resume, b"resume").unwrap();
    let mut status = None;
    for _ in 0..500 {
        status = running.0.try_wait().unwrap();
        if status.is_some() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert!(status.is_some_and(|status| status.success()));
    let mut reopened = String::new();
    std::io::Read::read_to_string(&mut running.0.stdout.take().unwrap(), &mut reopened).unwrap();
    assert_eq!(reopened.trim(), "proa 1.2.3");
    for name in &names {
        let output = Command::new(public.join(name))
            .arg("--version")
            .output()
            .unwrap();
        assert!(output.status.success());
        assert_eq!(stdout(&output).trim(), "proa 1.3.0");
    }
    // Main archives have a distinct distribution identity without changing
    // the compiled package version. Refreshing one must still switch bundles.
    let snapshot = format!("1.3.0-main.{}", "0".repeat(40));
    let output = Command::new(env!("CARGO_BIN_EXE_proa"))
        .args(["install-self", "--source"])
        .arg(&sources[1])
        .arg("--bin-dir")
        .arg(&public)
        .args([
            "--expected-version",
            "1.3.0",
            "--distribution-version",
            &snapshot,
        ])
        .output()
        .unwrap();
    assert!(output.status.success(), "{}", stderr(&output));
    let snapshot_selected = public.join(&names[0]).canonicalize().unwrap();
    assert_ne!(snapshot_selected, selected);
    assert_eq!(
        fs::read_to_string(
            snapshot_selected
                .parent()
                .unwrap()
                .join("distribution-version")
        )
        .unwrap(),
        snapshot
    );
    let selected = snapshot_selected;
    // A stale automatic update must not undo the newer installation.
    let output = install(&sources[0], false);
    assert!(output.status.success(), "{}", stderr(&output));
    assert_eq!(public.join(&names[0]).canonicalize().unwrap(), selected);
    // A mismatched pair fails before changing the selected bundle.
    fs::copy(sources[0].join(&names[1]), sources[1].join(&names[1])).unwrap();
    assert!(!install(&sources[1], false).status.success());
    assert_eq!(public.join(&names[0]).canonicalize().unwrap(), selected);
    // Explicit downgrades still switch both binaries through the same path.
    let output = install(&sources[0], true);
    assert!(output.status.success(), "{}", stderr(&output));
    for name in &names {
        let output = Command::new(public.join(name))
            .arg("--version")
            .output()
            .unwrap();
        assert_eq!(stdout(&output).trim(), "proa 1.2.3");
    }

    // Equivalent Unix destination paths must not bypass the managed-install
    // guard and fall back to copying old binaries through the public links.
    #[cfg(unix)]
    {
        let installer =
            fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../scripts/install.sh"))
                .unwrap();
        let definitions = installer.rsplit_once("\nmain \"$@\"").unwrap().0;
        let script = format!(
            "{definitions}\nset_defaults\nINSTALL_DIR=\"$1\"\nresolve_bin_dir\nVERSION=1.2.3\nTMP_DIR=\"$2\"\nOS_NAME=Linux\nif install_bundle \"$3\"; then exit 0; else exit 0; fi\n"
        );
        let alias = temp.path().join("bin-alias");
        std::os::unix::fs::symlink(&public, &alias).unwrap();
        let output = Command::new(env!("CARGO_BIN_EXE_proa"))
            .args(["install-self", "--allow-downgrade", "--source"])
            .arg(&sources[0])
            .arg("--bin-dir")
            .arg(&alias)
            .output()
            .unwrap();
        assert!(output.status.success(), "{}", stderr(&output));
        assert!(!alias.with_file_name("bin-alias.proa").exists());
        let selected = public.join(&names[0]).canonicalize().unwrap();
        for destination in [
            public.display().to_string(),
            format!("{}/.", public.display()),
            format!("{}//", public.display()),
            alias.display().to_string(),
        ] {
            let output = Command::new("sh")
                .args(["-c", &script, "--"])
                .arg(&destination)
                .arg(temp.path())
                .arg(&sources[0])
                .env_remove("PROA_INSTALL_HELPER")
                .current_dir(temp.path())
                .output()
                .unwrap();
            assert!(
                !output.status.success(),
                "legacy copy accepted {destination:?}"
            );
            assert!(stderr(&output).contains("current managed CLI"));
            assert_eq!(public.join(&names[0]).canonicalize().unwrap(), selected);
        }
    }
}

#[cfg(windows)]
#[test]
fn standalone_bundles_bootstrap_from_powershell_with_equivalent_paths() {
    let temp = tempfile::Builder::new()
        .prefix("proa installer with spaces ")
        .tempdir()
        .unwrap();
    let source = temp.path().join("source");
    fs::create_dir(&source).unwrap();
    for name in ["proa.exe", "cargo-proa.exe"] {
        fs::copy(env!("CARGO_BIN_EXE_proa"), source.join(name)).unwrap();
    }
    let harness = temp.path().join("bootstrap.ps1");
    fs::write(
        &harness,
        r#"param($Installer, $Source, $Location, $BinDir, $RequestedVersion)
$ErrorActionPreference = 'Stop'
$tokens = $null; $errors = $null
$ast = [System.Management.Automation.Language.Parser]::ParseFile($Installer, [ref]$tokens, [ref]$errors)
if ($errors.Count) { throw ($errors | Out-String) }
# Load the real installer without its network, toolchain, or PATH setup.
$entry = $ast.EndBlock.Statements[-1]
Invoke-Expression ([IO.File]::ReadAllText($Installer).Substring(0, $entry.Extent.StartOffset))
Set-StrictMode -Version Latest
$script:BundleAllowDowngrade = $false
Set-Location -LiteralPath $Location
if (-not (Publish-ProaBundle $Source $BinDir $RequestedVersion)) { throw 'unexpected legacy fallback' }
"#,
    )
    .unwrap();
    let installer = Path::new(env!("CARGO_MANIFEST_DIR")).join("../scripts/install.ps1");
    for (index, (input, leaf)) in [
        (r".\bin\", "bin"),
        ("./bin/", "bin"),
        (r".\bin\.", "bin"),
        (".", ""),
    ]
    .into_iter()
    .enumerate()
    {
        let location = temp.path().join(format!("shell location {index}"));
        fs::create_dir(&location).unwrap();
        let public = location.join(leaf);
        let output = Command::new("powershell.exe")
            .args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-File"])
            .arg(&harness)
            .arg(&installer)
            .arg(&source)
            .arg(&location)
            .arg(input)
            .arg(env!("CARGO_PKG_VERSION"))
            .env_remove("PROA_INSTALL_HELPER")
            // PowerShell's Set-Location must win over the process directory.
            .current_dir(temp.path())
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "installer input {input:?}:\n{}\n{}",
            stdout(&output),
            stderr(&output)
        );
        for name in ["proa.exe", "cargo-proa.exe"] {
            let installed = Command::new(public.join(name))
                .arg("--version")
                .output()
                .unwrap();
            assert!(installed.status.success());
            assert_eq!(
                stdout(&installed).trim(),
                concat!("proa ", env!("CARGO_PKG_VERSION"))
            );
        }
        assert!(!public.join(".proa").exists());
        let selected = public.join("proa.exe").canonicalize().unwrap();
        assert_eq!(
            selected
                .parent()
                .unwrap()
                .parent()
                .unwrap()
                .file_name()
                .unwrap(),
            "releases"
        );
    }
}

#[test]
fn standalone_bundles_repair_incomplete_installations_without_downgrading() {
    let temp = tempfile::tempdir().unwrap();
    let public = temp.path().join("bin");
    let root = temp.path().join("bin.proa");
    let names =
        ["proa", "cargo-proa"].map(|name| format!("{name}{}", std::env::consts::EXE_SUFFIX));
    let source = temp.path().join("source");
    let newer = temp.path().join("newer");
    let fixture = temp.path().join("fixture.rs");
    fs::write(
        &fixture,
        "fn main() { println!(\"proa {}\", env!(\"FIXTURE_VERSION\")); }",
    )
    .unwrap();
    for (directory, version) in [(&source, env!("CARGO_PKG_VERSION")), (&newer, "999.0.0")] {
        fs::create_dir(directory).unwrap();
        let compiled = Command::new("rustc")
            .arg(&fixture)
            .arg("-o")
            .arg(directory.join(&names[0]))
            .env("FIXTURE_VERSION", version)
            .output()
            .unwrap();
        assert!(compiled.status.success(), "{}", stderr(&compiled));
        fs::copy(directory.join(&names[0]), directory.join(&names[1])).unwrap();
    }
    let install = |candidate: &Path| {
        Command::new(env!("CARGO_BIN_EXE_proa"))
            .args(["install-self", "--source"])
            .arg(candidate)
            .arg("--bin-dir")
            .arg(&public)
            .output()
            .unwrap()
    };
    let assert_pair = |version: &str| {
        let selected = root.join("current").canonicalize().unwrap();
        for name in &names {
            assert_eq!(
                public.join(name).canonicalize().unwrap(),
                selected.join(name)
            );
            let output = Command::new(public.join(name))
                .arg("--version")
                .output()
                .unwrap();
            assert!(output.status.success(), "{}", stderr(&output));
            assert_eq!(stdout(&output).trim(), format!("proa {version}"));
        }
    };
    let output = install(&source);
    assert!(output.status.success(), "{}", stderr(&output));
    let selected = root.join("current").canonicalize().unwrap();
    let output = install(&source);
    assert!(output.status.success(), "{}", stderr(&output));
    assert_eq!(root.join("current").canonicalize().unwrap(), selected);
    for damage in [
        #[cfg(unix)]
        "missing-public-companion",
        "missing-bundle-companion",
        "mismatched-companion",
        "broken-primary",
        "missing-primary",
    ] {
        let selected = root.join("current").canonicalize().unwrap();
        match damage {
            "missing-public-companion" => fs::remove_file(public.join(&names[1])).unwrap(),
            "missing-bundle-companion" => fs::remove_file(selected.join(&names[1])).unwrap(),
            "mismatched-companion" => {
                fs::copy(newer.join(&names[1]), selected.join(&names[1])).unwrap();
            }
            "broken-primary" => fs::write(selected.join(&names[0]), b"broken executable").unwrap(),
            "missing-primary" => fs::remove_file(selected.join(&names[0])).unwrap(),
            _ => unreachable!(),
        }
        let output = install(&source);
        assert!(output.status.success(), "{damage}: {}", stderr(&output));
        assert_ne!(root.join("current").canonicalize().unwrap(), selected);
        assert_pair(env!("CARGO_PKG_VERSION"));
    }
    #[cfg(windows)]
    {
        // A manually recreated public junction may bypass current. Repair it
        // even on a same-version install so subsequent upgrades still work.
        let selected = root.join("current").canonicalize().unwrap();
        fs::remove_dir(&public).unwrap();
        let output = Command::new("powershell.exe")
            .args([
                "-NoProfile",
                "-Command",
                "$ErrorActionPreference = 'Stop'; New-Item -ItemType Junction -Path $env:PROA_TEST_BIN -Target $env:PROA_TEST_RELEASE | Out-Null",
            ])
            .env("PROA_TEST_BIN", &public)
            .env(
                "PROA_TEST_RELEASE",
                root.join("releases").join(selected.file_name().unwrap()),
            )
            .output()
            .unwrap();
        assert!(output.status.success(), "{}", stderr(&output));
        let output = install(&source);
        assert!(output.status.success(), "{}", stderr(&output));
        assert_pair(env!("CARGO_PKG_VERSION"));
    }
    let output = install(&newer);
    assert!(output.status.success(), "{}", stderr(&output));
    assert_pair("999.0.0");
    let selected = root.join("current").canonicalize().unwrap();
    // Even an unreadable primary must not let a stale updater silently
    // downgrade it. The recorded release remains authoritative for that guard.
    fs::write(selected.join(&names[0]), b"broken executable").unwrap();
    let output = install(&source);
    assert!(output.status.success(), "{}", stderr(&output));
    assert_eq!(root.join("current").canonicalize().unwrap(), selected);
    assert_eq!(
        fs::read(selected.join(&names[0])).unwrap(),
        b"broken executable"
    );
    let output = install(&newer);
    assert!(output.status.success(), "{}", stderr(&output));
    assert_pair("999.0.0");
}

#[test]
fn dev_exposes_live_reload_controls_and_rejects_an_unhonourable_debounce() {
    let temp = tempfile::tempdir().unwrap();
    let help = proa(&["dev", "--help"], temp.path());
    assert!(help.status.success(), "{}", stderr(&help));
    let help = stdout(&help);
    for flag in [
        "--watch",
        "--no-reload",
        "--no-css-hot-swap",
        "--reload-port",
        "--debounce-ms",
    ] {
        assert!(help.contains(flag), "`proa dev --help` is missing {flag}");
    }

    // The watcher polls every 50ms, so a shorter window promises a precision
    // it cannot deliver. Rejecting it must cost nothing: no build, no bound
    // port, no spawned server.
    let rejected = proa(
        &[
            "dev",
            "--root",
            temp.path().to_str().unwrap(),
            "--debounce-ms",
            "20",
            "--no-restart",
        ],
        temp.path(),
    );
    assert!(!rejected.status.success());
    assert!(
        stderr(&rejected).contains("below the 50ms file-watch poll interval"),
        "{}",
        stderr(&rejected)
    );
}
