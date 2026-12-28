// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

//! Inspect the values a template actually renders. Both the implementation
//! and subtree rules need the same answer about scopes and possible children.

use super::*;
use proa_dsl::md::{MdTemplateInput, TplNode};
use syn::{Macro, Stmt};

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Format {
    Html,
    Markdown,
}

/// A plain value is safe in a synchronous subtree. A constructed child blocks
/// the subtree suggestion, but the enclosing impl can still use the existing
/// sync-child advice. An opaque or known async child blocks both suggestions.
#[derive(Clone, Copy, Default, Eq, PartialEq, Ord, PartialOrd)]
enum Child {
    #[default]
    Value,
    // A field, call or destructured value can be a scalar in an ordinary
    // slot. As the child of ErrorBoundary it can also hide a render impl.
    Unknown,
    Constructed,
    PossiblyAsync,
}

#[derive(Default)]
pub(super) struct Analysis<'a> {
    pub(super) requires_async: bool,
    pub(super) static_templates: Vec<&'a Macro>,
    pub(super) sync_candidates: Vec<proc_macro2::Span>,
}

pub(super) fn analyze<'a>(block: &'a Block, structs: &StructIndex, format: Format) -> Analysis<'a> {
    let mut visitor = Templates {
        structs,
        format,
        bindings: Vec::new(),
        exits: None,
        result: Analysis::default(),
    };
    visitor.visit_block(block);
    visitor.result
}

struct Templates<'s, 'a> {
    structs: &'s StructIndex,
    format: Format,
    // Truncate on scope exit. Looking up the newest binding first also
    // handles shadowing within a block, including `let panel = panel.small()`.
    bindings: Vec<(String, Child)>,
    result: Analysis<'a>,
    exits: Option<Child>,
}

impl<'a> Visit<'a> for Templates<'_, 'a> {
    fn visit_block(&mut self, block: &'a Block) {
        self.scoped(|this| visit::visit_block(this, block));
    }

    fn visit_local(&mut self, local: &'a Local) {
        visit::visit_local(self, local);
        self.bind_local(local);
    }

    fn visit_expr_for_loop(&mut self, node: &'a syn::ExprForLoop) {
        self.visit_expr(&node.expr);
        self.scoped(|this| {
            this.bind(&node.pat, Child::Unknown);
            this.visit_block(&node.body);
        });
    }

    fn visit_arm(&mut self, arm: &'a syn::Arm) {
        self.scoped(|this| {
            this.bind(&arm.pat, Child::Unknown);
            visit::visit_arm(this, arm);
        });
    }

    fn visit_expr_closure(&mut self, node: &'a syn::ExprClosure) {
        self.scoped(|this| {
            for pat in &node.inputs {
                this.bind(pat, Child::Unknown);
            }
            this.visit_expr(&node.body);
        });
    }

    fn visit_expr_if(&mut self, node: &'a syn::ExprIf) {
        self.visit_expr(&node.cond);
        self.scoped(|this| {
            this.bind_condition(&node.cond);
            this.visit_block(&node.then_branch);
        });
        if let Some((_, tail)) = &node.else_branch {
            self.visit_expr(tail);
        }
    }

    fn visit_expr_while(&mut self, node: &'a syn::ExprWhile) {
        self.visit_expr(&node.cond);
        self.scoped(|this| {
            this.bind_condition(&node.cond);
            this.visit_block(&node.body);
        });
    }

    fn visit_expr_break(&mut self, exit: &'a syn::ExprBreak) {
        if let (Some(previous), Some(expr)) = (self.exits, &exit.expr) {
            self.exits = Some(previous.max(self.value(expr)));
        } else {
            visit::visit_expr_break(self, exit);
        }
    }

    fn visit_macro(&mut self, mac: &'a Macro) {
        if self.exits.is_some() {
            return;
        }
        if let Some(child) = self.template(mac, true) {
            match child {
                Child::Value | Child::Unknown => self.result.static_templates.push(mac),
                Child::PossiblyAsync => self.result.requires_async = true,
                Child::Constructed => {}
            }
        }
    }
}

pub(super) fn local_name(path: &SynPath) -> Option<String> {
    let segments = &path.segments;
    if path.leading_colon.is_none()
        && (segments.len() == 1 || (segments.len() == 2 && segments[0].ident == "self"))
    {
        path_last_ident(path)
    } else {
        None
    }
}

