// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

//! Find statically registered paths in the Rust source of a scaffolded router.

use std::{collections::HashSet, path::PathBuf};

use anyhow::{bail, Context, Result};
use syn::visit::{self, Visit};

use super::{RouteInfo, APP_ROUTER};

/// Spell `/:id` and `/*path` captures as `/{id}` and `/{*path}`.
pub(crate) fn canonical_route(path: &str) -> String {
    path.split('/')
        .map(|segment| {
            if let Some(name) = segment.strip_prefix(':') {
                format!("{{{name}}}")
            } else if let Some(name) = segment.strip_prefix('*') {
                format!("{{*{name}}}")
            } else {
                segment.to_string()
            }
        })
        .collect::<Vec<_>>()
        .join("/")
}

/// Match PageRoutes: a capture has to occupy the whole last segment.
fn markdown_path(path: &str) -> String {
    let suffix = if path.ends_with(['/', '}']) {
        "/index.md"
    } else {
        ".md"
    };
    format!("{}{suffix}", path.trim_end_matches('/'))
}

// Match proa_framework_axum::route::navigation::register. Both kinds of Page
// reserve a GET route, even without a layout. Axum requires a catch-all to be
// last, so its marker is a sibling instead of a child.
fn navigation_path(path: &str) -> String {
    if let Some((parent, _)) = path.rsplit_once("/{*") {
        format!("{parent}/.proa-layout-catchall")
    } else if path == "/" {
        "/.proa-layout".to_owned()
    } else {
        format!("{path}/.proa-layout")
    }
}

fn registrations(source: &str) -> Result<RegisteredRoutes> {
    let file = syn::parse_file(source).context("parse the site router")?;
    let mut registrations = RegisteredRoutes::default();
    // Only inspect the starter's routing function. A helper is free to use
    // "/new" under a mount point such as "/blog", or to build a test router.
    // Without resolving calls we cannot treat its routes as top-level URLs.
    let marker = source
        .lines()
        .position(|line| line.trim() == "// proa:pages:end")
        .map(|index| index + 1);
    if let Some(owner) = marker.and_then(|line| {
        file.items.iter().find_map(|item| {
            let syn::Item::Fn(function) = item else {
                return None;
            };
            let span = function.block.brace_token.span;
            (span.open().start().line <= line && span.close().end().line >= line)
                .then_some(function)
        })
    }) {
        registrations.visit_item_fn(owner);
    } else {
        registrations.visit_file(&file);
    }
    Ok(registrations)
}

pub(super) fn app_routes(source: &str) -> Result<Vec<RouteInfo>> {
    let mut routes = registrations(source)?.routes;
    // Inspect the page first even if the outermost call registers a form
    // submission at the same URL. Only the page carries Markdown metadata.
    routes.sort_by(|left, right| {
        left.path
            .cmp(&right.path)
            .then_with(|| (left.method != "GET").cmp(&(right.method != "GET")))
    });
    Ok(routes)
}

/// Check names, suffixes, captures and wildcards with Axum's path matcher
/// before writing any files. Existing registrations may repeat across methods.
pub(crate) fn ensure_routes_unregistered<'a>(
    source: &str,
    canonical: &'a str,
    additional: impl IntoIterator<Item = &'a str>,
) -> Result<()> {
    let existing = registrations(source)?.paths;
    for path in std::iter::once(canonical).chain(additional) {
        // Compare one pair at a time. Existing methods or conditional
        // branches can overlap and must not hide subsequent conflicts.
        let mut candidate = matchit::Router::new();
        candidate
            .insert(path, ())
            .with_context(|| format!("invalid route path `{path}`"))?;
        if existing.iter().any(|route| {
            matches!(
                candidate.clone().insert(route.as_str(), ()),
                Err(matchit::InsertError::Conflict { .. })
            )
        }) {
            bail!("route path is already registered: {path}");
        }
    }
    Ok(())
}

pub(crate) fn ensure_page_unregistered(source: &str, path: &str, markdown: bool) -> Result<()> {
    let marker = navigation_path(path);
    let alias = markdown.then(|| markdown_path(path));
    ensure_routes_unregistered(
        source,
        path,
        std::iter::once(marker.as_str()).chain(alias.as_deref()),
    )
}

