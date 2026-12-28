// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

use base16ct::HexDisplay;
use std::{
    env, fs,
    path::{Path, PathBuf},
};

use anyhow::{bail, Context, Result};
use clap::ValueEnum;
use serde::Serialize;
use sha2::{Digest, Sha256};

pub(crate) mod registered_routes;

pub(crate) const APP_ROUTER: &str = "src/app/mod.rs";

/// Keep projects created with the old split routes/pages tree on that convention.
pub(crate) fn uses_app_directory(root: &Path) -> bool {
    root.join("src/app").is_dir()
        && !root.join("src/routes.rs").is_file()
        && !root.join("src/app.rs").is_file()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ValueEnum)]
pub enum DryRunFormat {
    Text,
    Json,
}

pub struct GenerateComponentOptions {
    pub name: String,
    pub root: Option<PathBuf>,
    pub folder: bool,
    pub recipe: bool,
    pub children: bool,
    pub asynchronous: bool,
    pub markdown: bool,
    pub dry_run: Option<DryRunFormat>,
    pub force: bool,
}

pub struct GenerateLayoutOptions {
    pub name: String,
    pub root: Option<PathBuf>,
    pub document: bool,
    pub section: bool,
    pub replace_root: bool,
    pub dry_run: Option<DryRunFormat>,
    pub force: bool,
}

pub struct GenerateDataOptions {
    pub name: String,
    pub root: Option<PathBuf>,
    pub dry_run: Option<DryRunFormat>,
    pub force: bool,
}

#[derive(Debug, Default, Serialize)]
pub struct ScaffoldPlan {
    pub root: PathBuf,
    pub operations: Vec<PlanOperation>,
    pub warnings: Vec<String>,
    pub follow_up: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum PlanOperation {
    WriteFile {
        path: PathBuf,
        description: String,
        bytes: usize,
        #[serde(skip)]
        content: String,
    },
    AppendLine {
        path: PathBuf,
        description: String,
        line: String,
    },
}

#[derive(Debug, Serialize)]
pub struct SiteCheckReport {
    pub root: PathBuf,
    pub errors: Vec<String>,
    pub warnings: Vec<String>,
}

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize)]
pub struct RouteInfo {
    pub method: &'static str,
    pub path: String,
    pub kind: &'static str,
    pub representations: String,
    pub file: PathBuf,
}

pub fn generate_component(options: GenerateComponentOptions) -> Result<()> {
    let root = resolve_root(options.root)?;
    let target = ModuleTarget::new(&root, "components", &options.name)?;
    let struct_name = pascal_case(&target.leaf);
    let data_attr = format!("data-{}", kebab_case(&target.leaf));
    let mut plan = ScaffoldPlan::new(root.clone());

    target.plan_mod_updates(&mut plan);

    if options.folder || options.recipe {
        let dir = target.file_path.with_extension("");
        plan.write_file(
            dir.join("mod.rs"),
            if options.recipe {
                format!(
                    "mod {};\nmod recipe;\n\npub use {}::{};\npub use recipe::{}Recipe;\n",
                    target.leaf, target.leaf, struct_name, struct_name
                )
            } else {
                format!(
                    "mod {};\n\npub use {}::{};\n",
                    target.leaf, target.leaf, struct_name
                )
            },
        );
        plan.write_template(
            dir.join(format!("{}.rs", target.leaf)),
            component_source(
                &struct_name,
                &data_attr,
                options.children,
                options.asynchronous,
                options.markdown,
                options.recipe,
            ),
        )?;
        if options.recipe {
            plan.write_file(dir.join("recipe.rs"), component_recipe_source(&struct_name));
        }
    } else {
        plan.write_template(
            target.file_path,
            component_source(
                &struct_name,
                &data_attr,
                options.children,
                options.asynchronous,
                options.markdown,
                false,
            ),
        )?;
    }

    finish_plan(plan, options.dry_run, options.force)
}

pub fn generate_layout(options: GenerateLayoutOptions) -> Result<()> {
    if options.document && options.section {
        bail!("--document and --section cannot be combined");
    }

    let root = resolve_root(options.root)?;
    // A partly migrated site may still use its original HTML document.
    let app = uses_app_directory(&root)
        && !(options.document && root.join("src/layouts/root.rs").is_file());
    let folder = if app { "app" } else { "layouts" };
    let target = if app {
        ModuleTarget::app_layout(&root, &options.name, options.document)?
    } else {
        ModuleTarget::new(&root, folder, &options.name)?
    };
    if options.replace_root && !options.force && target.file_path.exists() {
        bail!(
            "{} already exists (use --force to overwrite)",
            target.file_path.display()
        );
    }
    let struct_name = if app {
        pascal_case(&target.leaf)
    } else {
        format!("{}Layout", pascal_case(&target.leaf))
    };
    let mut plan = ScaffoldPlan::new(root.clone());

    if options.document {
        let mut current_roots = Vec::new();
        let layouts = root.join("src").join(folder);
        if layouts.is_dir() {
            for path in rust_files(&layouts)? {
                if path != target.file_path
                    && fs::read_to_string(&path)
                        .unwrap_or_default()
                        .contains("// proa:document-root")
                {
                    current_roots.push(path);
                }
            }
        }
        if !current_roots.is_empty() && !options.replace_root {
            bail!(
                "a document root is already marked at {}; rerun with --replace-root",
                display_rel(&root, &current_roots[0])
            );
        }
        for path in current_roots {
            let source = fs::read_to_string(&path)?
                .replace("// proa:document-root", "// proa:document-layout");
            plan.write_file(path, source);
        }
    }

    target.plan_mod_updates(&mut plan);
    let source = if app {
        let module = target.module_path();
        if options.document {
            plan.follow_up.push(format!("Select .document({module}::{struct_name}) in {APP_ROUTER} after moving any custom head tags and assets."));
            crate::site_scaffold::app_document().replace("SiteDocument", &struct_name)
        } else {
            plan.follow_up.push(format!(
                "Add .layout({module}::{struct_name}) after the pages it wraps in {APP_ROUTER}."
            ));
            app_layout_source(&struct_name)
        }
    } else if options.document {
        document_layout_source(&struct_name, site_manages_head(&root))
    } else {
        section_layout_source(&struct_name)
    };
    plan.write_template(target.file_path, source)?;

    finish_plan(plan, options.dry_run, options.force || options.replace_root)
}

pub fn generate_data(options: GenerateDataOptions) -> Result<()> {
    let root = resolve_root(options.root)?;
    let target = ModuleTarget::new(&root, "static_data", &options.name)?;
    let mut plan = ScaffoldPlan::new(root);

    target.plan_mod_updates(&mut plan);
    plan.write_file(target.file_path, data_source(&target.leaf));

    finish_plan(plan, options.dry_run, options.force)
}

pub fn site_check(root: Option<PathBuf>) -> Result<SiteCheckReport> {
    let root = resolve_root(root)?;
    let config = crate::config::load_project_config(&root)?;
    site_check_with_config(root, &config)
}

/// How to declare a new top-level `module` in this site.
///
/// A site owns its module tree in `src/lib.rs`. Sites generated by proa-cli
/// 0.2.2 and earlier are binary-only and declare modules in `src/main.rs`.
pub(crate) fn module_declaration(root: &Path, module: &str) -> String {
    if root.join("src/lib.rs").is_file() {
        format!("`pub mod {module};` to `src/lib.rs`")
    } else {
        format!("`mod {module};` to `src/main.rs`")
    }
}

fn site_routes_in_library(root: &Path) -> bool {
    !root.join("src/routes.rs").is_file()
        && fs::read_to_string(root.join("src/lib.rs"))
            .is_ok_and(|source| source.contains("router_from_spec("))
}

