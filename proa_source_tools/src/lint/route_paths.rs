// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

//! `route/express-path-syntax`: Express-style `:name` and `*name` segments in
//! the path literal of an `axum::Router` call. Axum 0.8 writes them `{name}`
//! and `{*name}`, and it panics on the old spelling while the router is
//! built, so a server with such a route never starts.
//!
//! Precision comes before recall. A literal is checked only when it is the
//! path argument of `route`, `route_service`, `nest`, `nest_service`, `page`
//! or `page_html`, in a file where the receiver can be traced to an Axum
//! router. The check targets the Axum version used by Proa.
//! The file goes through `proa::axum`, or its package depends on `proa`.
//! A package whose `axum` requirement is below 0.8, its own or the one it
//! inherits from its workspace, builds its own routers with that older Axum,
//! which accepts `:name`, so those are not reported. A router returned by
//! `proa::axum::router_from_spec` is Proa's Axum 0.8 router whatever the
//! package requires for itself, and stays checked.
//! Paths held in constants or built at runtime are not followed, and a file
//! that opts out of Axum's check with `without_v07_checks` is never reported.
//!
//! `proa::axum::Route::endpoint` and its sibling constructors are not
//! reported: `proa_framework_core::route_spec` rewrites both spellings to
//! braces before the path reaches Axum, so the old one is accepted there.

use super::*;
use crate::diagnostic::{SourceLabel, SourceRange, Suggestion, SuggestionApplicability};

/// `axum::Router` methods whose first argument is a route path.
const ROUTER_METHODS: [&str; 4] = ["route", "route_service", "nest", "nest_service"];

/// Which Axum built a router.
#[derive(Clone, Copy, PartialEq)]
enum Origin {
    /// The `axum` the package depends on.
    Package,
    /// Proa's own Axum 0.8: the router `proa::axum::router_from_spec` returns.
    Proa,
}

#[derive(Clone, Copy, PartialEq)]
enum RouteKind {
    Standard,
    Nest,
    Page,
}

/// `path` locates the file on disk; `display` is the path diagnostics print.
pub(super) fn lint_route_paths(
    path: &Path,
    display: &Path,
    file: &File,
    source: &str,
    ignored_ranges: &[RangeInclusive<usize>],
    diagnostics: &mut Vec<Diagnostic>,
) {
    // Every reportable literal contains one of these; most files have neither.
    if !(source.contains("/:") || source.contains("/*")) || source.contains("without_v07_checks") {
        return;
    }
    let mut usage = AxumUsage::default();
    usage.visit_file(file);
    if !usage.axum {
        return;
    }
    let mut calls = RouteCalls::collect(file);
    calls.found.retain(|(literal, _, _)| {
        !line_in_ranges(literal.span().start().line, ignored_ranges)
            && !express_segments(&literal.value()).is_empty()
    });
    if calls.found.is_empty() {
        return;
    }
    // The package decides for the routers it builds itself. A Proa router is
    // Axum 0.8 even in a package that also depends on an older Axum.
    let package_targets_0_8 = targets_axum_0_8(path, usage.proa_axum);
    calls
        .found
        .retain(|(_, _, origin)| package_targets_0_8 || *origin == Origin::Proa);
    // A method chain is visited outermost call first; report in source order.
    calls.found.sort_by_key(|(literal, _, _)| {
        let start = literal.span().start();
        (start.line, start.column)
    });
    for (literal, kind, _) in calls.found {
        diagnostics.push(diagnostic(display, source, &literal, kind));
    }
}

/// How a file refers to Axum and to Proa's Axum adapter.
#[derive(Clone, Default)]
struct AxumUsage {
    /// Some path or import goes through a crate or module named `axum`.
    axum: bool,
    /// Some path or import goes through `proa::axum` or `proa_framework_axum`.
    proa_axum: bool,
    page_routes: bool,
    shell_types: std::collections::BTreeMap<String, bool>,
    // A false binding lets an imported custom type or function shadow an Axum name.
    router_types: std::collections::BTreeMap<String, bool>,
    spec_functions: std::collections::BTreeMap<String, bool>,
}

