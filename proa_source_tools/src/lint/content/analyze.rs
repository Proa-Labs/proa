// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

use super::discover::{Cfg, Resolver};
use super::*;
use proa_dsl::content::{OmitContent, OmitSelector};
use proa_dsl::md::{parse_template_input, ExprLocation, TemplateExpr, TplNode};
use proa_dsl::parse::{Attribute, HtmlRoot, Node};
use quote::ToTokens;
use syn::{spanned::Spanned, Expr, ImplItemFn, ItemImpl, Pat, Stmt};

type Env = BTreeMap<String, Value>;
/// Keep scope evidence on the rendered value so an unused template or a
/// constructor argument does not make its enclosing view a block.
#[derive(Clone, Default)]
pub(super) struct MarkdownScopes {
    pub block: Option<MarkdownBlock>,
    pub inline_children: Vec<MarkdownSlot>,
    branches: Branches,
    // Some(child) can become None when accessed through a mutable binding.
    in_option: bool,
    // Receiver identities of values rendered directly. Content coverage
    // alone cannot tell Section from &Section or label(Section).
    pub receivers: Vec<String>,
    // Only method calls allow Rust to borrow the receiver implicitly.
    pub method_call: bool,
    // A return before the first block can select an inline representation.
    exits_inline: bool,
    // A labelled break can skip a block inside its target, never one after it.
    breaks: BTreeSet<String>,
}

impl MarkdownScopes {
    fn may_exit(&self) -> bool {
        self.exits_inline || !self.breaks.is_empty()
    }

    pub fn may_skip_child(&self) -> bool {
        self.may_exit() || self.branches == Branches::Optional
    }

    fn has_candidate(&self) -> bool {
        self.always_block() || (!self.receivers.is_empty() && !self.may_skip_child())
    }

    pub fn mark_conditional(&mut self) {
        self.branches = Branches::Optional;
        if let Some(block) = &mut self.block {
            block.conditional = true;
        }
        for slot in &mut self.inline_children {
            slot.branches = Branches::Optional;
        }
    }

    fn always_block(&self) -> bool {
        self.block.as_ref().is_some_and(|b| !b.conditional)
    }
}

#[derive(Clone)]
pub(super) struct MarkdownBlock {
    pub range: SourceRange,
    pub conditional: bool,
}

/// A conditional can select different components, a local template, or
/// neither. Resolve their render modes together before deciding severity.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum Branches {
    #[default]
    Single,
    AllHaveCandidates,
    Optional,
}

#[derive(Clone)]
pub(super) struct MarkdownSlot {
    pub range: SourceRange,
    pub branches: Branches,
    pub template: Option<MarkdownBlock>,
    pub receivers: Vec<String>,
}

#[derive(Clone, Default)]
struct Value {
    markdown: MarkdownScopes,
    parts: Vec<Contribution>,
    boundaries: Vec<Boundary>,
    deps: BTreeSet<String>,
    symbol: Option<String>,
    predicate: Option<String>,
    template: bool,
    elements: Vec<Value>,
    // Block tails preserve tuple order for inline diagnostics, not the
    // provenance, guards or borrows needed to project individual members.
    tuple_for_slots_only: bool,
    fields: BTreeMap<String, Value>,
    // Mutability of each reference around a struct or tuple, inside out.
    // A pattern borrows its fields implicitly, but a field access does not.
    pattern_borrows: Vec<bool>,
    /// A proven Proa metadata handle; mutations here do not write the body.
    metadata: bool,
    /// A deferred callback/future; handing it to opaque code may execute writes.
    callback: bool,
}
impl Value {
    fn projected_element(&self, index: usize) -> Option<&Self> {
        if self.tuple_for_slots_only {
            return None;
        }
        self.elements.get(index)
    }

    fn borrow(&mut self, mutable: bool) {
        if mutable {
            self.mark_mutable_output();
        }
        if !self.fields.is_empty() || !self.elements.is_empty() {
            self.pattern_borrows.push(mutable);
        }
        for ty in &mut self.markdown.receivers {
            ty.insert_str(0, if mutable { "&mut " } else { "&" });
        }
    }

    fn dereference(&mut self) {
        self.pattern_borrows.pop();
        // Do not guess the target of a user-defined Deref implementation.
        self.markdown.receivers.retain_mut(|ty| {
            if let Some(inner) = ty.strip_prefix("&mut ").or_else(|| ty.strip_prefix('&')) {
                *ty = inner.to_owned();
                true
            } else {
                false
            }
        });
    }

    /// Content can flow through a helper even when its result is plain text.
    /// Retain control flow, but only infer scopes for known render adapters.
    fn without_markdown_output(mut self) -> Self {
        self.clear_markdown_output();
        self
    }

    fn clear_markdown_output(&mut self) {
        self.markdown = MarkdownScopes {
            exits_inline: self.markdown.exits_inline,
            breaks: std::mem::take(&mut self.markdown.breaks),
            ..MarkdownScopes::default()
        };
        // A helper can also change a field's type or ownership. Keep its
        // content provenance without inferring a later binding's receiver.
        self.pattern_borrows.clear();
        for child in self.fields.values_mut().chain(&mut self.elements) {
            child.clear_markdown_output();
        }
    }

    fn append(&mut self, other: Value) {
        // A guard that only returns an error doesn't make the next child
        // optional. Keep branch information with the output it describes.
        if other.markdown.branches != Branches::Single
            && (other.markdown.block.is_some() || !other.markdown.receivers.is_empty())
        {
            self.markdown.branches = other.markdown.branches;
        }
        if !self.markdown.always_block() {
            // The incoming block already accounts for its own control flow.
            // Only an earlier exit can make it conditional here.
            // A delegated child's block is resolved later, after the enclosing
            // label has consumed the break that can skip this call.
            if !other.markdown.receivers.is_empty() && self.markdown.may_exit() {
                self.markdown.branches = Branches::Optional;
            }
            if let Some(mut block) = other.markdown.block {
                block.conditional |= self.markdown.may_exit();
                self.markdown.block = Some(block);
            }
            self.markdown.exits_inline |= other.markdown.exits_inline;
            self.markdown.breaks.extend(other.markdown.breaks);
        }
        self.markdown.in_option |= other.markdown.in_option;
        self.markdown
            .inline_children
            .extend(other.markdown.inline_children);
        self.markdown.method_call |= other.markdown.method_call;
        self.markdown.receivers.extend(other.markdown.receivers);
        self.parts.extend(other.parts);
        self.boundaries.extend(other.boundaries);
        self.deps.extend(other.deps);
    }
    // Unlike sequential output, alternatives guarantee a block only if
    // both sides establish one. An omitted else is an empty alternative.
    fn alternative(&mut self, mut other: Self) {
        // Match tuple positions across branches, never adjacent members.
        // If a path omits the whole tuple, use the optional aggregate.
        if self.elements.len() == other.elements.len() {
            for (left, right) in self
                .elements
                .iter_mut()
                .zip(std::mem::take(&mut other.elements))
            {
                left.alternative(right);
            }
        } else {
            self.elements.clear();
        }
        let both = self.markdown.always_block() && other.markdown.always_block();
        let exits_inline = self.markdown.exits_inline || other.markdown.exits_inline;
        let both_candidates = self.markdown.has_candidate() && other.markdown.has_candidate();
        // A break on either branch can skip later output, even if the
        // other branch has already rendered a block.
        self.markdown.breaks.append(&mut other.markdown.breaks);
        self.append(other);
        self.markdown.branches = if both_candidates {
            Branches::AllHaveCandidates
        } else {
            Branches::Optional
        };
        self.markdown.exits_inline = exits_inline;
        if let Some(block) = &mut self.markdown.block {
            block.conditional = !both;
        }
    }

    // Tuple members render in sequence. Keep each member's alternatives in
    // its own slot, even when the tuple came from a local binding. The
    // aggregate still describes content, but must not be rendered twice.
    fn take_inline_slots(&mut self, range: &SourceRange, slots: &mut Vec<MarkdownSlot>) {
        let scope = &mut self.markdown;
        if scope.block.is_none() && (self.template || scope.receivers.is_empty()) {
            return;
        }
        let branches = std::mem::take(&mut scope.branches);
        let template = scope.block.take();
        let receivers = std::mem::take(&mut scope.receivers);
        if self.elements.is_empty() {
            slots.push(MarkdownSlot {
                range: range.clone(),
                branches,
                template,
                receivers,
            });
        } else {
            for member in &mut self.elements {
                member.take_inline_slots(range, slots);
            }
        }
    }

    fn mark_conditional(&mut self) {
        self.markdown.mark_conditional();
        for member in &mut self.elements {
            member.mark_conditional();
        }
    }

    // A branch-local assignment can remove a child without updating the
    // outer environment. Include projections through structs and tuples.
    fn mark_mutable_output(&mut self) {
        if self.markdown.in_option {
            self.mark_conditional();
        }
        for field in self.fields.values_mut().chain(&mut self.elements) {
            field.mark_mutable_output();
        }
    }

    fn guarded(mut self, guards: &[Presence]) -> Self {
        for part in &mut self.parts {
            let mut p = guards.to_vec();
            p.extend(part.presence.clone());
            // Implicit Option presence and an explicit `if let Some(...)`
            // can prove the same guard. Keep one obligation, in source order.
            let mut seen = BTreeSet::new();
            p.retain(|guard| seen.insert(guard.expression.clone()));
            part.presence = p;
        }
        self
    }
}
#[derive(Clone)]
struct Analyzer<'a> {
    path: &'a Path,
    target: &'a TargetDescriptor,
    resolver: &'a Resolver,
    context: String,
    proa_context: bool,
    optional_inputs: BTreeSet<String>,
    omissions: Vec<Omission>,
    bindings: BTreeMap<String, Vec<ContentKey>>,
    bindings_initialized: bool,
    sink_range: Option<SourceRange>,
    /// The raw Markdown slot being analyzed, for sub-expression locations.
    slots: Vec<TemplateExpr>,
    local_items: Vec<String>,
}
fn bare(expr: &Expr) -> Option<String> {
    match expr {
        Expr::Path(p) if p.qself.is_none() && p.path.segments.len() == 1 => {
            Some(p.path.segments[0].ident.to_string())
        }
        Expr::Paren(p) => bare(&p.expr),
        Expr::Reference(r) => bare(&r.expr),
        Expr::Unary(u) if matches!(u.op, syn::UnOp::Deref(_)) => bare(&u.expr),
        _ => None,
    }
}
fn syntax<T: ToTokens>(t: &T) -> String {
    t.to_token_stream().to_string()
}
#[derive(Default)]
struct Exits<'a> {
    // Only the Markdown scope analysis needs to consider opaque macros.
    markdown: Option<&'a Analyzer<'a>>,
    local: bool,
    nonlocal: bool,
    labels: Vec<syn::Ident>,
    breaks: BTreeSet<String>,
}