/// Hand-written Page routers can keep the whole site under `src/app/`.
/// Ignore comments and numeric pagination calls. A non-literal path counts
/// with an explicit `PageRoutes` import. Cargo checks method resolution.
fn has_app_router(root: &Path, markdown: bool) -> Result<bool> {
    use syn::visit::Visit;

    #[derive(Default)]
    struct Finder {
        markdown: bool,
        imports_routes: bool,
        glob: bool,
        literal_path: bool,
        dynamic_path: bool,
    }
    impl<'ast> Visit<'ast> for Finder {
        fn visit_use_name(&mut self, name: &'ast syn::UseName) {
            self.imports_routes |= name.ident == "PageRoutes";
        }

        fn visit_use_rename(&mut self, name: &'ast syn::UseRename) {
            self.imports_routes |= name.ident == "PageRoutes";
        }

        fn visit_use_glob(&mut self, _: &'ast syn::UseGlob) {
            self.glob = true;
        }

        fn visit_expr_method_call(&mut self, call: &'ast syn::ExprMethodCall) {
            if (call.method == "page" || (!self.markdown && call.method == "page_html"))
                && call.args.len() == 2
            {
                match &call.args[0] {
                    syn::Expr::Lit(literal) => {
                        if let syn::Lit::Str(path) = &literal.lit {
                            self.literal_path |= path.value().starts_with('/');
                        }
                    }
                    _ => self.dynamic_path = true,
                }
            }
            syn::visit::visit_expr_method_call(self, call);
        }
    }

    let app = root.join("src/app");
    if !app.join("mod.rs").is_file() || root.join("src/app.rs").is_file() {
        return Ok(false);
    }
    let mut declared = false;
    for entry in ["src/lib.rs", "src/main.rs"] {
        let Ok(source) = fs::read_to_string(root.join(entry)) else {
            continue;
        };
        if source.contains("router_from_spec(") || source.contains("proa:route-specs") {
            return Ok(false);
        }
        declared |= syn::parse_file(&source).is_ok_and(|file| {
            file.items.iter().any(
                |item| matches!(item, syn::Item::Mod(m) if m.ident == "app" && m.content.is_none()),
            )
        });
    }
    if !declared {
        return Ok(false);
    }
    for path in rust_files(&app)? {
        let source = fs::read_to_string(path)?;
        if source.contains("page")
            && syn::parse_file(&source).is_ok_and(|file| {
                let mut finder = Finder {
                    markdown,
                    ..Finder::default()
                };
                finder.visit_file(&file);
                // A glob may import PageRoutes via a parent or prelude. Only
                // accept computed paths if the trait import is unambiguous.
                (finder.imports_routes && (finder.literal_path || finder.dynamic_path))
                    || (finder.glob && finder.literal_path)
            })
        {
            return Ok(true);
        }
    }
    Ok(false)
}

fn has_rsjs_impl(source: &str) -> bool {
    use syn::visit::Visit;

    struct Finder(bool);
    impl<'ast> Visit<'ast> for Finder {
        fn visit_item_impl(&mut self, item: &'ast syn::ItemImpl) {
            self.0 |= item.attrs.iter().any(|attr| {
                attr.path()
                    .segments
                    .last()
                    .is_some_and(|segment| segment.ident == "rsjs")
            });
            syn::visit::visit_item_impl(self, item);
        }
    }

    source.contains("rsjs")
        && syn::parse_file(source).is_ok_and(|file| {
            let mut finder = Finder(false);
            finder.visit_file(&file);
            finder.0
        })
}

pub(crate) fn site_check_with_config(
    root: PathBuf,
    config: &crate::config::ProjectConfig,
) -> Result<SiteCheckReport> {
    let mut report = SiteCheckReport {
        root: root.clone(),
        errors: Vec::new(),
        warnings: Vec::new(),
    };

    let application_first = config.application.is_some();
    let app_directory = application_first && uses_app_directory(&root);
    let markdown = if application_first {
        let lock = crate::config::load_component_lock(&root)?;
        lock.scaffold_markdown() == Some(true)
            && lock.scaffold_capabilities().any(|id| id == "base:site")
    } else {
        false
    };
    let required: &[&str] = if app_directory {
        if !has_app_router(&root, markdown)? {
            report.errors.push(if markdown {
                "Markdown representation contract is missing a `.page()` registration under src/app".into()
            } else {
                "declare `mod app;` and register a Page with `.page()` or `.page_html()` under src/app".into()
            });
        }
        check_declared_modules(&root, APP_ROUTER, &mut report)?;
        check_declared_modules(&root, "src/lib.rs", &mut report)?;
        &[APP_ROUTER, "src/components/mod.rs", "src/endpoints/mod.rs"]
    } else if site_routes_in_library(&root) {
        &[
            "src/lib.rs",
            "src/main.rs",
            "src/components/mod.rs",
            "src/layouts/mod.rs",
            "public/styles.css",
        ]
    } else if application_first {
        &[
            "src/pages/mod.rs",
            "src/components/mod.rs",
            "src/layouts/mod.rs",
            "src/endpoints/mod.rs",
            "src/routes.rs",
            "src/app.rs",
            "src/config.rs",
            "src/error.rs",
            "src/static_assets.rs",
        ]
    } else if !root.join("src/routes.rs").is_file()
        && !root.join("src/pages/mod.rs").is_file()
        && has_app_router(&root, false)?
    {
        // A mixed site still needs all of the files used by its starter.
        &[]
    } else {
        &[
            "src/pages/mod.rs",
            "src/components/mod.rs",
            "src/layouts/mod.rs",
            "src/data/mod.rs",
        ]
    };
    for rel in required {
        if !root.join(rel).exists() {
            report.errors.push(format!("missing {rel}"));
        }
    }

    if root.join("src/islands").exists() {
        report
            .errors
            .push("src/islands should not be generated for this site convention".to_string());
    }

    if application_first {
        // Capability checks follow application code after users replace starter pages.
        let sources = rust_files(&root.join("src"))?
            .into_iter()
            .map(fs::read_to_string)
            .collect::<std::io::Result<Vec<_>>>()?;
        let has_source = |needle: &str| sources.iter().any(|source| source.contains(needle));
        // Sites from proa-cli 0.2.2 and earlier declare their modules in
        // `src/main.rs`. Cargo builds that binary alongside every `tests/`
        // target, and the linked plan for a test target has no entry for an
        // RSJS component compiled into the binary.
        if !root.join("src/lib.rs").is_file() && sources.iter().any(|src| has_rsjs_impl(src)) {
            let crate_name = crate::util::cargo_package_name(&root)
                .map_or_else(|| "<crate_name>".to_string(), |name| name.replace('-', "_"));
            report.warnings.push(format!(
                "this site declares its modules in `src/main.rs` and has RSJS components, so `proa test` cannot build its `tests/` targets (\"final RSJS plan ... has no component definition\"); move the `mod` declarations into a new `src/lib.rs` as `pub mod`, then import them in `src/main.rs` and `tests/*.rs` with `use {crate_name}::...` instead of `mod` and `#[path]`"
            ));
        }
        if domain_root_is_empty(&root.join("src/models"))
            || domain_root_is_empty(&root.join("src/services"))
        {
            report.errors.push(
                "empty domain roots must not be generated; create models/services on demand"
                    .to_string(),
            );
        }
        let database = config.database.as_ref().map(|value| value.driver);
        if database == Some(crate::config::DatabaseDriver::Sqlite) {
            let manual = config
                .database
                .as_ref()
                .map(|value| value.integration.as_str())
                .filter(|value| !value.is_empty())
                == Some("manual");
            let required_database_files: &[&str] = if manual {
                &["src/db.rs", "data/.gitkeep", "migrations/.gitkeep"]
            } else {
                &[
                    "src/db.rs",
                    "src/loader.rs",
                    "data/.gitkeep",
                    "migrations/.gitkeep",
                ]
            };
            for rel in required_database_files {
                if !root.join(rel).exists() {
                    report
                        .errors
                        .push(format!("SQLite capability is missing {rel}"));
                }
            }
            if manual {
                report.warnings.push(format!(
                    "SQLite is installed with manual integration pending; add {}, connect the pool, and place it in application state",
                    module_declaration(&root, "db")
                ));
            } else {
                if !has_source("DataResolver::request_scope") {
                    report.errors.push(
                        "SQLite application does not create a request-scoped DataResolver"
                            .to_string(),
                    );
                }
            }
        }
        if markdown {
            if !has_source("MdRenderSync") && !has_source("MdRender<") {
                report.errors.push(
                    "Markdown representation contract is missing `MdRenderSync` or `MdRender`"
                        .into(),
                );
            }
            if !app_directory
                && !has_source("explicit_markdown(")
                && !has_source("explicit_markdown_async_with_loader(")
            {
                report.errors.push(
                    "Markdown representation contract is missing `explicit_markdown(`".into(),
                );
            }
            let document_renders_markdown = if app_directory {
                sources.iter().any(|source| {
                    source
                        .lines()
                        .any(|line| line.trim() == "// proa:document-root")
                        && source.contains("MdRender")
                })
            } else {
                fs::read_to_string(root.join("src/layouts/root.rs"))
                    .is_ok_and(|source| source.contains("MdRender"))
            };
            if document_renders_markdown {
                report
                    .errors
                    .push("the document root must remain HTML-only".into());
            }
        }
        let validation = crate::config::validate_build_config(&root, config);
        report.errors.extend(validation.errors);
        report.warnings.extend(validation.warnings);
        for rel in [
            ".vscode/extensions.json",
            ".vscode/settings.json",
            ".vscode/tasks.json",
        ] {
            let path = root.join(rel);
            if path.exists()
                && fs::read_to_string(&path)
                    .ok()
                    .and_then(|source| serde_json::from_str::<serde_json::Value>(&source).ok())
                    .is_none()
            {
                report.errors.push(format!("{rel} is not valid JSON"));
            }
        }
        validate_component_hashes(&root, &mut report)?;
        validate_migration_pairs(&root, &mut report)?;
    }

    let pages_dir = root.join("src/pages");
    if pages_dir.exists() {
        for file in rust_files(&pages_dir)? {
            if file.file_name().and_then(|name| name.to_str()) == Some("mod.rs") {
                continue;
            }
            let source =
                fs::read_to_string(&file).with_context(|| format!("read {}", file.display()))?;
            if !source.contains("fn handler") && !source.contains("fn render") {
                // proa-perf-ok: CLI validation builds diagnostic messages outside SSR render paths
                report.errors.push(format!(
                    "{} does not expose a handler or render function",
                    display_rel(&root, &file)
                ));
            }
        }
    }

    Ok(report)
}