impl AxumUsage {
    fn declarations<'a, I>(&mut self, items: I, parent: Option<&Self>)
    where
        I: IntoIterator<Item = &'a syn::Item>,
        I::IntoIter: Clone,
    {
        let items = items.into_iter();
        // Explicit imports and local definitions take precedence over a glob,
        // regardless of their order within a module or block.
        if let Some(parent) = parent {
            if items.clone().any(|item| {
                matches!(item, syn::Item::Use(import)
                    if matches!(&import.tree, syn::UseTree::Path(path)
                        if path.ident == "super" && matches!(*path.tree, syn::UseTree::Glob(_))))
            }) {
                self.router_types.extend(parent.router_types.clone());
                self.spec_functions.extend(parent.spec_functions.clone());
                self.page_routes |= parent.page_routes;
                self.shell_types.extend(parent.shell_types.clone());
            }
        }
        for item in items {
            match item {
                syn::Item::Use(import) => self.record_use(&import.tree, &mut Vec::new(), parent),
                syn::Item::Fn(f) => {
                    self.spec_functions.insert(f.sig.ident.to_string(), false);
                }
                syn::Item::Type(ty) => {
                    self.shell_types.insert(ty.ident.to_string(), false);
                    self.router_types.insert(ty.ident.to_string(), false);
                }
                syn::Item::Struct(s) => {
                    self.shell_types.insert(s.ident.to_string(), false);
                    self.router_types.insert(s.ident.to_string(), false);
                }
                syn::Item::Enum(e) => {
                    self.shell_types.insert(e.ident.to_string(), false);
                    self.router_types.insert(e.ident.to_string(), false);
                }
                _ => {}
            }
        }
    }

    fn record(&mut self, segments: &[String]) {
        self.axum |= segments
            .iter()
            .any(|segment| segment == "axum" || segment == "proa_framework_axum");
        self.proa_axum |= through_proa_axum(segments);
    }

    fn record_use(&mut self, tree: &syn::UseTree, prefix: &mut Vec<String>, parent: Option<&Self>) {
        match tree {
            syn::UseTree::Path(path) => {
                prefix.push(path.ident.to_string());
                self.record_use(&path.tree, prefix, parent);
                prefix.pop();
            }
            syn::UseTree::Name(_) | syn::UseTree::Rename(_) | syn::UseTree::Glob(_) => {
                self.record(prefix);
                if matches!(tree, syn::UseTree::Glob(_)) {
                    if through_proa_axum(prefix) {
                        self.page_routes = true;
                        self.shell_types.entry("Shell".to_owned()).or_insert(true);
                        self.spec_functions
                            .entry("router_from_spec".to_owned())
                            .or_insert(true);
                    }
                    return;
                }
                let (name, alias) = match tree {
                    syn::UseTree::Name(item) => (&item.ident, &item.ident),
                    syn::UseTree::Rename(item) => (&item.ident, &item.rename),
                    _ => return,
                };
                let parent = parent.filter(|_| matches!(prefix.as_slice(), [p] if p == "super"));
                let name = name.to_string();
                let is_router = (name == "Router"
                    && matches!(prefix.join("::").as_str(), "axum" | "axum::routing"))
                    || parent.is_some_and(|p| p.router_types.get(&name) == Some(&true));
                let is_spec = (name == "router_from_spec" && through_proa_axum(prefix))
                    || parent.is_some_and(|p| p.spec_functions.get(&name) == Some(&true));
                self.page_routes |= name == "PageRoutes"
                    && (through_proa_axum(prefix) || parent.is_some_and(|p| p.page_routes));
                let is_shell = (name == "Shell" && through_proa_axum(prefix))
                    || parent.is_some_and(|p| p.shell_types.get(&name) == Some(&true));
                self.shell_types.insert(alias.to_string(), is_shell);
                self.router_types.insert(alias.to_string(), is_router);
                self.spec_functions.insert(alias.to_string(), is_spec);
            }
            syn::UseTree::Group(group) => {
                for tree in &group.items {
                    self.record_use(tree, prefix, parent);
                }
            }
        }
    }
}

/// `proa::axum::..` or `proa_framework_axum::..`.
fn through_proa_axum(segments: &[String]) -> bool {
    segments
        .first()
        .is_some_and(|first| first == "proa_framework_axum")
        || segments
            .windows(2)
            .any(|pair| pair[0] == "proa" && pair[1] == "axum")
}

fn path_segments(path: &SynPath) -> Vec<String> {
    path.segments
        .iter()
        .map(|segment| segment.ident.to_string())
        .collect()
}

impl<'ast> Visit<'ast> for AxumUsage {
    fn visit_item_use(&mut self, node: &'ast syn::ItemUse) {
        self.record_use(&node.tree, &mut Vec::new(), None);
    }
    fn visit_path(&mut self, node: &'ast SynPath) {
        self.record(&path_segments(node));
        visit::visit_path(self, node);
    }
}