#[derive(Default)]
struct RegisteredRoutes {
    paths: HashSet<String>,
    spec_parent: String,
    routes: Vec<RouteInfo>,
}

fn string_argument(expr: &syn::Expr) -> Option<String> {
    match expr {
        syn::Expr::Lit(syn::ExprLit {
            lit: syn::Lit::Str(path),
            ..
        }) => Some(path.value()),
        syn::Expr::Paren(expr) => string_argument(&expr.expr),
        _ => None,
    }
}

fn associated_function(call: &syn::ExprCall) -> Option<(&syn::Ident, &syn::Ident)> {
    let syn::Expr::Path(function) = call.func.as_ref() else {
        return None;
    };
    let mut segments = function.path.segments.iter().rev();
    let method = &segments.next()?.ident;
    Some((&segments.next()?.ident, method))
}

struct RouteSpec<'a> {
    path: String,
    has_endpoint: bool,
    children: Option<&'a syn::Expr>,
}

impl<'a> RouteSpec<'a> {
    fn from_expr(expr: &'a syn::Expr) -> Option<Self> {
        match expr {
            syn::Expr::Paren(expr) => Self::from_expr(&expr.expr),
            syn::Expr::MethodCall(call) if call.method.to_string().starts_with("with_") => {
                let mut spec = Self::from_expr(&call.receiver)?;
                if call.method == "with_endpoint" {
                    spec.has_endpoint = true;
                } else if call.method == "with_children" {
                    spec.children = call.args.first();
                }
                Some(spec)
            }
            syn::Expr::Call(call) => {
                let (owner, method) = associated_function(call)?;
                if owner != "Route" {
                    return None;
                }
                let (has_endpoint, children) = match method.to_string().as_str() {
                    "endpoint" | "page" | "page_with_metadata" => (true, None),
                    "layout" => (false, call.args.iter().nth(2)),
                    _ => return None,
                };
                Some(Self {
                    path: string_argument(call.args.first()?)?,
                    has_endpoint,
                    children,
                })
            }
            _ => None,
        }
    }
}

/// Resolve the module-qualified forms emitted by the Page and endpoint generators.
/// For custom constructors, report the registration itself.
fn source_file(expr: &syn::Expr, folder: &str) -> PathBuf {
    let syn::Expr::Path(path) = expr else {
        return APP_ROUTER.into();
    };
    let mut parts = path
        .path
        .segments
        .iter()
        .map(|segment| segment.ident.to_string())
        .collect::<Vec<_>>();
    parts.pop(); // constructor or handler
    if parts
        .first()
        .is_some_and(|part| part == "crate" || part == "self")
    {
        parts.remove(0);
    }
    if parts.len() > 1 && parts[0] == folder {
        parts.remove(0);
    }
    if parts.is_empty() || parts[0] == "super" {
        return APP_ROUTER.into();
    }
    let mut file = PathBuf::from("src").join(folder);
    file.extend(parts);
    file.set_extension("rs");
    file
}

/// Axum supports both `get(form)` and method routers like `get(form).post(submit)`.
/// Follow the receiver through layers without mistaking them for HTTP methods.
fn endpoints(path: &str, expr: &syn::Expr, routes: &mut Vec<RouteInfo>) {
    let (name, args) = match expr {
        syn::Expr::MethodCall(call) => {
            endpoints(path, &call.receiver, routes);
            (&call.method, &call.args)
        }
        syn::Expr::Call(call) => {
            let syn::Expr::Path(function) = call.func.as_ref() else {
                return;
            };
            let Some(segment) = function.path.segments.last() else {
                return;
            };
            (&segment.ident, &call.args)
        }
        syn::Expr::Paren(paren) => return endpoints(path, &paren.expr, routes),
        _ => return,
    };
    let method = match name.to_string().as_str() {
        "get" => "GET",
        "post" => "POST",
        "put" => "PUT",
        "patch" => "PATCH",
        "delete" => "DELETE",
        "head" => "HEAD",
        "options" => "OPTIONS",
        "trace" => "TRACE",
        "connect" => "CONNECT",
        "any" => "ANY",
        _ => return,
    };
    let Some(handler) = args.first() else { return };
    routes.push(endpoint_info(
        path,
        method,
        source_file(handler, "endpoints"),
    ));
}