/// Check unconditionally declared modules without prescribing the names of
/// the state, document, or layout files. Cargo resolves cfg and path attributes.
fn check_declared_modules(root: &Path, entry: &str, report: &mut SiteCheckReport) -> Result<()> {
    let path = root.join(entry);
    if !path.is_file() {
        return Ok(());
    }
    let source = fs::read_to_string(&path)?;
    let file = match syn::parse_file(&source) {
        Ok(file) => file,
        Err(error) => {
            report.errors.push(format!("{entry}: {error}"));
            return Ok(());
        }
    };
    for item in file.items {
        let syn::Item::Mod(module) = item else {
            continue;
        };
        if module.content.is_some() || !module.attrs.is_empty() {
            continue;
        }
        let name = module.ident.to_string();
        let base = path.parent().unwrap().join(name.trim_start_matches("r#"));
        if !base.with_extension("rs").is_file() && !base.join("mod.rs").is_file() {
            report
                .errors
                .push(format!("{entry} declares missing module `{name}`"));
        }
    }
    Ok(())
}

fn domain_root_is_empty(path: &Path) -> bool {
    if !path.is_dir() {
        return false;
    }
    fs::read_dir(path)
        .ok()
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .all(|entry| entry.file_name() == "mod.rs")
}

fn validate_component_hashes(root: &Path, report: &mut SiteCheckReport) -> Result<()> {
    let lock_path = root.join(crate::config::LOCK_FILE);
    if !lock_path.is_file() {
        return Ok(());
    }
    let lock: serde_json::Value = serde_json::from_str(&fs::read_to_string(&lock_path)?)?;
    let Some(components) = lock
        .get("components")
        .and_then(serde_json::Value::as_object)
    else {
        return Ok(());
    };
    for (component, value) in components {
        let Some(files) = value.get("files").and_then(serde_json::Value::as_object) else {
            continue;
        };
        for (relative, expected) in files {
            let path = root.join(relative);
            let actual = fs::read(&path)
                .ok()
                .map(|bytes| format!("sha256:{:x}", HexDisplay(&Sha256::digest(bytes))));
            if actual.as_deref() != expected.as_str() {
                report.errors.push(format!(
                    "component {component} has local drift in {relative}"
                ));
            }
        }
    }
    Ok(())
}

fn validate_migration_pairs(root: &Path, report: &mut SiteCheckReport) -> Result<()> {
    let directory = root.join("migrations");
    if !directory.is_dir() {
        return Ok(());
    }
    let mut up = std::collections::BTreeSet::new();
    let mut down = std::collections::BTreeSet::new();
    for entry in fs::read_dir(directory)? {
        let name = entry?.file_name().to_string_lossy().into_owned();
        if let Some(base) = name.strip_suffix(".up.sql") {
            up.insert(base.to_string());
        } else if let Some(base) = name.strip_suffix(".down.sql") {
            down.insert(base.to_string());
        }
    }
    for missing in up.difference(&down) {
        report
            .errors
            .push(format!("migration {missing} is missing its .down.sql pair"));
    }
    for missing in down.difference(&up) {
        report
            .errors
            .push(format!("migration {missing} is missing its .up.sql pair"));
    }
    Ok(())
}

pub fn print_site_check(report: &SiteCheckReport, json: bool) -> Result<()> {
    if json {
        println!("{}", serde_json::to_string_pretty(report)?);
        return Ok(());
    }

    if report.errors.is_empty() {
        println!("Proa site check passed for {}", report.root.display());
    } else {
        for error in &report.errors {
            eprintln!("error: {error}");
        }
    }
    for warning in &report.warnings {
        eprintln!("warning: {warning}");
    }
    Ok(())
}

pub fn site_routes(root: Option<PathBuf>) -> Result<Vec<RouteInfo>> {
    let root = resolve_root(root)?;
    let config = crate::config::load_project_config(&root)?;
    if config.application.is_some() {
        if uses_app_directory(&root) {
            let source = fs::read_to_string(root.join(APP_ROUTER))
                .with_context(|| format!("read {APP_ROUTER}"))?;
            let mut routes = registered_routes::app_routes(&source)?;
            for route in &mut routes {
                if !root.join(&route.file).is_file() {
                    let module = route.file.with_extension("").join("mod.rs");
                    route.file = if root.join(&module).is_file() {
                        module
                    } else {
                        APP_ROUTER.into()
                    };
                }
            }
            // Different handler expressions may both resolve to the router
            // file. Report each resulting row once, preserving GET-first order.
            let mut seen = std::collections::BTreeSet::new();
            routes.retain(|route| seen.insert(route.clone()));
            return Ok(routes);
        }
        let (router_file, home_file, health_file) = if site_routes_in_library(&root) {
            ("src/lib.rs", "src/lib.rs", "src/lib.rs")
        } else {
            (
                "src/routes.rs",
                "src/pages/home.rs",
                "src/endpoints/health.rs",
            )
        };
        let generated_routes = fs::read_to_string(root.join(router_file)).unwrap_or_default();
        let markdown = generated_routes.contains(".route(\"/index.md\"");
        let mut routes = vec![RouteInfo {
            method: "GET",
            path: "/".to_string(),
            kind: "page",
            representations: if markdown {
                "html · md:/index.md".to_string()
            } else {
                "html".to_string()
            },
            file: PathBuf::from(home_file),
        }];
        if markdown {
            routes.push(RouteInfo {
                method: "GET",
                path: "/index.md".to_string(),
                kind: "representation",
                representations: "markdown".to_string(),
                file: PathBuf::from(home_file),
            });
        }
        for path in ["/healthz", "/readyz"] {
            routes.push(RouteInfo {
                method: "GET",
                path: path.to_string(),
                kind: "endpoint",
                representations: "json".to_string(),
                file: PathBuf::from(health_file),
            });
        }
        for line in generated_routes.lines() {
            let trimmed = line.trim();
            if !trimmed.starts_with("Route::endpoint(\"") {
                continue;
            }
            let Some(route_path) = trimmed
                .strip_prefix("Route::endpoint(\"")
                .and_then(|rest| rest.split('\"').next())
            else {
                continue;
            };
            if route_path == "/" || routes.iter().any(|route| route.path == route_path) {
                continue;
            }
            let (kind, module, method) = if let Some(rest) = trimmed.split("pages::").nth(1) {
                ("page", rest.split("::").next().unwrap_or("unknown"), "GET")
            } else if let Some(rest) = trimmed.split("endpoints::").nth(1) {
                let method = ["get", "post", "put", "patch", "delete"]
                    .into_iter()
                    .find(|method| trimmed.contains(&format!("routing::{method}(")))
                    .unwrap_or("get");
                (
                    "endpoint",
                    rest.split("::").next().unwrap_or("unknown"),
                    match method {
                        "post" => "POST",
                        "put" => "PUT",
                        "patch" => "PATCH",
                        "delete" => "DELETE",
                        _ => "GET",
                    },
                )
            } else {
                continue;
            };
            let markdown_alias = format!("{route_path}.md");
            let has_markdown = kind == "page"
                && (trimmed.contains("::handler_with_markdown_alias)")
                    || generated_routes.contains(&format!(".route(\"{markdown_alias}\"")));
            routes.push(RouteInfo {
                method,
                path: route_path.to_string(),
                kind,
                representations: if has_markdown {
                    format!("html · md:{markdown_alias}")
                } else if kind == "page" {
                    "html".to_string()
                } else {
                    "response".to_string()
                },
                file: PathBuf::from(format!("src/{}s/{module}.rs", kind)),
            });
            if has_markdown {
                routes.push(RouteInfo {
                    method: "GET",
                    path: markdown_alias,
                    kind: "representation",
                    representations: "markdown".to_string(),
                    file: PathBuf::from(format!("src/pages/{module}.rs")),
                });
            }
        }
        routes.sort_by(|left, right| left.path.cmp(&right.path));
        return Ok(routes);
    }
    let pages_dir = root.join("src/pages");
    let mut routes = Vec::new();
    if !pages_dir.exists() {
        return Ok(routes);
    }

    for file in rust_files(&pages_dir)? {
        if file.file_name().and_then(|name| name.to_str()) == Some("mod.rs") {
            continue;
        }
        let rel = file.strip_prefix(&pages_dir).unwrap_or(&file);
        routes.push(RouteInfo {
            method: "GET",
            path: route_path_for_page(rel),
            kind: "page",
            representations: "html".to_string(),
            file: display_rel_path(&root, &file),
        });
    }
    routes.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(routes)
}