/// Only calls on a known Axum router or a typed Shell can select a Page.
/// A method named `page` or `render` on an unrelated type does not count.
pub(super) fn page_calls(file: &File) -> HashSet<LineColumn> {
    RouteCalls::collect(file).pages
}

#[derive(Default)]
struct RouteCalls {
    // `super` is relative to the enclosing module, including inside nested blocks.
    modules: Vec<AxumUsage>,
    usage: AxumUsage,
    routers: std::collections::BTreeMap<String, Origin>,
    shells: HashSet<String>,
    pages: HashSet<LineColumn>,
    found: Vec<(syn::LitStr, RouteKind, Origin)>,
}

fn string_literal(expr: &Expr) -> Option<&syn::LitStr> {
    match expr {
        Expr::Lit(literal) => match &literal.lit {
            syn::Lit::Str(text) => Some(text),
            _ => None,
        },
        Expr::Paren(inner) => string_literal(&inner.expr),
        Expr::Group(inner) => string_literal(&inner.expr),
        _ => None,
    }
}

impl RouteCalls {
    fn collect(file: &File) -> Self {
        let mut calls = Self::default();
        calls.usage.declarations(&file.items, None);
        calls.modules.push(calls.usage.clone());
        calls.visit_file(file);
        calls
    }

    fn router_type(&self, path: &[String]) -> bool {
        match path {
            [name] => self.usage.router_types.get(name) == Some(&true),
            [krate, name] => krate == "axum" && name == "Router",
            [krate, module, name] => krate == "axum" && module == "routing" && name == "Router",
            _ => false,
        }
    }

    /// The Axum that built `expr`, when it can be traced to a router.
    fn router(&self, expr: &Expr) -> Option<Origin> {
        match expr {
            Expr::Path(expr) => expr
                .path
                .get_ident()
                .and_then(|name| self.routers.get(&name.to_string()).copied()),
            Expr::Call(call) => {
                let Expr::Path(function) = call.func.as_ref() else {
                    return None;
                };
                let path = path_segments(&function.path);
                path.split_last()
                    .is_some_and(|(method, ty)| {
                        matches!(method.as_str(), "new" | "default") && self.router_type(ty)
                    })
                    .then_some(Origin::Package)
            }
            Expr::MethodCall(call)
                if self.usage.page_routes
                    && matches!(
                        call.method.to_string().as_str(),
                        "page" | "page_html" | "layout" | "document" | "without_layout_navigation"
                    ) =>
            {
                self.router(&call.receiver)
            }
            Expr::MethodCall(call) => matches!(
                call.method.to_string().as_str(),
                "clone"
                    | "route"
                    | "route_service"
                    | "nest"
                    | "nest_service"
                    | "merge"
                    | "layer"
                    | "route_layer"
                    | "with_state"
                    | "fallback"
                    | "fallback_service"
            )
            .then(|| self.router(&call.receiver))
            .flatten(),
            Expr::Paren(expr) => self.router(&expr.expr),
            Expr::Group(expr) => self.router(&expr.expr),
            _ => None,
        }
    }

    fn spec_result(&self, expr: &Expr) -> bool {
        let Expr::Call(call) = expr else { return false };
        let Expr::Path(function) = call.func.as_ref() else {
            return false;
        };
        let path = path_segments(&function.path);
        match path.as_slice() {
            [name] => self.usage.spec_functions.get(name) == Some(&true),
            [prefix @ .., name] => name == "router_from_spec" && through_proa_axum(prefix),
            _ => false,
        }
    }

    fn bind(&mut self, pattern: &syn::Pat, router: Option<Origin>) {
        if let syn::Pat::Type(typed) = pattern {
            self.bind_typed(&typed.pat, &typed.ty);
            return;
        }
        for name in pattern_bindings(pattern) {
            self.routers.remove(&name);
            self.shells.remove(&name);
        }
        if let (syn::Pat::Ident(binding), Some(origin)) = (pattern, router) {
            self.routers.insert(binding.ident.to_string(), origin);
        }
    }

    fn bind_typed(&mut self, pattern: &syn::Pat, ty: &Type) {
        let Type::Path(ty) = ty else {
            self.bind(pattern, None);
            return;
        };
        let path = path_segments(&ty.path);
        self.bind(pattern, self.router_type(&path).then_some(Origin::Package));
        let shell = match path.as_slice() {
            [name] => self.usage.shell_types.get(name) == Some(&true),
            [prefix @ .., name] => name == "Shell" && through_proa_axum(prefix),
            _ => false,
        };
        if let (true, syn::Pat::Ident(binding)) = (shell, pattern) {
            self.shells.insert(binding.ident.to_string());
        }
    }