fn markdown_slots(tokens: TokenStream) -> Option<impl Iterator<Item = Expr>> {
    let input = syn::parse2::<MdTemplateInput>(tokens).ok()?;
    let slots = input
        .parse_nodes()
        .ok()?
        .into_iter()
        .filter_map(|node| match node {
            TplNode::Expr(slot) => Some(slot.expr),
            TplNode::Text(_) => None,
        });
    Some(input.args.into_iter().map(|arg| arg.value).chain(slots))
}

// syn stops at a macro's arguments. Follow nested groups (including
// `vec![md! { ... }]`) and inspect only actual Markdown slots, never prose.
fn tokens_use_async(tokens: TokenStream) -> bool {
    use proc_macro2::TokenTree;

    let mut tokens = tokens.into_iter().peekable();
    while let Some(token) = tokens.next() {
        match token {
            TokenTree::Ident(name)
                if name == "await" || MD_ASYNC_RENDER_MARKERS.iter().any(|id| name == id) =>
            {
                return true
            }
            TokenTree::Ident(name) if name == "md" => {
                if tokens
                    .next_if(|t| matches!(t, TokenTree::Punct(p) if p.as_char() == '!'))
                    .is_some()
                {
                    if let Some(TokenTree::Group(group)) = tokens.peek() {
                        if markdown_uses_async(group.stream()) {
                            return true;
                        }
                        tokens.next();
                    }
                }
            }
            TokenTree::Group(group) if tokens_use_async(group.stream()) => return true,
            _ => {}
        }
    }
    false
}

fn markdown_uses_async(tokens: TokenStream) -> bool {
    markdown_slots(tokens)
        .is_some_and(|mut slots| slots.any(|expr| tokens_use_async(expr.to_token_stream())))
}

pub(super) fn macro_uses_async(mac: &Macro) -> bool {
    if path_ends(&mac.path, &["md"]) {
        markdown_uses_async(mac.tokens.clone())
    } else {
        tokens_use_async(mac.tokens.clone())
    }
}

impl Templates<'_, '_> {
    fn scoped<T>(&mut self, f: impl FnOnce(&mut Self) -> T) -> T {
        let mark = self.bindings.len();
        let result = f(self);
        self.bindings.truncate(mark);
        result
    }

    fn bind(&mut self, pat: &Pat, child: Child) {
        match pat {
            Pat::Type(pat) => self.bind(&pat.pat, child),
            Pat::Paren(pat) => self.bind(&pat.pat, child),
            Pat::Ident(pat) if pat.subpat.is_none() => {
                let child = if pat.mutability.is_some() {
                    child.max(Child::Unknown)
                } else {
                    child
                };
                self.bindings.push((pat.ident.to_string(), child))
            }
            _ => self.bindings.extend(
                pattern_bindings(pat)
                    .into_iter()
                    .map(|name| (name, Child::Unknown)),
            ),
        }
    }

    fn bind_condition(&mut self, expr: &Expr) {
        match expr {
            Expr::Let(node) => self.bind(&node.pat, Child::Unknown),
            Expr::Binary(node) if matches!(node.op, BinOp::And(_)) => {
                self.bind_condition(&node.left);
                self.bind_condition(&node.right);
            }
            Expr::Paren(node) => self.bind_condition(&node.expr),
            _ => {}
        }
    }

    fn bind_local(&mut self, local: &Local) {
        let child = local
            .init
            .as_ref()
            .map(|init| self.value(&init.expr))
            .unwrap_or(Child::Unknown);
        self.bind(&local.pat, child);
    }

    fn template(&mut self, mac: &Macro, direct: bool) -> Option<Child> {
        match self.format {
            Format::Html if path_ends(&mac.path, &["html"]) => {
                let root = syn::parse2::<HtmlRoot>(mac.tokens.clone()).ok()?;
                let mut child = self.html_nodes(&root.nodes, direct);
                if tokens_mention_ident(&mac.tokens, &["await"])
                    || tokens_mention_ident(&mac.tokens, ASYNC_RENDER_MARKERS)
                {
                    child = Child::PossiblyAsync;
                }
                Some(child)
            }
            Format::Markdown if path_ends(&mac.path, &["md"]) => {
                // Fenced and inline code are text, even if they contain
                // braces or `.await`. Nested templates also have Rust slots.
                Some(
                    markdown_slots(mac.tokens.clone())?
                        .map(|expr| {
                            if tokens_use_async(expr.to_token_stream()) {
                                Child::PossiblyAsync
                            } else {
                                self.value(&expr)
                            }
                        })
                        .max()
                        .unwrap_or_default(),
                )
            }
            _ => None,
        }
    }