fn endpoint_info(path: &str, method: &'static str, file: PathBuf) -> RouteInfo {
    RouteInfo {
        path: path.to_owned(),
        method,
        kind: "endpoint",
        representations: if matches!(path, "/healthz" | "/readyz") {
            "json"
        } else {
            "response"
        }
        .into(),
        file,
    }
}

fn mount(parent: &str, child: &str) -> String {
    if parent.ends_with('/') {
        format!("{parent}{}", child.trim_start_matches('/'))
    } else if child == "/" {
        parent.to_owned()
    } else {
        format!("{parent}{child}")
    }
}

impl RegisteredRoutes {
    /// A relative spec inherits its layout's path; a leading slash starts at the root.
    fn visit_spec(&mut self, spec: RouteSpec<'_>) {
        let mut path = if spec.path.starts_with('/') {
            String::new()
        } else {
            self.spec_parent.trim_end_matches('/').to_owned()
        };
        for segment in spec.path.split('/').filter(|part| !part.is_empty()) {
            path.push('/');
            path.push_str(segment);
        }
        if path.is_empty() {
            path.push('/');
        }
        if spec.has_endpoint {
            self.paths.insert(canonical_route(&path));
        }
        if let Some(children) = spec.children {
            let parent = std::mem::replace(&mut self.spec_parent, path);
            self.visit_expr(children);
            self.spec_parent = parent;
        }
    }

    fn visit_axum_route<'a>(
        &mut self,
        method: &syn::Ident,
        mut args: impl Iterator<Item = &'a syn::Expr>,
    ) -> bool {
        let Some(path) = args.next().and_then(string_argument) else {
            return false;
        };
        match method.to_string().as_str() {
            "page" | "page_html" if path.starts_with('/') => {
                let Some(component) = args.next() else {
                    return false;
                };
                let file = source_file(component, "app");
                self.paths.insert(path.clone());
                // Reserve the internal route without exposing it in `site routes`.
                self.paths.insert(navigation_path(&path));
                let mut representations = String::from("html");
                if method == "page" {
                    let alias = markdown_path(&path);
                    self.paths.insert(alias.clone());
                    representations = format!("html · md:{alias}");
                    self.routes.push(RouteInfo {
                        method: "GET",
                        path: alias,
                        kind: "representation",
                        representations: "markdown".into(),
                        file: file.clone(),
                    });
                }
                self.routes.push(RouteInfo {
                    method: "GET",
                    path,
                    kind: "page",
                    representations,
                    file,
                });
            }
            "route" | "route_service" | "nest_service" => {
                let canonical = canonical_route(&path);
                if method == "nest_service" {
                    // Axum mounts both the index and a catch-all for the suffix.
                    let prefix = canonical.trim_end_matches('/');
                    self.paths.insert(format!("{prefix}/"));
                    self.paths.insert(format!("{prefix}/{{*tail}}"));
                }
                self.paths.insert(canonical);
                if method == "route" {
                    let before = self.routes.len();
                    if let Some(handler) = args.next() {
                        endpoints(&path, handler, &mut self.routes);
                    }
                    if self.routes.len() == before {
                        self.routes
                            .push(endpoint_info(&path, "?", APP_ROUTER.into()));
                    }
                }
            }
            "nest" => {
                let Some(router) = args.next() else {
                    return false;
                };
                let mut nested = Self::default();
                nested.visit_expr(router);
                for child in nested.paths {
                    self.paths.insert(canonical_route(&mount(&path, &child)));
                }
                for mut route in nested.routes {
                    route.path = mount(&path, &route.path);
                    if let Some(alias) = route.representations.strip_prefix("html · md:") {
                        route.representations = format!("html · md:{}", mount(&path, alias));
                    }
                    self.routes.push(route);
                }
            }
            _ => return false,
        }
        true
    }
}