    fn scoped(&mut self, visit: impl FnOnce(&mut Self)) {
        let previous = self.routers.clone();
        let shells = self.shells.clone();
        visit(self);
        self.routers = previous;
        self.shells = shells;
    }

    fn function(&mut self, signature: &syn::Signature, body: &syn::Block) {
        let previous = std::mem::take(&mut self.routers);
        let shells = std::mem::take(&mut self.shells);
        for input in &signature.inputs {
            if let syn::FnArg::Typed(arg) = input {
                self.bind_typed(&arg.pat, &arg.ty);
            }
        }
        self.visit_block(body);
        self.routers = previous;
        self.shells = shells;
    }
}

impl<'ast> Visit<'ast> for RouteCalls {
    fn visit_item_fn(&mut self, node: &'ast syn::ItemFn) {
        self.function(&node.sig, &node.block);
    }

    fn visit_impl_item_fn(&mut self, node: &'ast syn::ImplItemFn) {
        self.function(&node.sig, &node.block);
    }

    fn visit_trait_item_fn(&mut self, node: &'ast syn::TraitItemFn) {
        if let Some(body) = &node.default {
            self.function(&node.sig, body);
        }
    }

    fn visit_item_mod(&mut self, module: &'ast syn::ItemMod) {
        if let Some((_, items)) = &module.content {
            let mut imports = AxumUsage::default();
            imports.declarations(items, self.modules.last());
            self.modules.push(imports.clone());
            let outer = std::mem::replace(&mut self.usage, imports);
            visit::visit_item_mod(self, module);
            self.usage = outer;
            self.modules.pop();
        }
    }

    fn visit_block(&mut self, block: &'ast syn::Block) {
        let mut items = block
            .stmts
            .iter()
            .filter_map(|stmt| match stmt {
                syn::Stmt::Item(item) => Some(item),
                _ => None,
            })
            .peekable();
        let outer = items.peek().map(|_| self.usage.clone());
        self.usage
            .declarations(items, self.modules.iter().rev().nth(1));
        self.scoped(|this| visit::visit_block(this, block));
        if let Some(outer) = outer {
            self.usage = outer;
        }
    }

    fn visit_expr_closure(&mut self, node: &'ast syn::ExprClosure) {
        self.scoped(|this| {
            for pattern in &node.inputs {
                this.bind(pattern, None);
            }
            this.visit_expr(&node.body);
        });
    }

    fn visit_arm(&mut self, arm: &'ast syn::Arm) {
        self.scoped(|this| {
            this.bind(&arm.pat, None);
            visit::visit_arm(this, arm);
        });
    }

    fn visit_expr_for_loop(&mut self, node: &'ast syn::ExprForLoop) {
        self.visit_expr(&node.expr);
        self.scoped(|this| {
            this.bind(&node.pat, None);
            this.visit_block(&node.body);
        });
    }

    fn visit_expr_let(&mut self, node: &'ast syn::ExprLet) {
        self.visit_expr(&node.expr);
        self.bind(&node.pat, self.router(&node.expr));
    }

    fn visit_expr_if(&mut self, node: &'ast syn::ExprIf) {
        self.scoped(|this| {
            this.visit_expr(&node.cond);
            this.visit_block(&node.then_branch);
        });
        if let Some((_, otherwise)) = &node.else_branch {
            self.visit_expr(otherwise);
        }
    }

    fn visit_expr_while(&mut self, node: &'ast syn::ExprWhile) {
        self.scoped(|this| {
            this.visit_expr(&node.cond);
            this.visit_block(&node.body);
        });
    }

    fn visit_local(&mut self, local: &'ast syn::Local) {
        visit::visit_local(self, local);
        let init = local.init.as_ref().map(|init| init.expr.as_ref());
        self.bind(&local.pat, init.and_then(|expr| self.router(expr)));
        if let syn::Pat::Tuple(tuple) = &local.pat {
            if init.is_some_and(|expr| self.spec_result(expr)) {
                if let Some(router) = tuple.elems.first() {
                    self.bind(router, Some(Origin::Proa));
                }
            }
        }
    }