pub fn print_routes(routes: &[RouteInfo], json: bool) -> Result<()> {
    if json {
        println!("{}", serde_json::to_string_pretty(routes)?);
        return Ok(());
    }

    println!("METHOD  PATH                             KIND            REPRESENTATIONS             SOURCE");
    for route in routes {
        println!(
            "{:<7} {:<32} {:<15} {:<27} {}",
            route.method,
            route.path,
            route.kind,
            route.representations,
            route.file.display()
        );
    }
    Ok(())
}

impl ScaffoldPlan {
    fn new(root: PathBuf) -> Self {
        Self {
            root,
            operations: Vec::new(),
            warnings: Vec::new(),
            follow_up: Vec::new(),
        }
    }

    fn write_file(&mut self, path: PathBuf, content: String) {
        self.operations.push(PlanOperation::WriteFile {
            description: "write file".to_string(),
            path,
            bytes: content.len(),
            content,
        });
    }

    fn write_template(&mut self, path: PathBuf, source: String) -> Result<()> {
        let formatted = format_generated_rust(&path, &source)?;
        self.write_file(path, formatted);
        Ok(())
    }

    fn append_line(&mut self, path: PathBuf, line: String, description: impl Into<String>) {
        self.operations.push(PlanOperation::AppendLine {
            path,
            line,
            description: description.into(),
        });
    }
}

/// Spell `value` as a Rust string literal, escaping quotes, backslashes, and
/// control characters. Every user-supplied string spliced into generated Rust
/// goes through this.
pub(crate) fn rust_string_literal(value: &str) -> String {
    proc_macro2::Literal::string(value).to_string()
}

/// Whether the site renders the managed document head.
///
/// Generated pages wrap themselves in the site's `RootDocument`, so its source
/// in `src/layouts/root.rs` decides. A managed root declares `ROLE = LAYOUT`
/// or renders the `cx.head()` outlet. A root from an earlier CLI takes a
/// `title` field and writes `<title>` itself. Comments never count. A site
/// without a readable root layout gets the current, managed shape.
pub(crate) fn site_manages_head(root: &Path) -> bool {
    let Ok(source) = fs::read_to_string(root.join("src/layouts/root.rs")) else {
        return true;
    };
    let Ok(file) = syn::parse_file(&source) else {
        return true;
    };
    let mut title_field = false;
    for item in &file.items {
        match item {
            syn::Item::Struct(item) if item.ident == "RootDocument" => {
                title_field = item
                    .fields
                    .iter()
                    .any(|field| field.ident.as_ref().is_some_and(|ident| ident == "title"));
            }
            syn::Item::Impl(item) => {
                let layout = item.items.iter().any(|item| {
                    matches!(item, syn::ImplItem::Const(constant)
                        if constant.ident == "ROLE"
                            && matches!(&constant.expr, syn::Expr::Path(path)
                                if path.path.segments.last().is_some_and(|segment| segment.ident == "LAYOUT")))
                });
                if layout {
                    return true;
                }
            }
            _ => {}
        }
    }
    renders_head_outlet(quote::ToTokens::into_token_stream(file)) || !title_field
}

/// Find a `.head()` call with no arguments anywhere, including inside
/// template macros, whose bodies `syn` leaves as tokens.
fn renders_head_outlet(tokens: proc_macro2::TokenStream) -> bool {
    use proc_macro2::{Delimiter, TokenTree};
    let tokens: Vec<TokenTree> = tokens.into_iter().collect();
    tokens.windows(3).any(|window| {
        matches!(window, [TokenTree::Punct(dot), TokenTree::Ident(name), TokenTree::Group(arguments)]
            if dot.as_char() == '.'
                && name == "head"
                && arguments.delimiter() == Delimiter::Parenthesis
                && arguments.stream().is_empty())
    }) || tokens.iter().any(
        |token| matches!(token, TokenTree::Group(group) if renders_head_outlet(group.stream())),
    )
}

pub(crate) fn format_generated_rust(path: &Path, source: &str) -> Result<String> {
    let formatted = crate::fmt::format_file(path, source)?;
    if !formatted.diagnostics.is_empty() {
        bail!(
            "Proa formatting failed for generated {}: {:?}",
            path.display(),
            formatted.diagnostics
        );
    }
    let verification = crate::fmt::verify_render_preserving(path, source, &formatted.output);
    if !verification.is_empty() {
        bail!(
            "Proa formatting changed render semantics for generated {}: {:?}",
            path.display(),
            verification
        );
    }
    Ok(formatted.output)
}

fn finish_plan(plan: ScaffoldPlan, dry_run: Option<DryRunFormat>, force: bool) -> Result<()> {
    if let Some(format) = dry_run {
        match format {
            DryRunFormat::Text => print_plan(&plan),
            DryRunFormat::Json => println!("{}", serde_json::to_string_pretty(&plan)?),
        }
        return Ok(());
    }

    preflight(&plan, force)?;
    apply_plan(&plan, force)?;
    print_plan(&plan);
    Ok(())
}

fn print_plan(plan: &ScaffoldPlan) {
    for operation in &plan.operations {
        match operation {
            PlanOperation::WriteFile { path, .. } => println!("create {}", path.display()),
            PlanOperation::AppendLine { path, .. } => println!("update {}", path.display()),
        }
    }
    for warning in &plan.warnings {
        eprintln!("warning: {warning}");
    }
    if !plan.follow_up.is_empty() {
        println!("\nNext steps:");
        for step in &plan.follow_up {
            println!("- {step}");
        }
    }
}

fn preflight(plan: &ScaffoldPlan, force: bool) -> Result<()> {
    if force {
        return Ok(());
    }

    for operation in &plan.operations {
        if let PlanOperation::WriteFile { path, .. } = operation {
            if path.exists() {
                bail!(
                    "{} already exists (use --force to overwrite)",
                    path.display()
                );
            }
        }
    }
    Ok(())
}

fn apply_plan(plan: &ScaffoldPlan, force: bool) -> Result<()> {
    // Journal each file's prior state so a mid-plan failure rolls everything
    // back instead of leaving a half-written project.
    let mut journal: Vec<(PathBuf, Option<String>)> = Vec::new();
    let outcome = apply_operations(plan, force, &mut journal);
    if outcome.is_err() {
        rollback(&journal);
    }
    outcome
}