    fn html_nodes(&mut self, nodes: &[Node], direct: bool) -> Child {
        let mut result = Child::Value;
        for node in nodes {
            let child = match node {
                // Attribute expressions can await, but are never rendered children.
                Node::Element(el) => self.html_nodes(&el.children, direct),
                Node::Fragment(children) => self.html_nodes(children, direct),
                Node::Block(expr) => {
                    let child = self.value(expr);
                    if direct
                        && child == Child::Constructed
                        && expr_constructs_uppercase_component(expr)
                    {
                        self.result.sync_candidates.push(expr.span());
                    }
                    child
                }
                _ => Child::Value,
            };
            result = result.max(child);
        }
        result
    }

    fn rendered_block(&mut self, block: &Block) -> Child {
        self.scoped(|this| {
            let mut result = Child::Value;
            for (i, stmt) in block.stmts.iter().enumerate() {
                let tail = i + 1 == block.stmts.len();
                match stmt {
                    Stmt::Local(local) => this.bind_local(local),
                    Stmt::Expr(expr, None) if tail => result = result.max(this.value(expr)),
                    Stmt::Macro(stmt) if tail && stmt.semi_token.is_none() => {
                        result = result.max(this.macro_value(&stmt.mac));
                    }
                    _ => {}
                }
            }
            result
        })
    }

    fn macro_value(&mut self, mac: &Macro) -> Child {
        if let Some(child) = self.template(mac, false) {
            // Slots in a nested template follow the same rules as they do
            // at the top level, including inside an ErrorBoundary.
            return if child == Child::Unknown {
                Child::Value
            } else {
                child
            };
        }
        if self.format == Format::Markdown && macro_uses_async(mac) {
            return Child::PossiblyAsync;
        }
        match path_last_ident(&mac.path).as_deref() {
            Some("html_sync" | "md_sync" | "format" | "format_args" | "text") => Child::Value,
            _ => Child::Unknown,
        }
    }

    fn value(&mut self, expr: &Expr) -> Child {
        match expr {
            Expr::Paren(node) => self.value(&node.expr),
            Expr::Group(node) => self.value(&node.expr),
            Expr::Try(node) => self.value(&node.expr),
            Expr::Await(node) => self.value(&node.base),
            Expr::Field(_) => Child::Unknown,
            Expr::MethodCall(node)
                if matches!(
                    node.method.to_string().as_str(),
                    "to_string" | "len" | "as_str" | "is_empty"
                ) =>
            {
                Child::Value
            }
            Expr::MethodCall(node) => self.value(&node.receiver).max(Child::Unknown),
            Expr::Block(node) => self.rendered_block(&node.block),
            Expr::Unsafe(node) => self.rendered_block(&node.block),
            Expr::If(node) => {
                let then = self.scoped(|this| {
                    this.bind_condition(&node.cond);
                    this.rendered_block(&node.then_branch)
                });
                then.max(
                    node.else_branch
                        .as_ref()
                        .map(|(_, e)| self.value(e))
                        .unwrap_or_default(),
                )
            }
            Expr::Match(node) => node
                .arms
                .iter()
                .map(|arm| {
                    self.scoped(|this| {
                        this.bind(&arm.pat, Child::Unknown);
                        this.value(&arm.body)
                    })
                })
                .max()
                .unwrap_or_default(),
            Expr::ForLoop(node) => self.scoped(|this| {
                this.bind(&node.pat, Child::Unknown);
                this.rendered_block(&node.body)
            }),
            Expr::While(node) => self.scoped(|this| {
                this.bind_condition(&node.cond);
                this.rendered_block(&node.body)
            }),
            Expr::Loop(node) => {
                // A non-tail branch or initializer may exit a loop early.
                // Scan with the same scopes, including locals inside the loop.
                let mut scan = Templates {
                    structs: self.structs,
                    format: self.format,
                    bindings: self.bindings.clone(),
                    result: Analysis::default(),
                    exits: Some(Child::Value),
                };
                scan.visit_block(&node.body);
                self.rendered_block(&node.body)
                    .max(scan.exits.unwrap_or_default())
            }
            Expr::Macro(node) => self.macro_value(&node.mac),
            Expr::Path(node) => {
                if let Some(ident) = node.path.get_ident() {
                    if let Some((_, value)) =
                        self.bindings.iter().rev().find(|(name, _)| ident == name)
                    {
                        return *value;
                    }
                }
                self.component(&node.path, false, Child::PossiblyAsync)
            }
            Expr::Struct(node) if path_ends(&node.path, &["ErrorBoundary"]) => node
                .fields
                .iter()
                .find(|f| matches!(&f.member, syn::Member::Named(id) if id == "child"))
                .map(|field| self.boundary_child(&field.expr))
                .unwrap_or(Child::PossiblyAsync),
            Expr::Struct(node) => self.component(&node.path, false, Child::Constructed),
            Expr::Call(call) => {
                let Expr::Path(func) = &*call.func else {
                    return Child::Unknown;
                };
                if path_ends(&func.path, &["ErrorBoundary", "new"]) {
                    return call
                        .args
                        .first()
                        .map(|child| self.boundary_child(child))
                        .unwrap_or(Child::PossiblyAsync);
                }
                if path_ends(&func.path, &["Some"]) || path_ends(&func.path, &["perf_ok"]) {
                    return call
                        .args
                        .first()
                        .map(|child| self.value(child))
                        .unwrap_or_default();
                }
                let Some(name) = path_last_ident(&func.path) else {
                    return Child::Value;
                };
                if matches!(name.as_str(), "await_component" | "await_md_component") {
                    return Child::PossiblyAsync;
                }
                if matches!(name.as_str(), "to_async" | "to_md_async") {
                    return Child::Value;
                }
                if ident_starts_uppercase(&name) {
                    self.component(&func.path, false, Child::Constructed)
                } else {
                    self.component(&func.path, true, Child::PossiblyAsync)
                }
            }
            Expr::Lit(_) => Child::Value,
            Expr::Tuple(tuple) => tuple
                .elems
                .iter()
                .map(|expr| self.value(expr))
                .max()
                .unwrap_or_default(),
            _ => Child::Unknown,
        }
    }