    fn visit_expr_method_call(&mut self, node: &'ast ExprMethodCall) {
        let method = node.method.to_string();
        let page = matches!(method.as_str(), "page" | "page_html") && self.usage.page_routes;
        if method == "render"
            && node.args.len() == 1
            && matches!(&*node.receiver, Expr::Path(p) if p.path.get_ident().is_some_and(|id| self.shells.contains(&id.to_string())))
        {
            self.pages.insert(node.method.span().start());
        }
        if (ROUTER_METHODS.contains(&method.as_str()) || page) && node.args.len() == 2 {
            if let Some(origin) = self.router(&node.receiver) {
                if page {
                    self.pages.insert(node.method.span().start());
                }
                if let Some(literal) = string_literal(&node.args[0]) {
                    let origin = if page { Origin::Proa } else { origin };
                    let kind = match method.as_str() {
                        "page" => RouteKind::Page,
                        "nest" | "nest_service" => RouteKind::Nest,
                        _ => RouteKind::Standard,
                    };
                    self.found.push((literal.clone(), kind, origin));
                }
            }
        }
        visit::visit_expr_method_call(self, node);
    }
}

/// The `/`-separated segments Axum 0.8 rejects, as `(byte offset, text)`.
/// This mirrors `validate_v07_paths` in `axum::routing::path_router`.
fn express_segments(path: &str) -> Vec<(usize, &str)> {
    if !path.starts_with('/') {
        return Vec::new();
    }
    let mut offset = 0;
    let mut found = Vec::new();
    for segment in path.split('/') {
        if segment.starts_with(':') || segment.starts_with('*') {
            found.push((offset, segment));
        }
        offset += segment.len() + 1;
    }
    found
}

/// Only offer a replacement for complete, unambiguous path segments. Check
/// *every* capture, including ones already in Axum syntax. In particular,
/// rewriting an earlier `:org` cannot make a later catch-all safe for `.page`.
fn corrected_path(path: &str, nested: bool) -> Result<(String, bool), &'static str> {
    const MANUAL: &str = "rewrite this path by hand using `{name}` for a capture and a single `{*rest}` for a final wildcard";
    let mut named = true;
    let mut segments = Vec::new();
    let mut captures = 0;
    let mut parts = path.split('/').peekable();
    while let Some(segment) = parts.next() {
        let (wildcard, name, express) = if let Some(name) = segment.strip_prefix(':') {
            (false, name, true)
        } else if let Some(name) = segment.strip_prefix('*') {
            (true, name, true)
        } else if let Some(name) = segment.strip_prefix('{').and_then(|s| s.strip_suffix('}')) {
            (
                name.starts_with('*'),
                name.strip_prefix('*').unwrap_or(name),
                false,
            )
        } else if segment.contains(['{', '}']) {
            return Err(MANUAL);
        } else {
            segments.push(segment.to_owned());
            continue;
        };
        if (!express && name.is_empty())
            || !name
                .chars()
                .all(|c| c.is_alphanumeric() || matches!(c, '_' | '-'))
        {
            return Err(MANUAL);
        }
        if wildcard {
            if parts.peek().is_some() || (nested && !express) {
                return Err(MANUAL);
            }
            if nested {
                continue;
            }
        } else {
            // Axum 0.8's matcher normalizes captures to the letters a..z
            // and panics on reaching the end of that range.
            captures += 1;
            if captures >= 26 {
                return Err(MANUAL);
            }
        }
        named &= !name.is_empty();
        let name = match (wildcard, name) {
            (true, "") => "rest",
            (false, "") => "name",
            _ => name,
        };
        let star = if wildcard { "*" } else { "" };
        segments.push(format!("{{{star}{name}}}"));
    }
    let corrected = segments.join("/");
    if nested && corrected.len() <= 1 {
        return Err("a router cannot be nested at `/`: `merge` the router, or mount the service with `fallback_service`");
    }
    Ok((corrected, named))
}