fn returns_error(exit: &syn::ExprReturn) -> bool {
    matches!(exit.expr.as_deref(), Some(Expr::Call(c))
        if matches!(c.func.as_ref(), Expr::Path(p) if p.path.is_ident("Err")))
}

impl<'ast> syn::visit::Visit<'ast> for Exits<'_> {
    fn visit_macro(&mut self, mac: &'ast syn::Macro) {
        self.nonlocal |= self
            .markdown
            .is_some_and(|analyzer| analyzer.macro_may_exit(mac));
    }
    fn visit_expr(&mut self, expr: &'ast Expr) {
        let label = match expr {
            Expr::Block(b) => b.label.as_ref(),
            Expr::ForLoop(b) => b.label.as_ref(),
            Expr::While(b) => b.label.as_ref(),
            Expr::Loop(b) => b.label.as_ref(),
            _ => None,
        };
        if let Some(label) = label {
            self.labels.push(label.name.ident.clone());
        }
        syn::visit::visit_expr(self, expr);
        if label.is_some() {
            self.labels.pop();
        }
    }
    fn visit_expr_return(&mut self, exit: &'ast syn::ExprReturn) {
        self.local = true;
        // An error never provides a successful inline representation.
        self.nonlocal |= !returns_error(exit);
        syn::visit::visit_expr_return(self, exit);
    }
    fn visit_expr_break(&mut self, expr: &'ast syn::ExprBreak) {
        self.local = true;
        if let Some(label) = &expr.label {
            if !self.labels.contains(&label.ident) {
                self.breaks.insert(label.ident.to_string());
            }
        }
        // The break value can return from the enclosing function before the break.
        syn::visit::visit_expr_break(self, expr);
    }
    fn visit_expr_continue(&mut self, _: &'ast syn::ExprContinue) {
        self.local = true;
    }
    fn visit_expr_closure(&mut self, _: &'ast syn::ExprClosure) {}
    fn visit_expr_async(&mut self, _: &'ast syn::ExprAsync) {}
    fn visit_item(&mut self, _: &'ast syn::Item) {}
}
fn has_early_exit(block: &syn::Block) -> bool {
    let mut exits = Exits::default();
    syn::visit::Visit::visit_block(&mut exits, block);
    exits.local || exits.nonlocal
}
fn predicate_expression(expr: &Expr, env: &Env) -> Option<String> {
    match expr {
        Expr::Path(path) if path.path.segments.len() == 1 => {
            let name = path.path.segments[0].ident.to_string();
            if name == "self" {
                Some("self".into())
            } else {
                env.get(&name).and_then(|v| {
                    if v.symbol
                        .as_deref()
                        .is_some_and(|symbol| symbol.starts_with("@context"))
                    {
                        None
                    } else {
                        v.predicate.clone().or_else(|| v.symbol.clone())
                    }
                })
            }
        }
        Expr::Field(field) => Some(format!(
            "{}.{}",
            predicate_expression(&field.base, env)?,
            syntax(&field.member)
        )),
        Expr::Lit(literal) => Some(syntax(&literal.lit)),
        Expr::Binary(binary) => Some(format!(
            "({} {} {})",
            predicate_expression(&binary.left, env)?,
            syntax(&binary.op),
            predicate_expression(&binary.right, env)?
        )),
        Expr::Unary(unary) => Some(format!(
            "{}({})",
            syntax(&unary.op),
            predicate_expression(&unary.expr, env)?
        )),
        Expr::Paren(paren) => predicate_expression(&paren.expr, env),
        Expr::Reference(reference) => predicate_expression(&reference.expr, env),
        Expr::MethodCall(method)
            if method.args.is_empty()
                && matches!(
                    method.method.to_string().as_str(),
                    "is_empty" | "is_some" | "is_none" | "len" | "as_ref" | "as_str" | "as_deref"
                ) =>
        {
            Some(format!(
                "{}.{}()",
                predicate_expression(&method.receiver, env)?,
                method.method
            ))
        }
        _ => None,
    }
}
fn bind_field(parent: &Value, pat: &Pat, mut field: Value, env: &mut Env) {
    let explicit = matches!(pat, Pat::Reference(_))
        || matches!(pat, Pat::Ident(p) if p.by_ref.is_some() || p.mutability.is_some());
    if !explicit && !parent.pattern_borrows.is_empty() {
        field.borrow(parent.pattern_borrows.iter().all(|mutable| *mutable));
    }
    bind(pat, field, env);
}

fn bind(pat: &Pat, value: Value, env: &mut Env) {
    match pat {
        Pat::Ident(p) => {
            let mut binding = value.clone();
            if p.by_ref.is_some() {
                binding.borrow(p.mutability.is_some());
            } else if p.mutability.is_some() {
                binding.mark_mutable_output();
            }
            env.insert(p.ident.to_string(), binding);
            if let Some((_, pattern)) = &p.subpat {
                bind(pattern, value, env);
            }
        }
        Pat::Type(p) => bind(&p.pat, value, env),
        Pat::Reference(p) => {
            let mut value = value;
            value.dereference();
            bind(&p.pat, value, env);
        }
        Pat::Struct(p) => {
            for field in &p.fields {
                let member = syntax(&field.member);
                let mut v = if let Some(field) = value.fields.get(&member) {
                    field.clone()
                } else if value.symbol.is_some() {
                    value.clone()
                } else {
                    Value {
                        boundaries: vec![Boundary {
                            may_hide_content: true,
                            message: "destructured field has unresolved provenance".into(),
                            range: span_range(Path::new(""), field.span()),
                        }],
                        ..Value::default()
                    }
                };
                if value.symbol.is_some() {
                    v.symbol = value.symbol.as_ref().map(|s| format!("{s}.{member}"));
                }
                if let Some(symbol) = &v.symbol {
                    v.deps = BTreeSet::from([symbol.clone()]);
                    v.parts.clear();
                    v.predicate = None;
                }
                bind_field(&value, &field.pat, v, env);
            }
        }
        Pat::Tuple(p) => {
            for (index, pat) in p.elems.iter().enumerate() {
                let mut v = value.projected_element(index).cloned().unwrap_or_else(|| {
                    if value.symbol.is_some() {
                        value.clone()
                    } else {
                        Value {
                            boundaries: vec![Boundary {
                                may_hide_content: true,
                                message: "destructured tuple has unresolved provenance".into(),
                                range: span_range(Path::new(""), pat.span()),
                            }],
                            ..Value::default()
                        }
                    }
                });
                if value.symbol.is_some() {
                    v.symbol = value.symbol.as_ref().map(|s| format!("{s}.{index}"));
                }
                if let Some(symbol) = &v.symbol {
                    v.deps = BTreeSet::from([symbol.clone()]);
                    v.parts.clear();
                    v.predicate = None;
                }
                bind_field(&value, pat, v, env);
            }
        }
        _ => {
            struct Bindings(Vec<String>);
            impl<'ast> syn::visit::Visit<'ast> for Bindings {
                fn visit_pat_ident(&mut self, pat: &'ast syn::PatIdent) {
                    self.0.push(pat.ident.to_string());
                    syn::visit::visit_pat_ident(self, pat);
                }
            }
            let mut names = Bindings(Vec::new());
            syn::visit::Visit::visit_pat(&mut names, pat);
            for name in names.0 {
                env.insert(
                    name,
                    Value {
                        boundaries: vec![Boundary {
                            may_hide_content: true,
                            message: "this binding pattern's provenance is not analyzed".into(),
                            range: span_range(Path::new(""), pat.span()),
                        }],
                        ..Value::default()
                    },
                );
            }
        }
    }
}
impl Analyzer<'_> {
    fn range(&self, span: Span, override_range: Option<&SourceRange>) -> SourceRange {
        // Inside a raw Markdown slot, point at the sub-expression itself (an
        // `if` condition, a `for` iterator) rather than at the whole slot.
        if let Some(location) = self.slots.last().and_then(|slot| slot.locate(span)) {
            return self.location_range(&location);
        }
        override_range
            .cloned()
            .unwrap_or_else(|| span_range(self.path, span))
    }
    // Conditions and opaque expressions can still exit before a later
    // block. Scan just the control flow without adding content evidence.
    fn markdown_exits(&self, expr: &Expr) -> MarkdownScopes {
        if !matches!(self.target.syntax, TemplateSyntax::Markdown) {
            return MarkdownScopes::default();
        }
        let mut exits = Exits {
            markdown: Some(self),
            ..Exits::default()
        };
        syn::visit::Visit::visit_expr(&mut exits, expr);
        MarkdownScopes {
            exits_inline: exits.nonlocal,
            breaks: exits.breaks,
            ..MarkdownScopes::default()
        }
    }

    fn if_output(&self, condition: &Expr, mut yes: Value, no: Option<Value>) -> Value {
        yes.alternative(no.unwrap_or_default());
        let exits = self.markdown_exits(condition);
        if exits.may_exit() {
            yes.markdown.exits_inline |= exits.exits_inline;
            yes.markdown.breaks.extend(exits.breaks);
            yes.mark_conditional();
        }
        yes
    }

    fn boundary(
        &self,
        expr: &Expr,
        message: impl Into<String>,
        override_range: Option<&SourceRange>,
    ) -> Value {
        let message = message.into();
        Value {
            markdown: self.markdown_exits(expr),
            boundaries: vec![Boundary {
                may_hide_content: !message.starts_with("unnamed static"),
                message,
                range: self.range(expr.span(), override_range),
            }],
            ..Value::default()
        }
    }
    fn enter_block(&mut self, block: &syn::Block) -> usize {
        let start = self.local_items.len();
        if matches!(self.target.syntax, TemplateSyntax::Markdown) {
            super::discover::local_item_names(block, &mut self.local_items);
        }
        start
    }

    fn markdown_receiver(&self, ty: &str, expr: &Expr) -> MarkdownScopes {
        let mut scope = MarkdownScopes::default();
        // A constructor tells us the path, but not which type or const
        // arguments Rust inferred. A specialized impl might lose to an
        // implicit borrow. Lifetimes alone are fine.
        if self.resolver.generic_children.contains(ty) {
            return scope;
        }
        let constructor = match expr {
            Expr::Call(call) => call.func.as_ref(),
            other => other,
        };
        let path = match constructor {
            Expr::Path(path) => &path.path,
            Expr::Struct(item) => &item.path,
            _ => return scope,
        };
        if !self.local_items.is_empty() && path.leading_colon.is_none() {
            if let Some(first) = path.segments.first() {
                let name = first.ident.to_string();
                if !matches!(name.as_str(), "crate" | "self" | "super")
                    && self
                        .local_items
                        .iter()
                        .any(|item| item == "*" || item == &name)
                {
                    return scope;
                }
            }
        }
        scope.receivers.push(ty.to_owned());
        if self.resolver.conditional_import(path) {
            scope.branches = Branches::Optional;
        }
        scope
    }

    fn part(&self, key: ContentKey, expr: &Expr, override_range: Option<&SourceRange>) -> Value {
        let markdown = match (&self.target.syntax, &key) {
            (TemplateSyntax::Markdown, ContentKey::Child { ty, .. }) => {
                self.markdown_receiver(ty, expr)
            }
            _ => MarkdownScopes::default(),
        };
        Value {
            markdown,
            deps: key.inputs(),
            parts: vec![Contribution {
                key,
                presence: Vec::new(),
                range: self.range(expr.span(), override_range),
            }],
            ..Value::default()
        }
    }
    fn option_variant(&self, path: &syn::Path, env: &Env, variant: &str) -> bool {
        let name = self.resolver.path(path);
        (name == format!("core::option::Option::{variant}")
            || name == format!("std::option::Option::{variant}"))
            || (path.segments.len() == 1
                && path.is_ident(variant)
                && name == format!("{}::{variant}", self.resolver.module)
                && !env.contains_key(variant)
                && !self.resolver.functions.contains(&name)
                && !self.resolver.constants.contains_key(&name)
                && self.resolver.known_type(path).is_none())
    }

    fn bind_condition(
        &mut self,
        binding: &syn::ExprLet,
        env: &Env,
        inner: &mut Env,
        location: Option<&SourceRange>,
    ) {
        let value = self.expr(&binding.expr, env, location);
        if let Pat::TupleStruct(pattern) = binding.pat.as_ref() {
            if self.option_variant(&pattern.path, env, "Some") && pattern.elems.len() == 1 {
                bind(&pattern.elems[0], value, inner);
                return;
            }
        }
        bind(&binding.pat, value, inner);
    }

    fn type_identity(&self, ty: &syn::TypePath) -> String {
        if ty.qself.is_some() {
            return syntax(ty);
        }
        let mut identity = self.resolver.path(&ty.path);
        for segment in &ty.path.segments {
            if let syn::PathArguments::AngleBracketed(arguments) = &segment.arguments {
                let arguments = arguments
                    .args
                    .iter()
                    .map(|argument| match argument {
                        syn::GenericArgument::Type(syn::Type::Path(ty)) => self.type_identity(ty),
                        _ => syntax(argument),
                    })
                    .collect::<Vec<_>>()
                    .join(",");
                identity.push_str(&format!("<{arguments}>"));
            }
        }
        identity
    }

    fn input_identity(&self, expr: &Expr, env: &Env) -> Option<String> {
        if let Some(identity) = predicate_expression(expr, env) {
            return Some(identity);
        }
        match expr {
            Expr::Call(call) => {
                let Expr::Path(function) = call.func.as_ref() else {
                    return None;
                };
                if bare(&call.func).is_some_and(|name| env.contains_key(&name)) {
                    return None;
                }
                let args = call
                    .args
                    .iter()
                    .map(|arg| self.input_identity(arg, env))
                    .collect::<Option<Vec<_>>>()?;
                Some(format!(
                    "{}({})",
                    self.resolver.path(&function.path),
                    args.join(",")
                ))
            }
            _ => None,
        }
    }

    fn static_markup(
        &mut self,
        expr: &Expr,
        env: &Env,
        location: Option<&SourceRange>,
    ) -> Option<Value> {
        let text = match expr {
            Expr::Lit(literal) => {
                let syn::Lit::Str(text) = &literal.lit else {
                    return None;
                };
                text.value()
            }
            Expr::Path(path) if !bare(expr).is_some_and(|name| env.contains_key(&name)) => self
                .resolver
                .constants
                .get(&self.resolver.path(&path.path))?
                .clone()?,
            _ => return None,
        };
        let root = syn::parse2::<HtmlRoot>(text.parse().ok()?).ok()?;
        // Rust-template expressions and bare text are not a valid model of raw
        // HTML. Only inspect fully static markup; otherwise retain the boundary.
        fn static_nodes(nodes: &[Node]) -> bool {
            nodes.iter().all(|node| match node {
                Node::Element(element) => {
                    !element
                        .attrs
                        .iter()
                        .any(|attr| matches!(attr, Attribute::Dynamic { .. }))
                        && static_nodes(&element.children)
                }
                Node::Fragment(children) => static_nodes(children),
                Node::Doctype(_) | Node::XmlDeclaration(_) => true,
                _ => false,
            })
        }
        static_nodes(&root.nodes).then(|| self.html(&root.nodes, env, location))
    }

    fn literal(&self, text: &str, range: SourceRange) -> Value {
        let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
        if !text.chars().any(char::is_alphanumeric) {
            return Value::default();
        }
        Value {
            parts: vec![Contribution {
                key: ContentKey::Literal(text),
                presence: Vec::new(),
                range,
            }],
            ..Value::default()
        }
    }

    fn markdown_text(&self, text: &str, range: SourceRange) -> Value {
        use pulldown_cmark::{Event, Parser, Tag, TagEnd};
        const SLOT_SENTINEL: char = '\u{E000}';
        let mut value = Value::default();
        let mut paragraph = String::new();
        let mut inline_labels: Vec<String> = Vec::new();
        let flush_segments = |value: &mut Value, buffer: &mut String| {
            for segment in buffer.split(SLOT_SENTINEL) {
                value.append(self.literal(segment, range.clone()));
            }
            buffer.clear();
        };
        for event in Parser::new(text) {
            match event {
                Event::Text(text) | Event::Code(text) => {
                    paragraph.push_str(&text);
                    for label in &mut inline_labels {
                        label.push_str(&text);
                    }
                }
                Event::SoftBreak | Event::HardBreak => {
                    paragraph.push(' ');
                    for label in &mut inline_labels {
                        label.push(' ');
                    }
                }
                Event::Start(Tag::Link { dest_url, .. } | Tag::Image { dest_url, .. }) => {
                    if !dest_url.contains(SLOT_SENTINEL) {
                        value.append(self.literal(&dest_url, range.clone()));
                    }
                    inline_labels.push(String::new());
                }
                Event::End(TagEnd::Link | TagEnd::Image) => {
                    if let Some(mut label) = inline_labels.pop() {
                        flush_segments(&mut value, &mut label);
                    }
                }
                Event::End(
                    TagEnd::Paragraph
                    | TagEnd::Heading(_)
                    | TagEnd::CodeBlock
                    | TagEnd::Item
                    | TagEnd::TableCell,
                ) => {
                    flush_segments(&mut value, &mut paragraph);
                }
                _ => {}
            }
        }
        flush_segments(&mut value, &mut paragraph);
        value
    }

    fn predicate(
        &mut self,
        expr: &Expr,
        env: &Env,
        negated: bool,
        override_range: Option<&SourceRange>,
    ) -> Presence {
        if let Expr::Let(condition) = expr {
            if let Pat::TupleStruct(pattern) = condition.pat.as_ref() {
                if self.option_variant(&pattern.path, env, "Some") && pattern.elems.len() == 1 {
                    if let Some(symbol) = self.expr(&condition.expr, env, override_range).symbol {
                        return Presence {
                            expression: if negated {
                                format!("!({symbol}.is_some())")
                            } else {
                                format!("{symbol}.is_some()")
                            },
                            range: self.range(expr.span(), override_range),
                        };
                    }
                }
            }
        }
        // Rewrite only proven local input aliases. Never resolve a local by
        // looking up later bindings with the same spelling.
        let expression = predicate_expression(expr, env).unwrap_or_else(|| {
            format!(
                "@unchecked:{}:{}:{}:{}",
                self.path.display(),
                self.range(expr.span(), override_range).line,
                self.range(expr.span(), override_range).column,
                syntax(expr)
            )
        });
        Presence {
            expression: if negated {
                format!("!({expression})")
            } else {
                expression
            },
            range: self.range(expr.span(), override_range),
        }
    }
    fn expr(&mut self, expr: &Expr, env: &Env, override_range: Option<&SourceRange>) -> Value {
        match expr {
            Expr::Paren(p) => self.expr(&p.expr, env, override_range),
            Expr::Group(g) => self.expr(&g.expr, env, override_range),
            Expr::Reference(r) => {
                let mut value = self.expr(&r.expr, env, override_range);
                value.borrow(r.mutability.is_some());
                value
            }
            Expr::Unary(u) if matches!(u.op, syn::UnOp::Deref(_)) => {
                let mut value = self.expr(&u.expr, env, override_range);
                value.dereference();
                value
            }
            Expr::Try(t) => self.expr(&t.expr, env, override_range),
            Expr::Path(p) => {
                if self.option_variant(&p.path, env, "None") {
                    return Value::default();
                }
                if let Some(name) = bare(expr) {
                    if name == "self" {
                        return Value {
                            deps: BTreeSet::from(["self".into()]),
                            symbol: Some("self".into()),
                            ..Value::default()
                        };
                    }
                    if let Some(v) = env.get(&name) {
                        let mut v = v.clone();
                        if !v.template {
                            for part in &mut v.parts {
                                part.range = self.range(expr.span(), override_range);
                            }
                        }
                        if v.parts.is_empty() {
                            if let Some(s) = &v.symbol {
                                let mut output =
                                    self.part(ContentKey::Value(s.clone()), expr, override_range);
                                output.symbol = Some(s.clone());
                                return output;
                            }
                        }
                        return v;
                    }
                }
                let path = self.resolver.path(&p.path);
                if self.resolver.constants.contains_key(&path) {
                    let mut value =
                        self.part(ContentKey::Value(path.clone()), expr, override_range);
                    value.symbol = Some(path);
                    return value;
                }
                if self.resolver.unit_variants.contains(&path) {
                    let symbol = format!("{VARIANT_SIGIL}{path}");
                    let mut value =
                        self.part(ContentKey::Value(symbol.clone()), expr, override_range);
                    value.symbol = Some(symbol);
                    return value;
                }
                if let Some(ty) = self.resolver.known_type(&p.path) {
                    return self.part(
                        ContentKey::Child {
                            ty,
                            inputs: BTreeSet::new(),
                        },
                        expr,
                        override_range,
                    );
                }
                self.boundary(
                    expr,
                    format!(
                        "the value `{}` has no resolved input provenance",
                        syntax(expr)
                    ),
                    override_range,
                )
            }
            Expr::Field(f) => {
                let base = self.expr(&f.base, env, override_range);
                let projected = match &f.member {
                    syn::Member::Named(name) => base.fields.get(&name.to_string()),
                    syn::Member::Unnamed(index) => base.projected_element(index.index as usize),
                };
                if let Some(projected) = projected {
                    let mut value = projected.clone();
                    for part in &mut value.parts {
                        part.range = self.range(expr.span(), override_range);
                    }
                    return value;
                }
                if let Some(symbol) = base.symbol {
                    if symbol.starts_with("@context") {
                        return self.boundary(
                            expr,
                            "output-context state is not shared component content",
                            override_range,
                        );
                    }
                    let field = format!("{symbol}.{}", syntax(&f.member));
                    let mut value =
                        self.part(ContentKey::Value(field.clone()), expr, override_range);
                    value.symbol = Some(field.clone());
                    if self.optional_inputs.contains(&field) {
                        for part in &mut value.parts {
                            part.presence.push(Presence {
                                expression: format!("{field}.is_some()"),
                                range: self.range(expr.span(), override_range),
                            });
                        }
                    }
                    value
                } else {
                    self.boundary(
                        expr,
                        "a field access crosses a transformed or unresolved value",
                        override_range,
                    )
                }
            }
            Expr::Macro(m) => self.template(m, env, override_range),
            Expr::Call(c) => {
                if let Expr::Path(function) = c.func.as_ref() {
                    let path = self.resolver.path(&function.path);
                    if path == "proa_core::StaticRaw" && c.args.len() == 1 {
                        if let Some(value) = self.static_markup(&c.args[0], env, override_range) {
                            return value;
                        }
                    }
                    if c.args.len() == 1 && self.option_variant(&function.path, env, "Some") {
                        let mut value = self.expr(&c.args[0], env, override_range);
                        value.markdown.in_option =
                            matches!(self.target.syntax, TemplateSyntax::Markdown);
                        return value;
                    }
                    if self.target.adapters.contains(&path) && c.args.len() == 1 {
                        return self.expr(&c.args[0], env, override_range);
                    }
                    // A Suspense fallback is a placeholder: HTML replaces it
                    // with the child, and Markdown renders the child inline
                    // and never the fallback. Only the child is content.
                    if path == "proa_stream::Suspense::new" && c.args.len() == 2 {
                        return self.expr(&c.args[0], env, override_range);
                    }
                    let mut child = function.path.clone();
                    if child.segments.last().is_some_and(|s| s.ident == "new") {
                        child.segments.pop();
                    }
                    if let Some(ty) = self.resolver.known_type(&child) {
                        let mut deps = BTreeSet::new();
                        let mut boundaries = Vec::new();
                        for (index, arg) in c.args.iter().enumerate() {
                            let v = self.expr(arg, env, override_range);
                            deps.insert(format!(
                                "@arg:{index}={}",
                                v.deps.iter().cloned().collect::<Vec<_>>().join("|")
                            ));
                            deps.extend(v.deps);
                            boundaries
                                .extend(v.boundaries.into_iter().filter(|b| b.may_hide_content));
                        }
                        let mut v =
                            self.part(ContentKey::Child { ty, inputs: deps }, expr, override_range);
                        v.boundaries = boundaries;
                        return v;
                    }
                }
                let inputs = c
                    .args
                    .iter()
                    .map(|arg| self.expr(arg, env, override_range))
                    .collect();
                self.helper_inputs(expr, inputs, override_range)
            }
            Expr::Struct(s) => {
                if let Some(ty) = self.resolver.known_type(&s.path) {
                    let mut deps = BTreeSet::new();
                    let mut boundaries = Vec::new();
                    let mut fields = BTreeMap::new();
                    for field in &s.fields {
                        let member = syntax(&field.member);
                        fields.insert(member.clone(), self.expr(&field.expr, env, override_range));
                        if member == "class" || member == "style" || member.starts_with("on_") {
                            continue;
                        }
                        let v = self.expr(&field.expr, env, override_range);
                        deps.insert(format!(
                            "@field:{}={}",
                            syntax(&field.member),
                            v.deps.iter().cloned().collect::<Vec<_>>().join("|")
                        ));
                        deps.extend(v.deps);
                        boundaries.extend(v.boundaries.into_iter().filter(|b| b.may_hide_content));
                    }
                    if let Some(rest) = &s.rest {
                        let v = self.expr(rest, env, override_range);
                        deps.extend(v.deps);
                        boundaries.extend(v.boundaries);
                    }
                    let mut v =
                        self.part(ContentKey::Child { ty, inputs: deps }, expr, override_range);
                    v.boundaries = boundaries;
                    v.fields = fields;
                    v
                } else {
                    self.boundary(
                        expr,
                        "this constructed output type is unresolved",
                        override_range,
                    )
                }
            }
            Expr::MethodCall(m) => {
                // WebContext::url only changes the deployment mount. Its
                // semantic contribution remains the application-local path.
                // Recognize the typed context receiver, never arbitrary `url`
                // methods with application-defined behavior.
                if self.proa_context
                    && m.method == "url"
                    && m.args.len() == 1
                    && self.output_arg(&m.receiver, env)
                {
                    return self.expr(&m.args[0], env, override_range);
                }
                if self.metadata_receiver(expr, env)
                    || (self.proa_context
                        && self.output_arg(&m.receiver, env)
                        && m.method == "md_set_inline")
                {
                    let mut value = self.boundary(
                        expr,
                        "rendered context metadata is outside content input analysis",
                        override_range,
                    );
                    value.metadata = true;
                    return value;
                }
                if self.proa_context
                    && self.output_arg(&m.receiver, env)
                    && m.method == "load_typed"
                {
                    if let Some(key) = m
                        .args
                        .iter()
                        .map(|arg| self.input_identity(arg, env))
                        .collect::<Option<Vec<_>>>()
                    {
                        let types = m
                            .turbofish
                            .as_ref()
                            .map(|args| {
                                args.args
                                    .iter()
                                    .map(|arg| match arg {
                                        syn::GenericArgument::Type(syn::Type::Path(ty)) => {
                                            self.type_identity(ty)
                                        }
                                        _ => syntax(arg),
                                    })
                                    .collect::<Vec<_>>()
                            })
                            .unwrap_or_default();
                        // The identity doubles as the name diagnostics
                        // print, so it reads as the call the author wrote.
                        let turbofish = if types.is_empty() {
                            String::new()
                        } else {
                            format!("::<{}>", types.join(", "))
                        };
                        let symbol =
                            format!("{LOAD_SIGIL}cx.load_typed{turbofish}({})", key.join(", "));
                        return Value {
                            symbol: Some(symbol.clone()),
                            deps: BTreeSet::from([symbol]),
                            ..Value::default()
                        };
                    }
                }
                let receiver = self.expr(&m.receiver, env, override_range);
                if m.method == "map_or"
                    && m.args.len() == 2
                    && matches!(&m.args[0], Expr::Lit(lit) if matches!(&lit.lit, syn::Lit::Str(text) if text.value().is_empty()))
                    && matches!(&m.args[1], Expr::Path(path) if self.resolver.path(&path.path) == "proa_core::MdCodeContent::md_code_content")
                {
                    return receiver.without_markdown_output();
                }

                if m.args.is_empty()
                    && matches!(
                        m.method.to_string().as_str(),
                        "as_ref"
                            | "as_deref"
                            | "as_str"
                            | "clone"
                            | "copied"
                            | "cloned"
                            | "iter"
                            | "into_iter"
                            | "unwrap_or_default"
                    )
                {
                    return receiver.without_markdown_output();
                }
                if m.args.is_empty() && m.method == "len" {
                    if let Some(symbol) = receiver.symbol {
                        return self.part(
                            ContentKey::Value(format!("{symbol}.len()")),
                            expr,
                            override_range,
                        );
                    }
                }
                let mut inputs = vec![receiver];
                inputs.extend(m.args.iter().map(|arg| self.expr(arg, env, override_range)));
                self.helper_inputs(expr, inputs, override_range)
            }
            Expr::Lit(l) => {
                let meaningful = match &l.lit {
                    syn::Lit::Str(text) => text.value().chars().any(char::is_alphanumeric),
                    _ => true,
                };
                let mut value = if meaningful {
                    match &l.lit {
                        syn::Lit::Str(text) => {
                            self.literal(&text.value(), self.range(expr.span(), override_range))
                        }
                        _ => self.part(ContentKey::Literal(syntax(&l.lit)), expr, override_range),
                    }
                } else {
                    Value::default()
                };
                value.deps.insert(match &l.lit {
                    syn::Lit::Str(text) => format!("@literal:{:?}", text.value()),
                    _ => format!("@literal:{}", syntax(&l.lit)),
                });
                value
            }
            Expr::If(i) => {
                let condition = self.predicate(&i.cond, env, false, override_range);
                let mut branch_env = env.clone();
                if let Expr::Let(binding) = i.cond.as_ref() {
                    self.bind_condition(binding, env, &mut branch_env, override_range);
                }
                let v = self
                    .value_block(&i.then_branch, &branch_env, override_range)
                    .guarded(&[condition]);
                let other = i.else_branch.as_ref().map(|(_, other)| {
                    let condition = self.predicate(&i.cond, env, true, override_range);
                    self.expr(other, env, override_range).guarded(&[condition])
                });
                self.if_output(&i.cond, v, other)
            }
            Expr::Block(b) => {
                let mut value = self.value_block(&b.block, env, override_range);
                if b.label.is_some() && self.markdown_exits(expr).may_exit() {
                    value.mark_conditional();
                }
                value
            }
            Expr::ForLoop(f) => self.loop_value(&f.pat, &f.expr, &f.body, env, override_range),
            Expr::Array(a) => {
                let mut v = Value::default();
                for element in &a.elems {
                    v.append(self.expr(element, env, override_range));
                }
                v
            }
            Expr::Tuple(tuple) => {
                let mut output = Value::default();
                for (index, expr) in tuple.elems.iter().enumerate() {
                    let mut value = self.expr(expr, env, override_range);
                    value.predicate = predicate_expression(expr, env);
                    output.deps.insert(format!(
                        "@element:{index}={}",
                        value.deps.iter().cloned().collect::<Vec<_>>().join("|")
                    ));
                    output.elements.push(value.clone());
                    output.append(value);
                }
                // (A, Option<B>) can lose B. Only Option<(A, B)> can lose both.
                output.markdown.in_option = false;
                output
            }
            Expr::Closure(_) | Expr::Async(_) => {
                let mut value = self.boundary(
                    expr,
                    "a deferred callback requires a known invocation/iteration model",
                    override_range,
                );
                value.callback = true;
                value
            }
            Expr::Await(a) => {
                let mut v = self.expr(&a.base, env, override_range);
                if !v
                    .symbol
                    .as_deref()
                    .is_some_and(|symbol| symbol.starts_with(LOAD_SIGIL))
                {
                    v.boundaries.push(Boundary {
                        may_hide_content: true,
                        message: "awaited output has an unknown invocation model".into(),
                        range: self.range(expr.span(), override_range),
                    });
                }
                v
            }
            _ => self.boundary(
                expr,
                format!(
                    "this output expression (`{}`) is outside the supported analysis",
                    syntax(expr)
                ),
                override_range,
            ),
        }
    }
    fn local(&mut self, local: &syn::Local, env: &mut Env, override_range: Option<&SourceRange>) {
        if let Some(init) = &local.init {
            let mut value = self.expr(&init.expr, env, override_range);
            value.predicate = predicate_expression(&init.expr, env);
            bind(&local.pat, value.clone(), env);
            for value in env.values_mut() {
                for boundary in &mut value.boundaries {
                    if boundary.range.path.as_os_str().is_empty() {
                        boundary.range = self.range(local.span(), override_range);
                    }
                }
            }
            if init.diverge.is_some() {
                let mut value = value;
                value.boundaries.push(Boundary {
                    may_hide_content: true,
                    message: "let-else control flow is not analyzed".into(),
                    range: self.range(local.span(), override_range),
                });
                bind(&local.pat, value, env);
            }
        }
    }
    fn value_block(
        &mut self,
        block: &syn::Block,
        env: &Env,
        override_range: Option<&SourceRange>,
    ) -> Value {
        let local_start = self.enter_block(block);
        let mut env = env.clone();
        let mut result = Value::default();
        for (index, stmt) in block.stmts.iter().enumerate() {
            let is_tail = index + 1 == block.stmts.len();
            match stmt {
                Stmt::Local(local) => self.local(local, &mut env, override_range),
                // Match the shared macro lowering: only the block tail renders.
                Stmt::Expr(expr, None) if is_tail => {
                    let mut tail = self.expr(expr, &env, override_range);
                    if matches!(self.target.syntax, TemplateSyntax::Markdown) {
                        // Only the tail supplies the tuple rendered by this block.
                        result.elements = std::mem::take(&mut tail.elements);
                        result.tuple_for_slots_only = !result.elements.is_empty();
                    }
                    result.append(tail)
                }
                Stmt::Expr(Expr::Assign(a), _) => {
                    if let Some(name) = bare(&a.left) {
                        env.insert(
                            name,
                            self.boundary(
                                expr_from_assign(a),
                                "assigned local has unresolved control flow",
                                override_range,
                            ),
                        );
                    }
                }
                Stmt::Expr(Expr::Return(r), _) => {
                    if let Some(value) = &r.expr {
                        result.append(self.expr(value, &env, override_range));
                        result.boundaries.push(Boundary {
                            may_hide_content: true,
                            message: "early return inside template output is not fully analyzed"
                                .into(),
                            range: self.range(r.span(), override_range),
                        });
                    }
                }
                // Side-effect statements may influence output, but unused values
                // and uncalled closures never contribute content.
                Stmt::Macro(m) if is_tail && m.semi_token.is_none() => {
                    result.append(self.template(
                        &syn::ExprMacro {
                            attrs: m.attrs.clone(),
                            mac: m.mac.clone(),
                        },
                        &env,
                        override_range,
                    ));
                }
                // A render call written as a statement in a Markdown slot is
                // not slot output. Keep what it was meant to render under a
                // guard nothing else carries, so the diagnostic can point at
                // the call instead of reporting the content as plainly absent.
                Stmt::Expr(expr, _) => {
                    if let Some((rendered, call)) = self.statement_render(expr, &env) {
                        let guard = Presence {
                            expression: STATEMENT_RENDER.into(),
                            range: call,
                        };
                        result.append(self.expr(rendered, &env, override_range).guarded(&[guard]));
                    }
                }
                Stmt::Macro(_) | Stmt::Item(_) => {}
            }
        }
        if has_early_exit(block) {
            // A labelled break can supply a value other than the tail,
            // including None in place of an otherwise definite block.
            result.mark_conditional();
            result.boundaries.push(Boundary {
                may_hide_content: true,
                message: "early exit inside output changes presence/iteration reachability".into(),
                range: span_range(self.path, block.span()),
            });
        }
        self.local_items.truncate(local_start);
        result
    }
    /// A registered render call on the output context, written as a statement
    /// inside a Markdown slot: the value it was meant to render, and the range
    /// of the call. The Markdown macros keep their own context hygienic, so
    /// such a statement never writes into the enclosing template.
    fn statement_render<'e>(
        &self,
        statement: &'e Expr,
        env: &Env,
    ) -> Option<(&'e Expr, SourceRange)> {
        if self.slots.is_empty() || !matches!(self.target.syntax, TemplateSyntax::Markdown) {
            return None;
        }
        let mut expr = statement;
        loop {
            expr = match expr {
                Expr::Try(inner) => &inner.expr,
                Expr::Await(inner) => &inner.base,
                Expr::Paren(inner) => &inner.expr,
                Expr::Group(inner) => &inner.expr,
                Expr::MethodCall(call) if call.method == "resolve" && call.args.is_empty() => {
                    &call.receiver
                }
                _ => break,
            };
        }
        let whole = self.range(statement.span(), None);
        match expr {
            Expr::MethodCall(call)
                if self.target.methods.contains(&call.method.to_string())
                    && call.args.len() == 1
                    && self.output_arg(&call.args[0], env) =>
            {
                // Point at `.render_md(cx)?`, the part to remove.
                let dot = self.range(call.dot_token.span(), None);
                Some((
                    &call.receiver,
                    SourceRange {
                        line: dot.line,
                        column: dot.column,
                        ..whole
                    },
                ))
            }
            Expr::Call(call) => {
                let Expr::Path(function) = call.func.as_ref() else {
                    return None;
                };
                let mut path = function.path.clone();
                let method = path.segments.pop().map(|s| s.ident.to_string());
                (method.is_some_and(|method| self.target.methods.contains(&method))
                    && self.target.traits.contains(&self.resolver.path(&path))
                    && call.args.len() == 2
                    && self.output_arg(&call.args[1], env))
                .then(|| (&call.args[0], whole))
            }
            _ => None,
        }
    }
    fn loop_value(
        &mut self,
        pat: &Pat,
        iter: &Expr,
        body: &syn::Block,
        env: &Env,
        override_range: Option<&SourceRange>,
    ) -> Value {
        let iterator = self.expr(iter, env, override_range);
        let mut child = env.clone();
        let Some(symbol) = iterator.symbol else {
            return self.boundary(
                iter,
                "iteration source cannot be resolved to a shared collection",
                override_range,
            );
        };
        let element = format!("{symbol}[]");
        bind(
            pat,
            Value {
                symbol: Some(element.clone()),
                deps: BTreeSet::from([element]),
                ..Value::default()
            },
            &mut child,
        );
        let mut output = self.value_block(body, &child, override_range);
        // An empty collection renders no child.
        output.alternative(Value::default());
        output.guarded(&[Presence {
            expression: format!("for {symbol}"),
            range: self.range(iter.span(), override_range),
        }])
    }
    // Receiving a rendered input counts as coverage. This deliberately does
    // not claim to prove what an arbitrary helper does with that input.
    fn helper_inputs(
        &self,
        expr: &Expr,
        inputs: Vec<Value>,
        location: Option<&SourceRange>,
    ) -> Value {
        let mut output = Value::default();
        for mut input in inputs {
            if input.parts.is_empty() {
                if let Some(symbol) = &input.symbol {
                    if !symbol.starts_with("@context") {
                        input.parts = self
                            .part(ContentKey::Value(symbol.clone()), expr, location)
                            .parts;
                    }
                }
            }
            output.append(input.without_markdown_output());
        }
        if output.parts.is_empty() && output.boundaries.is_empty() {
            return self.boundary(
                expr,
                "helper output has no traceable content inputs",
                location,
            );
        }
        output
    }

    fn template(
        &mut self,
        expr: &syn::ExprMacro,
        env: &Env,
        override_range: Option<&SourceRange>,
    ) -> Value {
        if let Some(parsed) = proa_dsl::text::parse_expr(&Expr::Macro(expr.clone())) {
            return match parsed {
                Ok(parsed) => {
                    let mut output = Value::default();
                    for segment in parsed.segments {
                        match segment {
                            proa_dsl::text::Segment::Static(text) => {
                                let mut value =
                                    self.literal(&text, self.range(expr.span(), override_range));
                                value.deps.insert(format!("@literal:{text:?}"));
                                output.append(value);
                            }
                            proa_dsl::text::Segment::Bare { index }
                            | proa_dsl::text::Segment::Formatted { index, .. } => {
                                output.append(self.expr(&parsed.args[index], env, override_range));
                            }
                        }
                    }
                    output.template = true;
                    output
                }
                Err(error) => self.boundary(
                    &Expr::Macro(expr.clone()),
                    error.to_string(),
                    override_range,
                ),
            };
        }
        let path = self.resolver.path(&expr.mac.path);
        if !self.target.templates.contains(&path) {
            return self.boundary(
                &Expr::Macro(expr.clone()),
                format!("macro `{path}` is not a registered output template"),
                override_range,
            );
        }
        let mut output = match self.target.syntax {
            TemplateSyntax::Html => match syn::parse2::<HtmlRoot>(expr.mac.tokens.clone()) {
                Ok(root) => self.html(&root.nodes, env, override_range),
                Err(err) => self.boundary(
                    &Expr::Macro(expr.clone()),
                    format!("HTML template could not be analyzed: {err}"),
                    override_range,
                ),
            },
            TemplateSyntax::Custom(parser) => match parser(expr.mac.tokens.clone()) {
                Ok(nodes) => self.md(&nodes, env, &self.range(expr.span(), override_range), None),
                Err(error) => self.boundary(
                    &Expr::Macro(expr.clone()),
                    format!(
                        "{} template could not be analyzed: {error}",
                        self.target.display_name
                    ),
                    override_range,
                ),
            },
            TemplateSyntax::Markdown => {
                let name = expr
                    .mac
                    .path
                    .segments
                    .last()
                    .map(|segment| segment.ident.to_string())
                    .unwrap_or_default();
                let parsed = parse_template_input(&name, expr.mac.tokens.clone())
                    .and_then(|input| input.parse_nodes().map(|nodes| (input, nodes)));
                match parsed {
                    Ok((input, nodes)) => {
                        let mut env = env.clone();
                        if let Some(binding) = input.argument_binding() {
                            self.local(&binding, &mut env, override_range);
                        }
                        self.md(
                            &nodes,
                            &env,
                            &self.range(input.lit.span(), override_range),
                            Some(&input.lit),
                        )
                    }
                    Err(err) => self.boundary(
                        &Expr::Macro(expr.clone()),
                        format!("Markdown template could not be analyzed: {err}"),
                        override_range,
                    ),
                }
            }
        };
        output.template = true;
        output
    }
    fn html(&mut self, nodes: &[Node], env: &Env, override_range: Option<&SourceRange>) -> Value {
        let mut v = Value::default();
        for node in nodes {
            match node {
                Node::Block(e) => v.append(self.expr(e, env, override_range)),
                Node::Fragment(nodes) => v.append(self.html(nodes, env, override_range)),
                Node::Element(e) => {
                    // Document metadata and stylesheet assets are not body copy.
                    if e.tag_str() == "head"
                        || (e.tag_str() == "link"
                            && e.attrs.iter().any(|attr| {
                                matches!(attr,
                                Attribute::Static { name, value }
                                if name.as_markup_str() == "rel" && value.value() == "stylesheet")
                            }))
                    {
                        continue;
                    }
                    for attr in &e.attrs {
                        if let Attribute::Static { name, value } = attr {
                            if matches!(
                                name.as_markup_str(),
                                "alt"
                                    | "title"
                                    | "value"
                                    | "placeholder"
                                    | "href"
                                    | "src"
                                    | "aria-label"
                                    | "aria-description"
                                    | "aria-valuetext"
                            ) && !value.value().is_empty()
                            {
                                v.append(self.literal(
                                    &value.value(),
                                    self.range(value.span(), override_range),
                                ));
                            }
                        }
                        if let Attribute::Dynamic { name, value } = attr {
                            if matches!(
                                name.as_markup_str(),
                                "alt"
                                    | "title"
                                    | "value"
                                    | "placeholder"
                                    | "href"
                                    | "src"
                                    | "aria-label"
                                    | "aria-description"
                                    | "aria-valuetext"
                            ) {
                                v.append(self.expr(value, env, override_range));
                            }
                        }
                    }
                    v.append(self.html(&e.children, env, override_range));
                }
                Node::Text(t) => {
                    v.append(self.literal(&t.value(), self.range(t.span(), override_range)));
                }
                Node::Doctype(_) | Node::XmlDeclaration(_) => {}
            }
        }
        v
    }
    fn template_range(&self, expr: &TemplateExpr) -> SourceRange {
        match &expr.location {
            ExprLocation::Decoded(_) => span_range(self.path, expr.expr.span()),
            location => self.location_range(location),
        }
    }
    fn location_range(&self, location: &ExprLocation) -> SourceRange {
        let mut location = location.clone();
        for parent in self.slots.iter().rev() {
            let mapped = match &location {
                ExprLocation::Rust(span) => parent.locate(*span),
                ExprLocation::Literal { span, range } => {
                    parent.locate_token_range(*span, range.clone())
                }
                ExprLocation::Decoded(_) => None,
            };
            if let Some(mapped) = mapped {
                location = mapped;
            }
        }
        match &location {
            ExprLocation::Rust(span) => span_range(self.path, *span),
            ExprLocation::Literal { span, range } => {
                let literal = span_range(self.path, *span);
                // Use authored token bytes, not decoded template bytes. This
                // keeps Unicode, cooked escapes and dedent locations truthful.
                let token = span.source_text().unwrap_or_default();
                let point = |offset: usize| {
                    let prefix = token.get(..offset).unwrap_or("");
                    let newline = prefix.chars().filter(|c| *c == '\n').count();
                    if newline == 0 {
                        (literal.line, literal.column + prefix.chars().count())
                    } else {
                        (
                            literal.line + newline,
                            prefix.rsplit('\n').next().unwrap_or("").chars().count() + 1,
                        )
                    }
                };
                if token.is_empty() {
                    return literal;
                }
                let (line, column) = point(range.start);
                let (end_line, end_column) = point(range.end);
                SourceRange {
                    path: self.path.into(),
                    line,
                    column,
                    end_line,
                    end_column,
                }
            }
            // Decoded offsets only exist before a literal is mapped; tooling
            // always sees mapped locations, so fall back to the active slot.
            ExprLocation::Decoded(_) => self.slots.last().map_or_else(
                || span_range(self.path, Span::call_site()),
                |slot| self.template_range(slot),
            ),
        }
    }
    fn md(
        &mut self,
        nodes: &[TplNode],
        env: &Env,
        fallback: &SourceRange,
        literal: Option<&syn::LitStr>,
    ) -> Value {
        const SLOT_SENTINEL: char = '\u{E000}';
        let mut combined = String::new();
        for node in nodes {
            match node {
                TplNode::Text(text) => combined.push_str(text),
                TplNode::Expr(_) => combined.push(SLOT_SENTINEL),
            }
        }
        let mut result = self.markdown_text(&combined, fallback.clone());
        let block = literal.is_some_and(proa_dsl::md::is_multiline_raw_literal);
        if block {
            result.markdown.block = Some(MarkdownBlock {
                range: fallback.clone(),
                conditional: false,
            });
        }
        // Share the macro's classification of headings, link labels, etc.
        let mut contexts = block.then(|| proa_dsl::md::slot_contexts(nodes).into_iter());
        for node in nodes {
            if let TplNode::Expr(e) = node {
                let range = self.template_range(e);
                self.slots.push(e.clone());
                let mut child = self.expr(&e.expr, env, Some(&range));
                self.slots.pop();
                // The outer Rust AST sees the macro literal, not attributes
                // attached to Rust bindings parsed from inside its slots.
                let mut cfg = Cfg(false);
                syn::visit::Visit::visit_expr(&mut cfg, &e.expr);
                if cfg.0 {
                    child.mark_conditional();
                }
                let inline = literal.is_some()
                    && contexts.as_mut().is_none_or(|slots| {
                        slots.next().expect("one context per expression").inline
                    });
                if inline {
                    child.take_inline_slots(&range, &mut result.markdown.inline_children);
                }
                result.append(child);
            }
        }
        // The template's own mode is fixed by its literal. A loop or
        // conditional in its body only affects what goes inside.
        result.markdown.branches = Branches::Single;
        result.markdown.in_option = false;
        result.markdown.receivers.clear();
        result
    }
    fn marker(&mut self, mac: &syn::Macro, env: &Env, guards: &[Presence]) {
        let range = span_range(self.path, mac.span());
        let marker = match syn::parse2::<OmitContent>(mac.tokens.clone()) {
            Ok(m) => m,
            Err(err) => {
                self.omissions.push(Omission {
                    selector: OmissionKey::Unknown(err.to_string()),
                    from: None,
                    range,
                    presence: guards.into(),
                });
                return;
            }
        };
        let selector = match marker.selector {
            OmitSelector::Value(e) => {
                let value = self.expr(&e, env, None);
                if !value.boundaries.is_empty() {
                    OmissionKey::Unknown(format!("unresolved omitted value `{}`", syntax(&e)))
                } else if value
                    .parts
                    .iter()
                    .any(|p| matches!(p.key, ContentKey::Child { .. }))
                {
                    OmissionKey::Contributions(value.parts.iter().map(|p| p.key.clone()).collect())
                } else {
                    OmissionKey::Values(value.deps)
                }
            }
            OmitSelector::Child(ty) => {
                if let syn::Type::Path(path) = &ty {
                    let generic_arguments = path.path.segments.iter().any(|segment| match &segment
                        .arguments
                    {
                        syn::PathArguments::AngleBracketed(args) => args
                            .args
                            .iter()
                            .any(|arg| !matches!(arg, syn::GenericArgument::Lifetime(_))),
                        syn::PathArguments::Parenthesized(_) => true,
                        syn::PathArguments::None => false,
                    });
                    if generic_arguments {
                        OmissionKey::Unknown("the child's concrete generic instantiation cannot be resolved; omit an existing child local".into())
                    } else {
                        self.resolver
                        .known_type(&path.path)
                        .map(|ty| {
                            if self.resolver.generic_children.contains(&ty) {
                                OmissionKey::Unknown("the child's concrete generic instantiation cannot be resolved; omit an existing child local".into())
                            } else { OmissionKey::Child(ty) }
                        })
                        .unwrap_or_else(|| {
                            OmissionKey::Unknown(format!("unresolved child `{}`", syntax(&ty)))
                        })
                    }
                } else {
                    OmissionKey::Unknown(format!("unresolved child type `{}`", syntax(&ty)))
                }
            }
            OmitSelector::Literal(r) => OmissionKey::Literal(r.value()),
        };
        self.omissions.push(Omission {
            selector,
            from: marker.from.map(|s| s.value()),
            range,
            presence: guards.into(),
        });
    }
    // An opaque macro can expand to an early return. Don't infer that
    // every successful path reaches a block that follows such a macro.
    fn macro_may_exit(&self, mac: &syn::Macro) -> bool {
        if !matches!(self.target.syntax, TemplateSyntax::Markdown)
            || self
                .target
                .templates
                .contains(&self.resolver.path(&mac.path))
        {
            return false;
        }
        // Standard formatting and assertion macros evaluate caller
        // expressions. Those may themselves return or invoke an opaque macro.
        if mac.path.is_ident("vec") {
            // Array syntax covers both a list and a repeated element.
            let tokens = &mac.tokens;
            return syn::parse2::<Expr>(quote::quote!([#tokens]))
                .map_or(true, |array| self.markdown_exits(&array).may_exit());
        }
        if mac.path.is_ident("matches") {
            let arguments = |input: syn::parse::ParseStream<'_>| -> syn::Result<bool> {
                let value = input.parse::<Expr>()?;
                input.parse::<syn::Token![,]>()?;
                Pat::parse_multi_with_leading_vert(input)?;
                let mut exits = self.markdown_exits(&value).may_exit();
                if input.peek(syn::Token![if]) {
                    input.parse::<syn::Token![if]>()?;
                    exits |= self.markdown_exits(&input.parse::<Expr>()?).may_exit();
                }
                input.parse::<Option<syn::Token![,]>>()?;
                Ok(exits)
            };
            return mac.parse_body_with(arguments).unwrap_or(true);
        }
        if mac.path.get_ident().is_some_and(|name| {
            matches!(
                name.to_string().as_str(),
                "assert"
                    | "assert_eq"
                    | "assert_ne"
                    | "debug_assert"
                    | "debug_assert_eq"
                    | "debug_assert_ne"
                    | "format"
                    | "println"
                    | "eprintln"
            )
        }) {
            let args = syn::punctuated::Punctuated::<Expr, syn::Token![,]>::parse_terminated;
            if let Ok(args) = mac.parse_body_with(args) {
                return args.iter().any(|arg| self.markdown_exits(arg).may_exit());
            }
        }
        true
    }
    fn statements(&mut self, block: &syn::Block, env: &Env, guards: &[Presence]) -> Value {
        let local_start = self.enter_block(block);
        let mut env = env.clone();
        let mut result = Value::default();
        for stmt in &block.stmts {
            match stmt {
                Stmt::Local(local) => {
                    if let Some(init) = &local.init {
                        result.append(self.sinks(&init.expr, &mut env, guards));
                        if let Some((_, diverge)) = &init.diverge {
                            if matches!(self.target.syntax, TemplateSyntax::Markdown) {
                                // A let-else can return an inline fallback. Inspect the
                                // diverging path without changing coverage bindings.
                                let mut fallback =
                                    self.clone().sinks(diverge, &mut env.clone(), guards);
                                fallback.alternative(Value::default());
                                result.append(Value {
                                    markdown: fallback.markdown,
                                    ..Value::default()
                                });
                            }
                        }
                    }
                    self.local(local, &mut env, None);
                }
                Stmt::Macro(m) if self.resolver.path(&m.mac.path) == "proa_macros::omit" => {
                    self.marker(&m.mac, &env, guards)
                }
                Stmt::Expr(e, _) => result.append(self.sinks(e, &mut env, guards)),
                Stmt::Item(_) => {}
                Stmt::Macro(m) => {
                    if !result.markdown.always_block() {
                        result.markdown.exits_inline |= self.macro_may_exit(&m.mac);
                    }
                    result.boundaries.push(Boundary {
                        may_hide_content: true,
                        message: format!(
                            "statement macro `{}` may affect rendered output",
                            syntax(&m.mac.path)
                        ),
                        range: span_range(self.path, m.span()),
                    });
                }
            }
        }
        self.local_items.truncate(local_start);
        result
    }
    fn record_bindings(&mut self, env: &Env, expr: &Expr) {
        self.sink_range
            .get_or_insert_with(|| span_range(self.path, expr.span()));
        let current: BTreeMap<_, _> = env
            .iter()
            .filter(|(name, _)| name.as_str() != "self" && *name != &self.context)
            .map(|(name, value)| {
                (
                    name.clone(),
                    value
                        .parts
                        .iter()
                        .map(|p| p.key.clone())
                        .collect::<Vec<_>>(),
                )
            })
            .collect();
        if self.bindings_initialized {
            self.bindings
                .retain(|name, keys| current.get(name) == Some(keys));
        } else {
            self.bindings = current;
            self.bindings_initialized = true;
        }
    }
    fn output_arg(&self, expr: &Expr, env: &Env) -> bool {
        match expr {
            Expr::Paren(p) => self.output_arg(&p.expr, env),
            Expr::Group(g) => self.output_arg(&g.expr, env),
            Expr::Reference(r) => self.output_arg(&r.expr, env),
            Expr::Unary(u) if matches!(u.op, syn::UnOp::Deref(_)) => self.output_arg(&u.expr, env),
            _ => bare(expr).is_some_and(|name| {
                env.get(&name).and_then(|v| v.symbol.as_deref()) == Some("@context")
            }),
        }
    }
    fn callback_arg(&self, expr: &Expr, env: &Env) -> bool {
        match expr {
            Expr::Reference(reference) => self.callback_arg(&reference.expr, env),
            Expr::Paren(paren) => self.callback_arg(&paren.expr, env),
            Expr::Group(group) => self.callback_arg(&group.expr, env),
            Expr::Closure(_) | Expr::Async(_) => true,
            Expr::Path(_) => bare(expr)
                .and_then(|name| env.get(&name))
                .is_some_and(|value| value.callback),
            _ => false,
        }
    }
    fn metadata_receiver(&self, expr: &Expr, env: &Env) -> bool {
        match expr {
            Expr::Paren(p) => self.metadata_receiver(&p.expr, env),
            Expr::Reference(r) => self.metadata_receiver(&r.expr, env),
            Expr::Path(_) => bare(expr)
                .and_then(|name| env.get(&name))
                .is_some_and(|value| value.metadata),
            Expr::MethodCall(m) if m.args.is_empty() => {
                let name = m.method.to_string();
                (self.proa_context
                    && self.output_arg(&m.receiver, env)
                    && matches!(
                        name.as_str(),
                        "request"
                            | "request_mut"
                            | "response"
                            | "response_mut"
                            | "head"
                            | "head_mut"
                            | "cache_trace"
                            | "cache_trace_mut"
                            | "telemetry"
                            | "telemetry_mut"
                            | "locals"
                            | "locals_mut"
                    ))
                    || (self.metadata_receiver(&m.receiver, env)
                        && matches!(
                            name.as_str(),
                            "headers"
                                | "headers_mut"
                                | "locals"
                                | "locals_mut"
                                | "clone"
                                | "as_ref"
                                | "as_deref"
                        ))
            }
            _ => false,
        }
    }
    fn context_preparation(&self, method: &syn::ExprMethodCall, env: &Env) -> bool {
        self.proa_context
            && self.output_arg(&method.receiver, env)
            && matches!(
                method.method.to_string().as_str(),
                "loader"
                    | "url"
                    | "render_mode"
                    | "set_render_mode"
                    | "with_render_mode"
                    | "request"
                    | "request_mut"
                    | "set_request"
                    | "with_request"
                    | "response"
                    | "response_mut"
                    | "set_response"
                    | "with_response"
                    | "head"
                    | "head_mut"
                    | "set_head"
                    | "with_head"
                    | "cache_trace"
                    | "cache_trace_mut"
                    | "set_cache_trace"
                    | "with_cache_trace"
                    | "telemetry"
                    | "telemetry_mut"
                    | "set_telemetry"
                    | "with_telemetry"
                    | "locals"
                    | "locals_mut"
                    | "set_locals"
                    | "with_locals"
                    | "csp_nonce"
                    | "set_csp_nonce"
                    | "with_csp_nonce"
                    | "request_location"
                    | "set_loader_dyn"
                    | "with_loader_dyn"
                    | "load_bytes"
                    | "load_bytes_request"
                    | "load_json"
                    | "load_json_with"
                    | "load_json_request"
                    | "load_typed"
                    | "load_typed_request"
                    | "md_set_inline"
                    | "md_blank_line"
                    | "md_block_boundary"
                    | "md_line_boundary"
                    | "md_hr"
            )
    }
    fn sinks(&mut self, expr: &Expr, env: &mut Env, guards: &[Presence]) -> Value {
        match expr {
            Expr::MethodCall(m)
                if self.target.methods.contains(&m.method.to_string())
                    && m.args.len() == 1
                    && self.output_arg(&m.args[0], env) =>
            {
                self.record_bindings(env, &m.receiver);
                let mut output = self.expr(&m.receiver, env, None).guarded(guards);
                output.markdown.method_call =
                    !output.markdown.receivers.is_empty() && !output.template;
                output
            }
            Expr::MethodCall(method)
                if self.target.methods.contains(&method.method.to_string())
                    && method.args.len() == 1 =>
            {
                self.boundary(
                    expr,
                    "render call's output context provenance could not be resolved",
                    None,
                )
            }
            Expr::Call(c) => {
                if let Expr::Path(p) = c.func.as_ref() {
                    if self
                        .target
                        .future_sinks
                        .contains(&self.resolver.path(&p.path))
                        && c.args.len() == 1
                    {
                        if let Expr::Async(future) = &c.args[0] {
                            return self.statements(&future.block, env, guards);
                        }
                        return self.boundary(expr,"render outcome's future is opaque; expose its render path or name the content",None);
                    }
                    let mut path = p.path.clone();
                    let method = path.segments.pop().map(|s| s.ident.to_string());
                    let trait_name = self.resolver.path(&path);
                    if method.is_some_and(|m| self.target.methods.contains(&m))
                        && self.target.traits.contains(&trait_name)
                        && c.args.len() == 2
                        && self.output_arg(&c.args[1], env)
                    {
                        self.record_bindings(env, &c.args[0]);
                        return self.expr(&c.args[0], env, None).guarded(guards);
                    }
                }
                if c.args.iter().any(|a| self.output_arg(a, env)) {
                    return self.boundary(
                        expr,
                        "a helper receives the output context; its writes are not analyzed",
                        None,
                    );
                }
                if !matches!(c.func.as_ref(), Expr::Path(_))
                    || bare(&c.func).is_some_and(|name| env.contains_key(&name))
                {
                    return self.boundary(
                        expr,
                        "a dynamic callable may write through captured context; its invocation is not analyzed",
                        None,
                    );
                }
                if c.args.iter().any(|a| self.callback_arg(a, env)) {
                    return self.boundary(
                        expr,
                        "helper receives a future or closure whose output reachability is unknown",
                        None,
                    );
                }
                let mut v = Value::default();
                for arg in &c.args {
                    v.append(self.sinks(arg, env, guards));
                }
                v
            }
            Expr::Try(t) => self.sinks(&t.expr, env, guards),
            Expr::Await(a) => self.sinks(&a.base, env, guards),
            Expr::Paren(p) => self.sinks(&p.expr, env, guards),
            Expr::Group(g) => self.sinks(&g.expr, env, guards),
            Expr::Reference(reference) => self.sinks(&reference.expr, env, guards),
            Expr::Block(b) => {
                let mut output = self.statements(&b.block, env, guards);
                if let Some(label) = &b.label {
                    output.markdown.breaks.remove(&label.name.ident.to_string());
                }
                output
            }
            Expr::If(i) => {
                let mut yes = guards.to_vec();
                yes.push(self.predicate(&i.cond, env, false, None));
                let mut branch_env = env.clone();
                if let Expr::Let(binding) = i.cond.as_ref() {
                    self.bind_condition(binding, env, &mut branch_env, None);
                }
                let v = self.statements(&i.then_branch, &branch_env, &yes);
                let other = i.else_branch.as_ref().map(|(_, other)| {
                    let mut no = guards.to_vec();
                    no.push(self.predicate(&i.cond, env, true, None));
                    self.sinks(other, env, &no)
                });
                self.if_output(&i.cond, v, other)
            }
            Expr::ForLoop(f) => {
                let iterator = self.expr(&f.expr, env, None);
                if let Some(symbol) = iterator.symbol {
                    let mut child = env.clone();
                    let element = format!("{symbol}[]");
                    bind(
                        &f.pat,
                        Value {
                            symbol: Some(element.clone()),
                            deps: BTreeSet::from([element]),
                            ..Value::default()
                        },
                        &mut child,
                    );
                    let mut presence = guards.to_vec();
                    presence.push(Presence {
                        expression: format!("for {symbol}"),
                        range: span_range(self.path, f.expr.span()),
                    });
                    let mut output = self.statements(&f.body, &child, &presence);
                    if let Some(label) = &f.label {
                        output.markdown.breaks.remove(&label.name.ident.to_string());
                    }
                    if let Some(block) = &mut output.markdown.block {
                        block.conditional = true;
                    }
                    output
                } else {
                    self.boundary(
                        expr,
                        "imperative render loop has unresolved element provenance",
                        None,
                    )
                }
            }
            Expr::Return(r) => {
                let mut v = r
                    .expr
                    .as_ref()
                    .map(|e| self.sinks(e, env, guards))
                    .unwrap_or_default();
                v.markdown.exits_inline |= !returns_error(r) && !v.markdown.always_block();
                v.boundaries.push(Boundary {
                    may_hide_content: true,
                    message:
                        "early return changes output reachability; coverage is not established"
                            .into(),
                    range: span_range(self.path, r.span()),
                });
                v
            }
            Expr::Break(_) | Expr::Continue(_) => {
                self.boundary(expr, "loop exit changes rendered element coverage", None)
            }
            Expr::Binary(binary)
                if matches!(
                    binary.op,
                    syn::BinOp::AddAssign(_)
                        | syn::BinOp::SubAssign(_)
                        | syn::BinOp::MulAssign(_)
                        | syn::BinOp::DivAssign(_)
                        | syn::BinOp::RemAssign(_)
                        | syn::BinOp::BitXorAssign(_)
                        | syn::BinOp::BitAndAssign(_)
                        | syn::BinOp::BitOrAssign(_)
                        | syn::BinOp::ShlAssign(_)
                        | syn::BinOp::ShrAssign(_)
                ) =>
            {
                if let Some(name) = bare(&binary.left) {
                    env.insert(
                        name,
                        self.boundary(expr, "compound assignment changes local provenance", None),
                    );
                }
                self.boundary(expr, "compound assignment changes input provenance", None)
            }
            Expr::Assign(a) => {
                if let Some(name) = bare(&a.left) {
                    env.insert(
                        name,
                        self.boundary(
                            &a.right,
                            "assigned local requires control-flow analysis",
                            None,
                        ),
                    );
                } else {
                    return self.boundary(
                        expr,
                        "assignment may change shared input provenance",
                        None,
                    );
                }
                Value {
                    markdown: self.markdown_exits(&a.right),
                    ..Value::default()
                }
            }
            Expr::Macro(m) if self.resolver.path(&m.mac.path) == "proa_macros::omit" => {
                self.marker(&m.mac, env, guards);
                Value::default()
            }
            Expr::MethodCall(m)
                if self.proa_context
                    && self.output_arg(&m.receiver, env)
                    && m.method == "write_md_inline_code"
                    && m.args.len() == 1 =>
            {
                self.expr(&m.args[0], env, None).guarded(guards)
            }
            Expr::MethodCall(m)
                if self.proa_context
                    && self.output_arg(&m.receiver, env)
                    && m.method == "md_heading_with"
                    && m.args.len() == 2 =>
            {
                let mut value = self.sinks(&m.args[0], env, guards);
                if let Expr::Closure(callback) = &m.args[1] {
                    if callback.inputs.len() == 1 {
                        let mut inner = env.clone();
                        bind(
                            &callback.inputs[0],
                            Value {
                                symbol: Some("@context".into()),
                                ..Value::default()
                            },
                            &mut inner,
                        );
                        value.append(self.sinks(&callback.body, &mut inner, guards));
                        return value;
                    }
                }
                value.append(self.boundary(
                    expr,
                    "Markdown heading callback cannot be resolved",
                    None,
                ));
                value
            }
            Expr::MethodCall(m) => {
                // Context/loader usage is preparation, not an obligation.
                // This applies only to proven WebContext APIs and metadata
                // handles, never arbitrary methods with familiar spellings.
                if (self.context_preparation(m, env) || self.metadata_receiver(&m.receiver, env))
                    && !m.args.iter().any(|arg| self.output_arg(arg, env))
                {
                    let mut value = self.sinks(&m.receiver, env, guards);
                    for arg in &m.args {
                        if self.callback_arg(arg, env) {
                            value.append(self.boundary(arg,
                                "preparation receives a callback whose output reachability is unknown", None));
                        } else {
                            value.append(self.sinks(arg, env, guards));
                        }
                    }
                    return value;
                }
                if matches!(
                    m.method.to_string().as_str(),
                    "push"
                        | "pop"
                        | "insert"
                        | "remove"
                        | "clear"
                        | "set"
                        | "update"
                        | "extend"
                        | "retain"
                        | "sort"
                        | "reverse"
                ) {
                    if let Some(name) = bare(&m.receiver) {
                        env.insert(
                            name,
                            self.boundary(expr, "mutation changes local provenance", None),
                        );
                    }
                    return self.boundary(
                        expr,
                        "mutation of render inputs is outside the supported analysis",
                        None,
                    );
                }
                if self.output_arg(&m.receiver, env)
                    || m.args.iter().any(|a| self.output_arg(a, env))
                {
                    self.boundary(expr,"direct context writes or unregistered output methods are outside input analysis",None)
                } else {
                    let mut value = self.sinks(&m.receiver, env, guards);
                    for arg in &m.args {
                        if self.callback_arg(arg, env) {
                            value.append(self.boundary(
                                arg,
                                "method receives a callback whose output reachability is unknown",
                                None,
                            ));
                        } else {
                            value.append(self.sinks(arg, env, guards));
                        }
                    }
                    value
                }
            }
            Expr::Match(_) | Expr::While(_) | Expr::Loop(_) | Expr::Unsafe(_) => self.boundary(
                expr,
                "render control flow is outside the supported subset",
                None,
            ),
            _ => Value {
                markdown: self.markdown_exits(expr),
                ..Value::default()
            },
        }
    }
}
// Assignment does not need to be rebuilt merely to record its RHS boundary.
fn expr_from_assign(assign: &syn::ExprAssign) -> &Expr {
    &assign.right
}

pub(super) fn summarize(
    path: &Path,
    source: &str,
    item: &ItemImpl,
    method: &ImplItemFn,
    component: &str,
    target: &TargetDescriptor,
    resolver: &Resolver,
    skip: bool,
) -> (ViewSummary, MarkdownScopes) {
    let context_input = method
        .sig
        .inputs
        .iter()
        .filter_map(|a| match a {
            syn::FnArg::Typed(t) => match t.pat.as_ref() {
                Pat::Ident(i) => Some((i.ident.to_string(), t.ty.as_ref())),
                _ => None,
            },
            _ => None,
        })
        .next_back();
    let proa_context = context_input.as_ref().is_some_and(|(_, ty)| {
        let mut ty = *ty;
        while let syn::Type::Reference(reference) = ty {
            ty = &reference.elem;
        }
        matches!(ty, syn::Type::Path(path) if path.qself.is_none()
            && resolver.path(&path.path) == "proa_core::WebContext")
    });
    let context = context_input
        .map(|(name, _)| name)
        .unwrap_or_else(|| "cx".into());
    let mut self_type = item.self_ty.as_ref();
    while let syn::Type::Reference(reference) = self_type {
        self_type = &reference.elem;
    }
    let optional_inputs = if let syn::Type::Path(ty) = self_type {
        resolver
            .known_type(&ty.path)
            .and_then(|name| resolver.optional_fields.get(&name))
            .into_iter()
            .flatten()
            .map(|field| format!("self.{field}"))
            .collect()
    } else {
        BTreeSet::new()
    };
    let mut analyzer = Analyzer {
        path,
        target,
        resolver,
        context,
        proa_context,
        optional_inputs,
        omissions: Vec::new(),
        bindings: BTreeMap::new(),
        bindings_initialized: false,
        sink_range: None,
        slots: Vec::new(),
        local_items: Vec::new(),
    };
    let mut env = Env::new();
    env.insert(
        "self".into(),
        Value {
            symbol: Some("self".into()),
            deps: BTreeSet::from(["self".into()]),
            ..Value::default()
        },
    );
    env.insert(
        analyzer.context.clone(),
        Value {
            symbol: Some("@context".into()),
            ..Value::default()
        },
    );
    let output = analyzer.statements(&method.block, &env, &[]);
    let mut entry = span_range(path, method.block.brace_token.span.open());
    entry.column += 1;
    entry.end_column = entry.column;
    entry.end_line = entry.line;
    // Self values seen anywhere (including unused definitions) can supply
    // syntactically valid omission spellings for this same component type.
    let mut self_keys = output
        .parts
        .iter()
        .map(|c| c.key.clone())
        .collect::<Vec<_>>();
    for keys in analyzer.bindings.values() {
        self_keys.extend(keys.clone());
    }
    let mut ty = item.self_ty.as_ref();
    if let syn::Type::Reference(r) = ty {
        ty = &r.elem;
    }
    if let syn::Type::Path(path) = ty {
        if let Some(name) = resolver.known_type(&path.path) {
            if let Some(fields) = resolver.fields.get(&name) {
                self_keys.extend(
                    fields
                        .iter()
                        .map(|field| ContentKey::Value(format!("self.{field}"))),
                );
            }
        }
    }
    analyzer.bindings.insert("self".into(), self_keys);
    let _ = item;
    let summary = ViewSummary {
        component: component.into(),
        target: target.name.clone(),
        target_label: target.display_name.clone(),
        source: source.into(),
        entry,
        output: analyzer.sink_range,
        contributions: output.parts,
        boundaries: output.boundaries,
        omissions: analyzer.omissions,
        skip,
        bindings: analyzer.bindings,
        child_selectors: resolver.child_selectors.clone(),
    };
    (summary, output.markdown)
}