fn apply_operations(
    plan: &ScaffoldPlan,
    force: bool,
    journal: &mut Vec<(PathBuf, Option<String>)>,
) -> Result<()> {
    for operation in &plan.operations {
        match operation {
            PlanOperation::WriteFile { path, content, .. } => {
                if path.exists() && !force {
                    bail!(
                        "{} already exists (use --force to overwrite)",
                        path.display()
                    );
                }
                if let Some(parent) = path.parent() {
                    fs::create_dir_all(parent)
                        .with_context(|| format!("create {}", parent.display()))?;
                }
                journal.push((path.clone(), fs::read_to_string(path).ok()));
                fs::write(path, content).with_context(|| format!("write {}", path.display()))?;
            }
            PlanOperation::AppendLine { path, line, .. } => {
                if let Some(parent) = path.parent() {
                    fs::create_dir_all(parent)
                        .with_context(|| format!("create {}", parent.display()))?;
                }
                let mut current = fs::read_to_string(path).unwrap_or_default();
                if !current
                    .lines()
                    .any(|existing| existing.trim() == line.trim())
                {
                    journal.push((path.clone(), fs::read_to_string(path).ok()));
                    insert_module_line(&mut current, line);
                    fs::write(path, current)
                        .with_context(|| format!("update {}", path.display()))?;
                }
            }
        }
    }
    Ok(())
}

fn rollback(journal: &[(PathBuf, Option<String>)]) {
    for (path, prior) in journal.iter().rev() {
        let restored = match prior {
            Some(content) => fs::write(path, content),
            None => fs::remove_file(path),
        };
        if restored.is_err() {
            eprintln!(
                "warning: could not roll back {} after a failed scaffold",
                path.display()
            );
        }
    }
}

struct ModuleTarget {
    leaf: String,
    file_path: PathBuf,
    mod_updates: Vec<(PathBuf, String)>,
}

impl ModuleTarget {
    fn new(root: &Path, bucket: &str, raw_name: &str) -> Result<Self> {
        let parts: Vec<String> = raw_name
            .split('/')
            .filter(|part| !part.is_empty())
            .map(snake_case)
            .collect();
        if parts.is_empty() {
            bail!("name cannot be empty");
        }
        let leaf = parts.last().cloned().unwrap();
        let base = root.join("src").join(bucket);
        let mut dir = base.clone();
        let mut mod_updates = Vec::new();

        for (index, part) in parts.iter().enumerate() {
            let mod_path = if index == 0 {
                base.join("mod.rs")
            } else {
                base.join(parts[..index].join("/")).join("mod.rs")
            };
            mod_updates.push((mod_path, part.clone()));
            if index + 1 < parts.len() {
                dir.push(part);
            }
        }

        Ok(Self {
            leaf,
            file_path: dir.join(format!("{}.rs", parts.last().unwrap())),
            mod_updates,
        })
    }

    fn plan_mod_updates(&self, plan: &mut ScaffoldPlan) {
        for (path, name) in &self.mod_updates {
            // A private module is already visible to its parent router.
            if fs::read_to_string(path).is_ok_and(|src| declares_module(&src, name)) {
                continue;
            }
            plan.append_line(
                path.clone(),
                format!("pub mod {name};"),
                "add module export",
            );
        }
    }

    fn module_path(&self) -> String {
        self.mod_updates
            .iter()
            .map(|(_, name)| name.as_str())
            .collect::<Vec<_>>()
            .join("::")
    }

    fn app_layout(root: &Path, raw_name: &str, document: bool) -> Result<Self> {
        let name = raw_name.trim_matches('/');
        if name.is_empty() {
            bail!("name cannot be empty");
        }
        let suffix = if document { "document" } else { "layout" };
        let target = Self::new(root, "app", &format!("{name}_{suffix}"))?;
        if reserved_app_module(&target.mod_updates[0].1)
            || syn::parse_str::<syn::Ident>(&pascal_case(&target.leaf)).is_err()
        {
            bail!("choose a layout name that can be used as a Rust module in {APP_ROUTER}");
        }
        for (path, part) in &target.mod_updates {
            if syn::parse_str::<syn::Ident>(part).is_err() {
                bail!("`{part}` cannot be used as a Rust module name");
            }
            let base = path.parent().unwrap().join(part);
            let flat = base.with_extension("rs");
            if (flat != target.file_path && flat.exists())
                || (flat == target.file_path && base.join("mod.rs").exists())
            {
                bail!("layout conflicts with existing module `{part}`");
            }
        }
        Ok(target)
    }
}

/// Keep generated pages and layouts with their sibling file modules. Use the
/// parsed top-level items so comments, inline modules and test code cannot
/// supply a spurious insertion point. Leave the rest of the file untouched.
pub(crate) fn insert_module_line(source: &mut String, line: &str) {
    use syn::spanned::Spanned;
    let newline = if source.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    // syn strips the BOM and shebang before assigning byte offsets.
    let bom = usize::from(source.starts_with('\u{feff}')) * '\u{feff}'.len_utf8();
    let mut offset = source.len();
    if let Ok(file) = syn::parse_file(source) {
        let prefix = bom + file.shebang.as_ref().map_or(0, String::len);
        if let Some(first) = file.items.first() {
            offset = prefix + first.span().byte_range().start;
            // syn includes attributes in the span but skips ordinary line
            // comments. Keep an attached comment or lint suppression with
            // the first item when there is no module group to insert after.
            let before = source[prefix..offset].trim_end_matches([' ', '\t']);
            offset = prefix + before.len();
            for line in before.split_inclusive('\n').rev() {
                let comment = line.trim_start();
                if !comment.starts_with("//")
                    || comment.starts_with("//!")
                    || comment.contains("*/")
                {
                    break;
                }
                offset -= line.len();
            }
        }
        for item in &file.items {
            match item {
                syn::Item::Mod(module) if module.semi.is_some() => {
                    offset = prefix + module.span().byte_range().end;
                    let rest = &source[offset..];
                    let tail = rest.split_once('\n').map_or(rest, |(line, _)| line);
                    if tail.trim().is_empty() || tail.trim_start().starts_with("//") {
                        offset += tail.len() + usize::from(tail.len() < rest.len());
                    }
                }
                syn::Item::Fn(_) => break,
                _ => {}
            }
        }
    }
    let separator = if offset == bom || source[..offset].ends_with('\n') {
        ""
    } else {
        newline
    };
    source.insert_str(offset, &format!("{separator}{line}{newline}"));
}

pub(crate) fn declares_module(source: &str, name: &str) -> bool {
    syn::parse_file(source).is_ok_and(|file| {
        file.items
            .iter()
            .any(|item| matches!(item, syn::Item::Mod(m) if m.ident == name))
    })
}

pub(crate) fn reserved_app_module(name: &str) -> bool {
    matches!(
        name,
        "endpoints" | "static_assets" | "axum" | "proa" | "tower_http" | "std"
    )
}

pub(crate) fn section_layout(root: &Path, name: &str) -> Result<String> {
    let layout = ModuleTarget::app_layout(root, name, false)?;
    let ty = pascal_case(&layout.leaf);
    let source = fs::read_to_string(&layout.file_path).unwrap_or_default();
    if source.contains("// proa:document-")
        || !syn::parse_file(&source).is_ok_and(|file| {
            file.items.iter().any(|item| matches!(item, syn::Item::Struct(s) if s.ident == ty && matches!(s.fields, syn::Fields::Unnamed(_))))
        })
    {
        bail!("expected a section layout from `proa generate layout {name} --section`");
    }
    Ok(format!("{}::{ty}", layout.module_path()))
}

pub fn resolve_root(root: Option<PathBuf>) -> Result<PathBuf> {
    if let Some(root) = root {
        return Ok(root);
    }

    let mut current = env::current_dir()?;
    loop {
        if current.join("Cargo.toml").exists() && current.join("src").exists() {
            return Ok(current);
        }
        if !current.pop() {
            bail!("could not find a Proa project root (pass --root)");
        }
    }
}

fn rust_files(root: &Path) -> Result<Vec<PathBuf>> {
    let mut files = Vec::new();
    collect_rust_files(root, &mut files)?;
    Ok(files)
}

fn collect_rust_files(root: &Path, files: &mut Vec<PathBuf>) -> Result<()> {
    for entry in fs::read_dir(root).with_context(|| format!("read {}", root.display()))? {
        let entry = entry?;
        let path = entry.path();
        if path.is_dir() {
            collect_rust_files(&path, files)?;
        } else if path.extension().and_then(|ext| ext.to_str()) == Some("rs") {
            files.push(path);
        }
    }
    Ok(())
}