fn diagnostic(path: &Path, source: &str, literal: &syn::LitStr, kind: RouteKind) -> Diagnostic {
    let nested = kind == RouteKind::Nest;
    let value = literal.value();
    let (offset, segment) = express_segments(&value)[0];
    let wildcard = segment.starts_with('*');
    let sigil = if wildcard { '*' } else { ':' };
    let name = &segment[1..];

    // Underline the segment when the literal's text is its value verbatim;
    // a raw or escaped literal is underlined whole.
    let whole = SourceRange::from_span(path, literal.span());
    let verbatim = literal
        .span()
        .source_text()
        .is_some_and(|text| text == format!("\"{value}\""));
    let range = if verbatim {
        let column = whole.column + 1 + value[..offset].chars().count();
        SourceRange {
            column,
            end_column: column + segment.chars().count(),
            ..whole.clone()
        }
    } else {
        whole.clone()
    };

    let (message, label) = if wildcard && nested {
        (
            format!("nest prefix `{value}` ends in the Express-style wildcard `{segment}`; a nest prefix cannot contain a wildcard"),
            "`nest` already matches every path under its prefix".to_owned(),
        )
    } else if wildcard {
        (
            format!("route path `{value}` uses the Express-style wildcard `{segment}`; Axum 0.8 writes wildcards as `{{*{name}}}`"),
            "Axum 0.8 rejects a segment that starts with `*`".to_owned(),
        )
    } else {
        (
            format!("route path `{value}` uses the Express-style capture `{segment}`; Axum 0.8 writes captures as `{{{name}}}`"),
            "Axum 0.8 rejects a segment that starts with `:`".to_owned(),
        )
    };
    let diagnostic = Diagnostic::new(
        path,
        range.line,
        range.column,
        Severity::Error,
        "route/express-path-syntax",
        message,
    )
    .with_label(SourceLabel::new(range, source, label, true))
    .with_note(format!("Axum 0.8 panics while the router is built (\"Path segments must not start with `{sigil}`\"), so the server exits at startup instead of serving requests"));
    match corrected_path(&value, nested) {
        Ok((corrected, _)) if kind == RouteKind::Page && corrected.contains("/{*") => diagnostic.with_help(
            format!(
                "`.page(...)` cannot mount a trailing wildcard alongside its `/index.md` Markdown route; use `.page_html(\"{corrected}\", ...)` or serve Markdown on an explicit route"
            ),
        ),
        Ok((corrected, named)) => diagnostic.with_suggestion(Suggestion {
            message: if named {
                "write the path as".to_owned()
            } else {
                "name the segment and write the path as".to_owned()
            },
            range: whole,
            replacement: quote::ToTokens::to_token_stream(&syn::LitStr::new(&corrected, literal.span())).to_string(),
            applicability: if named {
                SuggestionApplicability::MachineApplicable
            } else {
                SuggestionApplicability::MaybeIncorrect
            },
        }),
        Err(help) => diagnostic.with_help(help),
    }
}

/// Whether the file builds on Axum 0.8: it goes through Proa's Axum adapter
/// (`proa_axum`) or its package builds on Proa, and the package does not
/// require an older `axum`.
fn targets_axum_0_8(path: &Path, proa_axum: bool) -> bool {
    let absolute = content::absolute(path);
    let root = absolute.parent().and_then(asset_urls::package_scope);
    let manifest = root
        .as_ref()
        .and_then(|root| std::fs::read_to_string(root.join("Cargo.toml")).ok());
    if let (Some(root), Some(manifest)) = (root.as_deref(), manifest.as_deref()) {
        if package_requires_axum_before_0_8(root, manifest) {
            return false;
        }
    }
    proa_axum
        || root.is_some_and(|root| root.join("proa.config.rs").is_file())
        || manifest.as_deref().is_some_and(manifest_depends_on_proa)
}

/// The name of a `[...]` table header line.
fn table_header(line: &str) -> Option<&str> {
    line.strip_prefix('[')
        .and_then(|table| table.strip_suffix(']'))
}

/// `[workspace.dependencies]` only declares versions for members, so it
/// proves nothing about this package.
fn dependency_table(table: &str) -> bool {
    table.ends_with("dependencies") && !table.starts_with("workspace")
}

/// A `[dependencies.<name>]` style table, under any dependency table.
fn dependency_entry_table(table: &str, name: &str) -> bool {
    table
        .strip_suffix(name)
        .and_then(|table| table.strip_suffix('.'))
        .is_some_and(dependency_table)
}

/// One `axum` entry in a dependency table.
#[derive(Debug, PartialEq)]
enum AxumEntry<'a> {
    /// A version requirement.
    Requirement(&'a str),
    /// `workspace = true`: the workspace root declares the requirement.
    Inherited,
}

impl AxumEntry<'_> {
    fn before_0_8(&self) -> bool {
        matches!(self, Self::Requirement(requirement) if requirement_before_0_8(requirement))
    }
}

/// Whether the package requires an `axum` clearly below 0.8, either itself or
/// through a `workspace = true` entry whose workspace pins one. A requirement
/// this cannot read, or an inherited one with no workspace root to read it
/// from, proves nothing.
fn package_requires_axum_before_0_8(root: &Path, manifest: &str) -> bool {
    let entries = axum_entries(manifest, dependency_table);
    if entries.iter().any(AxumEntry::before_0_8) {
        return true;
    }
    entries.contains(&AxumEntry::Inherited)
        && workspace_manifest(root).is_some_and(|workspace| {
            axum_entries(&workspace, |table| table == "workspace.dependencies")
                .iter()
                .any(AxumEntry::before_0_8)
        })
}