    fn boundary_child(&mut self, child: &Expr) -> Child {
        // An opaque tuple member can be async even when another
        // member is a visibly constructed component.
        if let Expr::Tuple(tuple) = child {
            return tuple
                .elems
                .iter()
                .map(|item| self.boundary_child(item))
                .max()
                .unwrap_or_default();
        }
        // The fallback must be synchronous even for the async impl.
        match self.value(child) {
            Child::Unknown => Child::PossiblyAsync,
            child => child,
        }
    }

    /// Resolve simple local names before applying any guesses based on
    /// spelling. A local plain `Panel` says nothing about `other::Panel`.
    fn component(&self, path: &SynPath, associated: bool, fallback: Child) -> Child {
        let Some(mut index) = path.segments.len().checked_sub(1 + usize::from(associated)) else {
            return Child::Unknown;
        };
        // Only bare paths can be constants. FAQ { .. }, FAQ(..) and
        // FAQ::new(..) are constructors, regardless of capitalization.
        let bare = !associated && fallback == Child::PossiblyAsync;
        let last = &path.segments[index].ident;
        let uppercase = bare && !last.to_string().chars().any(char::is_lowercase);
        // Enum::Variant is rendered by the enum's impl. A module-qualified
        // child such as other::Panel still uses its own name.
        let variant = !associated
            && index != 0
            && ident_starts_uppercase(&path.segments[index - 1].ident.to_string());
        if variant {
            index -= 1;
        }
        let name = path.segments[index].ident.to_string();
        if path.leading_colon.is_none()
            && (index == 0 || (index == 1 && path.segments[0].ident == "self"))
        {
            if let Some(info) = self.structs.structs.get(&name) {
                if uppercase && variant && !info.variants.iter().any(|id| last == id) {
                    return Child::Value;
                }
                let implementation = match self.format {
                    Format::Html => info.html,
                    Format::Markdown => info.markdown,
                };
                if implementation.asynchronous {
                    return if implementation.sync && !implementation.constrained {
                        Child::Value
                    } else {
                        Child::PossiblyAsync
                    };
                }
                if implementation.sync {
                    return if variant && bare {
                        Child::Value
                    } else {
                        Child::Constructed
                    };
                }
                // A local data type can have ordinary formatting methods.
                // A directly rendered child may have an impl in another module.
                return if associated { Child::Unknown } else { fallback };
            }
        }
        // A common value constructor is weak evidence. Avoid guessing
        // from an unrelated component named e.g. `Time` or `Url`.
        if !ident_starts_uppercase(&name)
            || uppercase
            || matches!(name.as_str(), "Self" | "None" | "Ok" | "Err")
            || (associated
                && (index == 0 || path.segments[0].ident == "std")
                && matches!(
                    name.as_str(),
                    "String" | "Vec" | "Option" | "Result" | "Cow" | "Arc" | "Rc" | "Box"
                ))
            || path_ends(path, &["Uuid", "new_v4"])
            || path_ends(path, &["Utc", "now"])
        {
            Child::Unknown
        } else {
            fallback
        }
    }
}