fn route_path_for_page(rel: &Path) -> String {
    let mut parts: Vec<String> = rel
        .with_extension("")
        .components()
        .filter_map(|component| component.as_os_str().to_str().map(str::to_string))
        .collect();
    if parts.last().is_some_and(|part| part == "index") {
        parts.pop();
    }
    if parts.len() == 1 && parts[0] == "home" {
        return "/".to_string();
    }
    if parts.is_empty() {
        "/".to_string()
    } else {
        format!("/{}", parts.join("/").replace('_', "-"))
    }
}

fn display_rel(root: &Path, path: &Path) -> String {
    display_rel_path(root, path).display().to_string()
}

fn display_rel_path(root: &Path, path: &Path) -> PathBuf {
    path.strip_prefix(root).unwrap_or(path).to_path_buf()
}

fn snake_case(value: &str) -> String {
    normalize_case(value, '_')
}

fn kebab_case(value: &str) -> String {
    normalize_case(value, '-')
}

fn normalize_case(value: &str, separator: char) -> String {
    let mut out = String::new();
    let mut last_was_sep = false;
    for ch in value.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            last_was_sep = false;
        } else if !last_was_sep && !out.is_empty() {
            out.push(separator);
            last_was_sep = true;
        }
    }
    while out.ends_with(separator) {
        out.pop();
    }
    if out.is_empty() {
        out.push_str("generated");
    }
    if out.starts_with(|ch: char| ch.is_ascii_digit()) {
        out.insert(0, separator);
    }
    out
}

fn pascal_case(value: &str) -> String {
    let mut out = String::new();
    for part in value
        .split(|ch: char| !ch.is_ascii_alphanumeric())
        .filter(|part| !part.is_empty())
    {
        let mut chars = part.chars();
        if let Some(first) = chars.next() {
            out.push(first.to_ascii_uppercase());
            for ch in chars {
                out.push(ch.to_ascii_lowercase());
            }
        }
    }
    if out.is_empty() {
        out.push_str("Generated");
    }
    if out.starts_with(|ch: char| ch.is_ascii_digit()) {
        out.insert_str(0, "Generated");
    }
    out
}

fn fill(mut template: String, replacements: &[(&str, &str)]) -> String {
    for (needle, value) in replacements {
        template = template.replace(needle, value);
    }
    template
}

fn nav_data() -> String {
    "pub struct NavItem {\n    pub label: &'static str,\n    pub href: &'static str,\n}\n\npub const NAV_ITEMS: &[NavItem] = &[\n    NavItem { label: \"Home\", href: \"/\" },\n];\n".to_string()
}

// proa-perf-ok(scope): trusted scaffold emitter assembles Rust source, not response HTML