/// The manifest of the nearest directory, from the package root up, that
/// declares a workspace. A package can be its own workspace root.
fn workspace_manifest(root: &Path) -> Option<String> {
    root.ancestors().find_map(|dir| {
        let manifest = std::fs::read_to_string(dir.join("Cargo.toml")).ok()?;
        manifest
            .lines()
            .filter_map(|line| table_header(line.trim()))
            .any(|table| table == "workspace" || table.starts_with("workspace."))
            .then_some(manifest)
    })
}

/// Every `axum` entry in the tables `is_table` accepts: `axum = "0.7"`,
/// `axum = { version = "0.7", .. }`, `axum.version = "0.7"`, `version = "0.7"`
/// under `[<table>.axum]`, and the `workspace = true` form of each.
fn axum_entries(manifest: &str, is_table: impl Fn(&str) -> bool) -> Vec<AxumEntry<'_>> {
    let mut entries = Vec::new();
    let mut in_dependencies = false;
    let mut in_axum = false;
    for line in manifest.lines().map(str::trim) {
        if let Some(table) = table_header(line) {
            in_dependencies = is_table(table);
            in_axum = table
                .strip_suffix("axum")
                .and_then(|table| table.strip_suffix('.'))
                .is_some_and(&is_table);
            continue;
        }
        let entry = if in_axum {
            entry_field(line)
        } else if in_dependencies {
            line.strip_prefix("axum").and_then(|rest| {
                let rest = rest.trim_start();
                if let Some(value) = rest.strip_prefix('=').map(str::trim_start) {
                    match value.strip_prefix('{') {
                        Some(table) => table
                            .split([',', '}'])
                            .find_map(|field| entry_field(field.trim())),
                        None => quoted(value).map(AxumEntry::Requirement),
                    }
                } else {
                    entry_field(rest.strip_prefix('.')?)
                }
            })
        } else {
            None
        };
        entries.extend(entry);
    }
    entries
}

/// The `version = "..."` or `workspace = true` field of an `axum` entry.
fn entry_field(field: &str) -> Option<AxumEntry<'_>> {
    if let Some(value) = key_value(field, "version") {
        return quoted(value).map(AxumEntry::Requirement);
    }
    key_value(field, "workspace")?
        .starts_with("true")
        .then_some(AxumEntry::Inherited)
}

/// The value after `key =` on a `key = value` line.
fn key_value<'a>(line: &'a str, key: &str) -> Option<&'a str> {
    line.strip_prefix(key)?
        .trim_start()
        .strip_prefix('=')
        .map(str::trim_start)
}

/// The contents of a TOML string that starts `value`.
fn quoted(value: &str) -> Option<&str> {
    let quote = value.chars().next().filter(|c| matches!(c, '"' | '\''))?;
    value[1..].split(quote).next()
}

/// `0.7`, `^0.7.5`, `~0.6`, `=0.7.9`, or `0.7.*`. Ranges and bare `0` allow
/// 0.8, so they are not.
fn requirement_before_0_8(requirement: &str) -> bool {
    let version = requirement.trim();
    let version = version
        .strip_prefix(['^', '~', '='])
        .unwrap_or(version)
        .trim_start();
    let mut parts = version.split('.');
    parts.next() == Some("0")
        && parts
            .next()
            .and_then(|minor| minor.parse::<u64>().ok())
            .is_some_and(|minor| minor < 8)
        && parts.all(|part| part == "*" || part.parse::<u64>().is_ok())
}