impl<'ast> Visit<'ast> for RegisteredRoutes {
    fn visit_expr(&mut self, expr: &'ast syn::Expr) {
        if let Some(spec) = RouteSpec::from_expr(expr) {
            self.visit_spec(spec);
        } else {
            visit::visit_expr(self, expr);
        }
    }

    fn visit_expr_call(&mut self, call: &'ast syn::ExprCall) {
        if let Some((owner, method)) = associated_function(call) {
            if owner == "Router" && self.visit_axum_route(method, call.args.iter().skip(1)) {
                if let Some(router) = call.args.first() {
                    self.visit_expr(router);
                }
                return;
            }
        }
        visit::visit_expr_call(self, call);
    }

    fn visit_expr_method_call(&mut self, call: &'ast syn::ExprMethodCall) {
        if self.visit_axum_route(&call.method, call.args.iter()) {
            self.visit_expr(&call.receiver);
        } else {
            visit::visit_expr_method_call(self, call);
        }
    }

    fn visit_macro(&mut self, mac: &'ast syn::Macro) {
        // The scaffold passes its route specs in vec![...]. Syn leaves macro bodies as tokens.
        if mac
            .path
            .segments
            .last()
            .is_some_and(|name| name.ident == "vec")
        {
            let tokens = &mac.tokens;
            if let Ok(elements) = syn::parse2::<syn::Expr>(quote::quote!([#tokens])) {
                self.visit_expr(&elements);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn app_router_reports_methods_and_mounted_markdown_paths() {
        let source = r#"
            fn routes() {
                Router::new()
                    .route("/contact", get(endpoints::contact::form).post(endpoints::submit::handle))
                    .route("/custom", handlers())
                    .route("/callback", any(endpoints::callback::run))
                    .nest("/articles", Router::new()
                        .page("/", articles::Index)
                        .page("/{slug}", articles::Post)
                        .page_html("/new", articles::New));
            }
        "#;
        let routes = app_routes(source).unwrap();
        let methods = routes
            .iter()
            .map(|r| (r.path.as_str(), r.method))
            .collect::<Vec<_>>();
        assert_eq!(
            methods,
            [
                ("/articles", "GET"),
                ("/articles/index.md", "GET"),
                ("/articles/new", "GET"),
                ("/articles/{slug}", "GET"),
                ("/articles/{slug}/index.md", "GET"),
                ("/callback", "ANY"),
                ("/contact", "GET"),
                ("/contact", "POST"),
                ("/custom", "?"),
            ]
        );
        assert_eq!(
            routes[3].representations,
            "html · md:/articles/{slug}/index.md"
        );
        assert_eq!(routes[7].file, PathBuf::from("src/endpoints/submit.rs"));
    }

    #[test]
    fn helper_routes_are_not_assumed_to_be_mounted_at_the_root() {
        let source = r#"
            fn blog() { Router::new().page_html("/new", Post); }
            fn router() {
                Router::new()
                    .page_html("/", home::Home)
                    // proa:pages:end
                    .nest("/blog", blog());
            }
        "#;
        assert_eq!(app_routes(source).unwrap().len(), 1);
        ensure_routes_unregistered(source, "/new", None).unwrap();
    }

    #[test]
    fn navigation_paths_follow_the_page_router_and_stay_out_of_reports() {
        let source = r#"fn routes() {
            Router::new()
                .page_html("/", Home)
                .page("/blog/{slug}", Post)
                .page_html("/files/{*rest}", Files)
                .nest("/shop", Router::new().page("/", Shop))
                .without_layout_navigation();
        }"#;
        for path in [
            "/.proa-layout",
            "/blog/{id}/.proa-layout",
            "/files/.proa-layout-catchall",
            "/shop/.proa-layout",
        ] {
            assert!(
                ensure_routes_unregistered(source, path, None).is_err(),
                "{path}"
            );
        }
        assert!(app_routes(source)
            .unwrap()
            .iter()
            .all(|route| !route.path.contains(".proa-layout")));
        ensure_routes_unregistered(source, "/other/.proa-layout", None).unwrap();
        ensure_page_unregistered(source, "/other", true).unwrap();
    }

    #[test]
    fn new_pages_cannot_shadow_existing_handlers_with_their_markers() {
        let source = r#"fn routes() {
            Router::new()
                .route("/blog/{id}/.proa-layout", get(post))
                .route("/files/.proa-layout-catchall", get(files));
        }"#;
        for (path, markdown) in [("/blog/{slug}", true), ("/files/{*rest}", false)] {
            let error = ensure_page_unregistered(source, path, markdown).unwrap_err();
            assert!(error.to_string().contains(".proa-layout"), "{error}");
            // An ordinary endpoint at that path would not install a marker.
            ensure_routes_unregistered(source, path, None).unwrap();
        }
    }

    #[test]
    fn matcher_refuses_ambiguous_captures_and_invalid_paths() {
        let source = r#"fn routes() { Router::new().page("/blog/{slug}", blog::Post); }"#;
        for bad in [
            "/blog/{name}",
            "/blog/{name}/index.md",
            "/blog/{*rest}",
            "/a/{*catch}/b",
            "/a/{bad",
        ] {
            assert!(
                ensure_routes_unregistered(source, bad, None).is_err(),
                "{bad}"
            );
        }
        ensure_routes_unregistered(source, "/blog/new", Some("/blog/new.md")).unwrap();
    }

    #[test]
    fn detects_registered_route_literals_and_ignores_unrelated_text() {
        let routes = r##"
            fn routes() {
                // Accept a literal " in the query.
                let help = "Try \"/help\"";
                let example = r#".route("/example", get(handler))"#;
                let specs = vec![
                    Route::endpoint("/blog/:slug", get(handler)),
                    Route::endpoint("/files/*rest", get(handler)),
                    proa::axum::Route::page(r#"/shop/{id}"#, "/title", get(handler)),
                ];
                let router = Router::new()
                    .route("/he\u{61}lthz", get(handler))
                    .route_service(r#"/feed"#, service);
            }
        "##;
        for canonical in [
            "/blog/{slug}",
            "/files/{*rest}",
            "/shop/{id}",
            "/healthz",
            "/feed",
        ] {
            let error = ensure_routes_unregistered(routes, canonical, None).unwrap_err();
            assert!(error.to_string().contains("already registered"), "{error}");
        }
        for available in ["/blog", "/blog/{slug}/edit", "/help", "/example", "/title"] {
            ensure_routes_unregistered(routes, available, None).unwrap();
        }
    }

    #[test]
    fn reserves_layout_paths_only_where_the_route_tree_has_an_endpoint() {
        let routes = r#"
            fn routes() {
                let specs = vec![
                    Route::layout("/shop", &layout, vec![
                        Route::page("deals", "Deals", get(handler)),
                        Route::endpoint("/sale", get(handler)),
                    ]),
                    Route::layout("/account", &layout, vec![])
                        .with_metadata(&meta)
                        .with_endpoint(get(handler))
                        .with_children(vec![Route::endpoint("profile", get(handler))]),
                    Route::layout("/catalog", &layout, vec![Route::endpoint("", get(handler))]),
                ];
            }
        "#;
        for occupied in [
            "/shop/deals",
            "/sale",
            "/account",
            "/account/profile",
            "/catalog",
        ] {
            assert!(
                ensure_routes_unregistered(routes, occupied, None).is_err(),
                "{occupied}"
            );
        }
        for available in ["/shop", "/deals", "/shop/sale", "/profile"] {
            ensure_routes_unregistered(routes, available, None).unwrap();
        }
    }

    #[test]
    fn reserves_nested_axum_routes_at_their_mounted_paths() {
        let routes = r#"
            fn routes() {
                Router::new()
                    .nest("/api", Router::new().route("/status", get(handler)))
                    .nest("/docs", Router::new().route("/", get(handler)))
                    .nest_service("/static", files);
            }
        "#;
        for occupied in [
            "/api/status",
            "/docs",
            "/static",
            "/static/",
            "/static/{file}",
        ] {
            assert!(
                ensure_routes_unregistered(routes, occupied, None).is_err(),
                "{occupied}"
            );
        }
        for available in ["/api", "/status"] {
            ensure_routes_unregistered(routes, available, None).unwrap();
        }
    }
}