fn component_source(
    struct_name: &str,
    data_attr: &str,
    children: bool,
    asynchronous: bool,
    markdown: bool,
    recipe: bool,
) -> String {
    let base = if recipe {
        "use super::recipe::BASE_CLASS;\n"
    } else {
        "const BASE_CLASS: &str = \"rounded-lg border p-4\";\n"
    };
    let template = match (children, asynchronous) {
        (true, false) => {
            r#"use proa::{ClassList, DataLoader, WebContext, WebRenderSync, WriteError};
use proa::html_sync;

__BASE__
pub struct __STRUCT__<C = ()> {
    pub class: Option<&'static str>,
    pub children: C,
}

impl<C> __STRUCT__<C> {
    pub const fn new(children: C) -> Self {
        Self { class: None, children }
    }

    pub const fn class(mut self, class: &'static str) -> Self {
        self.class = Some(class);
        self
    }
}

impl<L, C> WebRenderSync<L> for __STRUCT__<C>
where
    L: DataLoader,
    C: WebRenderSync<L>,
{
    fn render(self, cx: &mut WebContext<L>) -> Result<(), WriteError> {
        let classes = ClassList::<2>::new().add(BASE_CLASS).add_opt(self.class);
        html_sync! {
            <div __DATA__ class={classes}>{self.children}</div>
        }
        .render(cx)
    }
}
"#
        }
        (false, false) => {
            r#"use proa::{ClassList, DataLoader, WebContext, WebRenderSync, WriteError};
use proa::html_sync;

__BASE__
#[derive(Debug, Clone, Copy, Default)]
pub struct __STRUCT__ {
    pub class: Option<&'static str>,
}

impl __STRUCT__ {
    pub const fn new() -> Self {
        Self { class: None }
    }

    pub const fn class(mut self, class: &'static str) -> Self {
        self.class = Some(class);
        self
    }
}

impl<L: DataLoader> WebRenderSync<L> for __STRUCT__ {
    fn render(self, cx: &mut WebContext<L>) -> Result<(), WriteError> {
        let classes = ClassList::<2>::new().add(BASE_CLASS).add_opt(self.class);
        html_sync! {
            <div __DATA__ class={classes}>"__STRUCT__"</div>
        }
        .render(cx)
    }
}
"#
        }
        (true, true) => {
            r#"use std::future::Future;

use proa::{ClassList, DataLoader, RenderOutcome, WebContext, WebRender, WriteError};
use proa::html;

__BASE__
pub struct __STRUCT__<C = ()> {
    pub class: Option<&'static str>,
    pub children: C,
}

impl<C> __STRUCT__<C> {
    pub const fn new(children: C) -> Self {
        Self { class: None, children }
    }

    pub const fn class(mut self, class: &'static str) -> Self {
        self.class = Some(class);
        self
    }
}

impl<L, C> WebRender<L> for __STRUCT__<C>
where
    L: DataLoader,
    C: WebRender<L>,
{
    fn render(self, cx: &mut WebContext<L>) -> RenderOutcome<impl Future<Output = Result<(), WriteError>>> {
        RenderOutcome::pending(async move {
            let classes = ClassList::<2>::new().add(BASE_CLASS).add_opt(self.class);
            html! {
                <div __DATA__ class={classes}>{self.children}</div>
            }
            .render(cx)
            .resolve()
            .await
        })
    }
}
"#
        }
        (false, true) => {
            r#"use std::future::Future;

use proa::{ClassList, DataLoader, RenderOutcome, WebContext, WebRender, WriteError};
use proa::html;

__BASE__
#[derive(Debug, Clone, Copy, Default)]
pub struct __STRUCT__ {
    pub class: Option<&'static str>,
}

impl __STRUCT__ {
    pub const fn new() -> Self {
        Self { class: None }
    }

    pub const fn class(mut self, class: &'static str) -> Self {
        self.class = Some(class);
        self
    }
}

impl<L: DataLoader> WebRender<L> for __STRUCT__ {
    fn render(self, cx: &mut WebContext<L>) -> RenderOutcome<impl Future<Output = Result<(), WriteError>>> {
        RenderOutcome::pending(async move {
            let classes = ClassList::<2>::new().add(BASE_CLASS).add_opt(self.class);
            html! {
                <div __DATA__ class={classes}>
                    {proa::await_component(async { proa::text::text("__STRUCT__") })}
                </div>
            }
            .render(cx)
            .resolve()
            .await
        })
    }
}
"#
        }
    };

    let markdown_source = if markdown {
        if children {
            r####"
use proa::{MdRenderSync, WriteBuf};
use proa::md_sync;

impl<L: proa::DataLoader, B, C> MdRenderSync<L, B> for __STRUCT__<C>
where
    B: WriteBuf,
    C: MdRenderSync<L, B>,
{
    fn render_md(self, cx: &mut WebContext<L, B>) -> Result<(), WriteError> {
        md_sync! { r###"
            ### __STRUCT__

            {self.children}
            "###
        }
        .render_md(cx)
    }
}
"####
        } else {
            r####"
use proa::{MdRenderSync, WriteBuf};
use proa::md_sync;

impl<L: proa::DataLoader, B: WriteBuf> MdRenderSync<L, B> for __STRUCT__ {
    fn render_md(self, cx: &mut WebContext<L, B>) -> Result<(), WriteError> {
        md_sync! { r###"__STRUCT__"### }.render_md(cx)
    }
}
"####
        }
    } else {
        ""
    };

    fill(
        format!("{template}{markdown_source}"),
        &[
            ("__BASE__", base),
            ("__STRUCT__", struct_name),
            ("__DATA__", data_attr),
        ],
    )
}

fn component_recipe_source(struct_name: &str) -> String {
    fill(
        r#"pub const BASE_CLASS: &str = "rounded-lg border p-4";

pub struct __STRUCT__Recipe {
    pub class: &'static str,
}

impl Default for __STRUCT__Recipe {
    fn default() -> Self {
        Self { class: BASE_CLASS }
    }
}
"#
        .to_string(),
        &[("__STRUCT__", struct_name)],
    )
}

fn app_layout_source(struct_name: &str) -> String {
    r#"use std::future::Future;

use proa::{html, DataLoader, RenderOutcome, WebContext, WebRender, WriteError};

pub struct __STRUCT__<C>(pub C);

impl<L: DataLoader, C: WebRender<L>> WebRender<L> for __STRUCT__<C> {
    fn render(
        self,
        cx: &mut WebContext<L>,
    ) -> RenderOutcome<impl Future<Output = Result<(), WriteError>>> {
        html! {
            <section data-section-layout>{self.0}</section>
        }
        .render(cx)
    }
}
"#
    .replace("__STRUCT__", struct_name)
}

fn section_layout_source(struct_name: &str) -> String {
    fill(
        r#"use proa::{DataLoader, WebContext, WebRenderSync, WriteError};
use proa::html_sync;

pub struct __STRUCT__<C> {
    pub content: C,
}

impl<C> __STRUCT__<C> {
    pub const fn new(content: C) -> Self {
        Self { content }
    }
}

impl<L, C> WebRenderSync<L> for __STRUCT__<C>
where
    L: DataLoader,
    C: WebRenderSync<L>,
{
    fn render(self, cx: &mut WebContext<L>) -> Result<(), WriteError> {
        html_sync! {
            <section class="mx-auto max-w-5xl px-6 py-12">{self.content}</section>
        }
        .render(cx)
    }
}
"#
        .to_string(),
        &[("__STRUCT__", struct_name)],
    )
}

/// A full document shell. In a managed-head site it is a `LAYOUT` that places
/// the head outlet, and its Page sets the metadata. An older site's shell
/// takes the title and description and writes them itself.
fn document_layout_source(struct_name: &str, managed_head: bool) -> String {
    let template = if managed_head {
        r#"// proa:document-root
use proa::{ComponentRole, DataLoader, WebContext, WebRenderSync, WriteError};
use proa::html_sync;

pub struct __STRUCT__<C> {
    pub content: C,
}

impl<L, C> WebRenderSync<L> for __STRUCT__<C>
where
    L: DataLoader,
    C: WebRenderSync<L>,
{
    const ROLE: ComponentRole = ComponentRole::LAYOUT;

    fn render(self, cx: &mut WebContext<L>) -> Result<(), WriteError> {
        html_sync! {
            <!DOCTYPE html>
            <html lang="en">
                <head>
                    <meta charset="utf-8" />
                    <meta name="viewport" content="width=device-width, initial-scale=1" />
                    {cx.head()}
                </head>
                <body>{self.content}</body>
            </html>
        }
        .render(cx)
    }
}
"#
    } else {
        r#"// proa:document-root
use proa::{raw_text_ok, DataLoader, WebContext, WebRenderSync, WriteError};
use proa::html_sync;

pub struct __STRUCT__<C> {
    pub title: &'static str,
    pub description: &'static str,
    pub content: C,
}

impl<L, C> WebRenderSync<L> for __STRUCT__<C>
where
    L: DataLoader,
    C: WebRenderSync<L>,
{
    fn render(self, cx: &mut WebContext<L>) -> Result<(), WriteError> {
        html_sync! {
            <!DOCTYPE html>
            <html lang="en">
                <head>
                    <meta charset="utf-8" />
                    <meta name="viewport" content="width=device-width, initial-scale=1" />
                    <title>{raw_text_ok(self.title)}</title>
                    <meta name="description" content={self.description} />
                </head>
                <body>{self.content}</body>
            </html>
        }
        .render(cx)
    }
}
"#
    };
    fill(template.to_string(), &[("__STRUCT__", struct_name)])
}

fn data_source(name: &str) -> String {
    if name == "routes" {
        "pub const ROUTES: &[&str] = &[\"/\"];\n".to_string()
    } else if name == "nav" {
        nav_data()
    } else {
        format!(
            "pub struct {}Item {{\n    pub label: &'static str,\n}}\n\npub const ITEMS: &[{}Item] = &[];\n",
            pascal_case(name),
            pascal_case(name)
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn site_errors(root: &Path) -> Vec<String> {
        site_check_with_config(root.into(), &Default::default())
            .unwrap()
            .errors
    }

    #[test]
    fn module_insertion_preserves_line_endings_and_ignores_nested_declarations() {
        for preamble in [
            "\u{feff}",
            "#!/usr/bin/env rust-script\n",
            "\u{feff}#!/bin/rust\n",
        ] {
            for modules in ["", "mod café;\n"] {
                let mut source = format!("{preamble}{modules}fn router() {{}}\n");
                insert_module_line(&mut source, "pub mod about;");
                assert_eq!(
                    source,
                    format!("{preamble}{modules}pub mod about;\nfn router() {{}}\n")
                );
            }
        }
        let mut router =
            "// café\r\nmod home; // entry\r\n\r\nfn router() {}\r\nmod tests { mod inner; }\r\n"
                .to_owned();
        insert_module_line(&mut router, "pub mod about;");
        assert_eq!(router, "// café\r\nmod home; // entry\r\npub mod about;\r\n\r\nfn router() {}\r\nmod tests { mod inner; }\r\n");
        let mut empty = String::new();
        insert_module_line(&mut empty, "pub mod about;");
        assert_eq!(empty, "pub mod about;\n");
        let mut custom = "#![allow(dead_code)]\n#[cfg(unix)]\nfn router() {}".to_owned();
        insert_module_line(&mut custom, "pub mod about;");
        assert!(custom.starts_with("#![allow(dead_code)]\npub mod about;\n#[cfg(unix)]"));
        let item =
            "// Required by the router macro.\r\n// Keep this import.\r\nuse axum::Router;\r\n";
        for header in [
            "",
            "//! Site routes\r\n",
            "// Copyright\r\n\r\n",
            "#![allow(dead_code)]\r\n",
        ] {
            let mut source = format!("{header}{item}");
            insert_module_line(&mut source, "pub mod about;");
            assert_eq!(source, format!("{header}pub mod about;\r\n{item}"));
        }
    }

    #[test]
    fn site_check_recognizes_only_declared_app_routers() {
        let site = tempfile::tempdir().unwrap();
        let root = site.path();
        fs::create_dir_all(root.join("src/app")).unwrap();
        let app = root.join("src/app/mod.rs");
        let entry = root.join("src/lib.rs");
        let route = r#"use proa::axum::PageRoutes; fn routes() { Router::new().page("/", Home); }"#;
        fs::write(&app, route).unwrap();
        assert!(!site_errors(root).is_empty());
        fs::write(&entry, "mod app {}").unwrap();
        assert!(!site_errors(root).is_empty());
        fs::write(&entry, "pub mod app;").unwrap();
        assert!(site_errors(root).is_empty());

        for source in [
            r#"use proa::axum::PageRoutes; // Router::new().page("/", Home)"#,
            "use proa::axum::PageRoutes; fn f() { query.page(1, 20); }",
            "use super::*; fn f() { query.page(offset, limit); }",
            r#"use super::*; fn f() { query.page("next", limit); }"#,
            "fn f() { query.page(offset, limit); }",
        ] {
            fs::write(&app, source).unwrap();
            assert!(site_errors(root).iter().any(|e| e.contains("src/pages")));
        }
        fs::write(&app, route).unwrap();
        fs::write(root.join("src/app.rs"), "").unwrap();
        assert!(!site_errors(root).is_empty());
    }

    #[test]
    fn site_check_allows_nested_pages_and_preserves_starter_checks() {
        let site = tempfile::tempdir().unwrap();
        let root = site.path();
        fs::create_dir_all(root.join("src/app/projects")).unwrap();
        fs::write(root.join("src/main.rs"), "mod app;").unwrap();
        fs::write(
            root.join("src/app/mod.rs"),
            "use proa::axum::PageRoutes; mod projects;",
        )
        .unwrap();
        for source in [
            "use proa::axum::PageRoutes as _; fn routes() { Router::new().page_html(routes::HOME, Home); }",
            r#"use proa::axum::*; fn routes() { Router::new().page("/", Home); }"#,
            r#"use super::*; fn routes() { Router::new().page_html("/", Home); }"#,
        ] {
            fs::write(root.join("src/app/projects/mod.rs"), source).unwrap();
            assert!(site_errors(root).is_empty(), "{source}");
        }

        fs::write(root.join("src/routes.rs"), "// proa:route-specs:start").unwrap();
        assert!(site_errors(root)
            .iter()
            .any(|e| e.contains("src/data/mod.rs")));
        let config = crate::config::ProjectConfig {
            application: Some(Default::default()),
            ..Default::default()
        };
        let report = site_check_with_config(root.into(), &config).unwrap();
        assert!(report.errors.iter().any(|e| e.contains("src/app.rs")));
    }

    #[test]
    fn apply_plan_rolls_back_files_on_mid_plan_failure() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().to_path_buf();
        let mut plan = ScaffoldPlan::new(root.clone());
        plan.write_file(root.join("ok.txt"), "hello".to_string());
        // Writing over a directory fails, aborting the plan midway.
        let blocked = root.join("blocked");
        fs::create_dir_all(&blocked).unwrap();
        plan.write_file(blocked.clone(), "nope".to_string());

        apply_plan(&plan, true).unwrap_err();
        assert!(
            !root.join("ok.txt").exists(),
            "files from the failed plan should be rolled back"
        );
    }

    #[test]
    fn apply_plan_rollback_restores_overwritten_files() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().to_path_buf();
        fs::write(root.join("keep.txt"), "original").unwrap();
        let mut plan = ScaffoldPlan::new(root.clone());
        plan.write_file(root.join("keep.txt"), "replaced".to_string());
        let blocked = root.join("blocked");
        fs::create_dir_all(&blocked).unwrap();
        plan.write_file(blocked.clone(), "nope".to_string());

        apply_plan(&plan, true).unwrap_err();
        assert_eq!(
            fs::read_to_string(root.join("keep.txt")).unwrap(),
            "original",
            "overwritten files should be restored on rollback"
        );
    }

    #[test]
    fn generate_component_updates_mod_file() {
        let temp = tempfile::tempdir().unwrap();
        fs::create_dir_all(temp.path().join("src/components")).unwrap();
        fs::write(temp.path().join("Cargo.toml"), "[package]\nname=\"demo\"\n").unwrap();
        fs::write(temp.path().join("src/components/mod.rs"), "").unwrap();

        generate_component(GenerateComponentOptions {
            name: "marketing-card".to_string(),
            root: Some(temp.path().to_path_buf()),
            folder: false,
            recipe: false,
            children: false,
            asynchronous: false,
            markdown: false,
            dry_run: None,
            force: false,
        })
        .unwrap();

        let module = fs::read_to_string(temp.path().join("src/components/mod.rs")).unwrap();
        assert!(module.contains("pub mod marketing_card;"));
        assert!(temp
            .path()
            .join("src/components/marketing_card.rs")
            .exists());

        let source =
            fs::read_to_string(temp.path().join("src/components/marketing_card.rs")).unwrap();
        assert!(source
            .contains("use proa::{ClassList, DataLoader, WebContext, WebRenderSync, WriteError};"));
        assert!(source.contains("impl<L: DataLoader> WebRenderSync<L> for MarketingCard"));
        assert!(source.contains("fn render(self, cx: &mut WebContext<L>)"));
        syn::parse_file(&source).expect("generated component must be valid Rust syntax");
    }

    #[test]
    fn generated_component_with_children_uses_default_writer() {
        let source = component_source(
            "MarketingCard",
            "data-marketing-card",
            true,
            false,
            false,
            false,
        );

        assert!(source.contains("impl<L, C> WebRenderSync<L> for MarketingCard<C>"));
        assert!(source.contains("C: WebRenderSync<L>"));
        syn::parse_file(&source).expect("generated child component must be valid Rust syntax");
    }

    #[test]
    fn generated_modules_pass_build_source_checks() {
        let project = tempfile::tempdir().unwrap();
        let root = Some(project.path().to_path_buf());
        fs::write(
            project.path().join("Cargo.toml"),
            "[package]\nname = \"app\"\nversion = \"0.1.0\"\n",
        )
        .unwrap();
        for (name, children) in [
            ("notice", false),
            (
                "account-settings-preferences-notification-subscription-panel",
                true,
            ),
        ] {
            generate_component(GenerateComponentOptions {
                name: name.into(),
                root: root.clone(),
                folder: children,
                recipe: children,
                children,
                asynchronous: true,
                markdown: true,
                dry_run: None,
                force: false,
            })
            .unwrap();
        }
        generate_layout(GenerateLayoutOptions {
            name: "section".into(),
            root,
            section: true,
            document: false,
            replace_root: false,
            dry_run: None,
            force: false,
        })
        .unwrap();
        let paths = [project.path().join("src")];
        fs::write(paths[0].join("lib.rs"), "mod components;\nmod layouts;\n").unwrap();
        let checked = crate::fmt::format_paths_with_options(&paths, true, true).unwrap();
        assert!(checked.diagnostics.is_empty(), "{:?}", checked.diagnostics);
        assert!(checked.changed.is_empty(), "{:?}", checked.changed);
        let lint = crate::lint::lint_paths(&paths, Default::default()).unwrap();
        assert!(
            lint.iter()
                .all(|diagnostic| diagnostic.severity == crate::diagnostic::Severity::Info),
            "{lint:?}"
        );
    }

    #[test]
    fn generated_layouts_use_default_writer() {
        for source in [
            section_layout_source("MarketingLayout"),
            document_layout_source("DocumentLayout", true),
            document_layout_source("DocumentLayout", false),
        ] {
            assert!(source.contains("impl<L, C> WebRenderSync<L>"));
            assert!(source.contains("C: WebRenderSync<L>"));
            assert!(source.contains("DataLoader"));
            assert!(!source.contains("WriteBuf"));
            syn::parse_file(&source).expect("generated layout must be valid Rust syntax");
        }
    }

    #[test]
    fn document_layouts_match_the_site_head_mode() {
        let managed = document_layout_source("DocumentLayout", true);
        assert!(managed.contains("const ROLE: ComponentRole = ComponentRole::LAYOUT;"));
        assert!(managed.contains("{cx.head()}"));
        assert!(!managed.contains("<title>"), "{managed}");
        assert!(!managed.contains("pub title"), "{managed}");

        let manual = document_layout_source("DocumentLayout", false);
        assert!(manual.contains("<title>{raw_text_ok(self.title)}</title>"));
        assert!(!manual.contains("ComponentRole"), "{manual}");
        assert!(!manual.contains("cx.head()"), "{manual}");
    }

    #[test]
    fn head_mode_follows_the_root_layout_not_comments() {
        let site = tempfile::tempdir().unwrap();
        let layout = site.path().join("src/layouts/root.rs");
        fs::create_dir_all(layout.parent().unwrap()).unwrap();
        let manual = "pub struct RootDocument<C> {\n    pub title: &'static str,\n    pub content: C,\n}\n\nfn render() {\n    html! { <head><title>{raw_text_ok(title)}</title></head> }\n}\n";
        for (source, managed) in [
            (document_layout_source("RootDocument", true), true),
            (manual.to_string(), false),
            // Commented-out managed code does not make an older root managed.
            (
                format!("// const ROLE: ComponentRole = ComponentRole::LAYOUT;\n// {{cx.head()}}\n{manual}"),
                false,
            ),
            // An older root migrated by hand keeps working with either signal.
            (manual.replace("<title>{raw_text_ok(title)}</title>", "{cx.head()}"), true),
            (
                format!("{manual}\nimpl<C> WebRender<L> for RootDocument<C> {{\n    const ROLE: ComponentRole = ComponentRole::LAYOUT;\n}}\n"),
                true,
            ),
        ] {
            fs::write(&layout, &source).unwrap();
            assert_eq!(site_manages_head(site.path()), managed, "{source}");
        }
        fs::remove_file(&layout).unwrap();
        assert!(site_manages_head(site.path()), "no root layout");
    }
}