/// A `proa` or `proa_framework_axum` key in one of the package's dependency
/// tables, inline or as its own table.
fn manifest_depends_on_proa(manifest: &str) -> bool {
    const CRATES: [&str; 2] = ["proa", "proa_framework_axum"];
    let mut in_dependencies = false;
    for line in manifest.lines().map(str::trim) {
        if let Some(table) = table_header(line) {
            in_dependencies = dependency_table(table);
            if CRATES
                .iter()
                .any(|name| dependency_entry_table(table, name))
            {
                return true;
            }
        } else if in_dependencies
            && CRATES.iter().any(|name| {
                line.strip_prefix(name)
                    .is_some_and(|rest| rest.starts_with('.') || rest.trim_start().starts_with('='))
            })
        {
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn express_segments_match_axum_validation() {
        assert_eq!(express_segments("/issues/:id"), [(8, ":id")]);
        assert_eq!(
            express_segments("/orgs/:org/files/*path"),
            [(6, ":org"), (17, "*path")]
        );
        for accepted in [
            "/",
            "/issues/{id}",
            "/files/{*path}",
            "/a:b/c*d",
            "/time/12:30",
            "issues/:id",
            "",
        ] {
            assert!(express_segments(accepted).is_empty(), "{accepted}");
        }
    }

    #[test]
    fn corrected_paths_use_braces_and_drop_nest_wildcards() {
        let fixed = |path, nested| corrected_path(path, nested).ok();
        assert_eq!(
            fixed("/issues/:id", false),
            Some(("/issues/{id}".into(), true))
        );
        assert_eq!(
            fixed("/orgs/:org/files/*path", false),
            Some(("/orgs/{org}/files/{*path}".into(), true))
        );
        assert_eq!(
            fixed("/files/*", false),
            Some(("/files/{*rest}".into(), false))
        );
        assert_eq!(
            fixed("/api/:version", true),
            Some(("/api/{version}".into(), true))
        );
        assert_eq!(fixed("/static/*path", true), Some(("/static".into(), true)));
        assert_eq!(fixed("/*path", true), None);
    }

    #[test]
    fn manifests_are_recognized_by_a_proa_dependency_key() {
        for manifest in [
            "[dependencies]\nproa = \"0.4\"",
            "[dependencies]\nproa = { version = \"0.4.2\", features = [\"axum\"] }",
            "[dependencies]\nproa.workspace = true",
            "[dependencies.proa]\nversion = \"0.4\"",
            "[target.'cfg(unix)'.dependencies.proa_framework_axum]\npath = \"..\"",
            "[dev-dependencies]\n  proa_framework_axum = { workspace = true }",
        ] {
            assert!(manifest_depends_on_proa(manifest), "{manifest}");
        }
        for manifest in [
            "[package]\nname = \"proa\"",
            "[dependencies]\nproa_dsl = \"0.2\"\naxum = \"0.7\"",
            "[dependencies]\nproa-cli = \"0.2\"",
            "[dependencies.proa_core]\nversion = \"0.4\"",
            "[workspace.dependencies]\nproa = { path = \"proa\" }",
            "[workspace.dependencies.proa]\npath = \"proa\"",
            "[features]\nproa = []",
        ] {
            assert!(!manifest_depends_on_proa(manifest), "{manifest}");
        }
    }

    #[test]
    fn manifests_are_recognized_by_an_axum_requirement_below_0_8() {
        for manifest in [
            "[dependencies]\naxum = \"0.7\"",
            "[dependencies]\naxum = '^0.6.20'",
            "[dependencies]\naxum = { version = \"~0.7.5\", features = [\"macros\"] }",
            "[dependencies]\naxum = { features = [\"ws\"], version = \"=0.7.9\" }",
            "[dependencies]\naxum.version = \"0.7.*\"",
            "[dependencies.axum]\nfeatures = [\"macros\"]\nversion = \"0.7\"",
            "[target.'cfg(unix)'.dev-dependencies]\naxum = \"0.7\"",
        ] {
            assert!(requires_before_0_8(manifest), "{manifest}");
        }
        for manifest in [
            "[dependencies]\naxum = \"0.8.4\"",
            "[dependencies]\naxum = \"0.10\"",
            "[dependencies]\naxum = \"0\"",
            "[dependencies]\naxum = \">=0.7\"",
            "[dependencies]\naxum-extra = \"0.7\"",
            "[workspace.dependencies]\naxum = \"0.7\"",
            "[package]\nversion = \"0.7.0\"",
        ] {
            assert!(!requires_before_0_8(manifest), "{manifest}");
        }
        for manifest in [
            "[dependencies]\naxum.workspace = true",
            "[dependencies]\naxum = { workspace = true, features = [\"ws\"] }",
            "[dependencies.axum]\nworkspace = true",
        ] {
            assert_eq!(
                axum_entries(manifest, dependency_table),
                [AxumEntry::Inherited],
                "{manifest}"
            );
        }
        assert_eq!(
            axum_entries(
                "[workspace.dependencies.axum]\nversion = \"0.7\"",
                |table| table == "workspace.dependencies"
            ),
            [AxumEntry::Requirement("0.7")]
        );
    }

    fn requires_before_0_8(manifest: &str) -> bool {
        axum_entries(manifest, dependency_table)
            .iter()
            .any(AxumEntry::before_0_8)
    }
}
