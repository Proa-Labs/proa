// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

//! The consolidation core: template validation, compile-time escaping,
//! static rendering, and the static/dynamic chunking walk shared by the
//! `html!` / `html_sync!` proc macros and downstream runtime-template
//! compilers.
//!
//! This module analyzes the HTML AST and consolidates static portions into
//! pre-escaped byte runs, emitting a linear event sequence through the
//! [`sink::ConsolidationSink`] seam. It lives in `proa_dsl` (a plain
//! library crate) rather than `proa_macros` because proc-macro crates
//! cannot export types. The macro's `TokenStream` emitter and any downstream
//! program emitter can consume this one core, so escaping, a11y/security
//! validation, and chunking decisions are made exactly once.
//!
//! Layout:
//! - this module: the validation pass and the static rendering/escaping
//!   helpers,
//! - [`walk`]: the shared consolidation walk,
//! - [`sink`]: the emitter seam ([`sink::ConsolidationSink`]).
//!
//! Emitters implement [`sink::ConsolidationSink`]: the `TokenStream`
//! emitter stays in `proa_macros::static_consolidation::emit_tokens`;
//! downstream compilers may implement their own data-oriented emitters.

use crate::parse::{Attribute, Element, HtmlRoot, MarkupName, Node};
use proc_macro2::TokenStream;
use quote::quote;
use std::{cell::Cell, fmt::Write as _};
use syn::spanned::Spanned;
use syn::Expr;

pub mod accessibility;
pub mod sink;
pub mod walk;

const PROA_DOCTYPE_MARKER: &str = "<!-- Rendered with Proa -->";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MarkupDialect {
    Html,
    Xml,
}

impl MarkupDialect {
    fn emitted_tag(self, el: &Element) -> String {
        let tag = el.tag_str();
        match self {
            MarkupDialect::Html => tag.to_lowercase(),
            MarkupDialect::Xml => tag,
        }
    }

    fn bool_attr_bytes(self, attr_name: &str) -> String {
        match self {
            MarkupDialect::Html => format!(" {attr_name}"),
            MarkupDialect::Xml => format!(" {attr_name}=\"\""),
        }
    }

    fn attr_name(self, name: &MarkupName) -> String {
        match self {
            MarkupDialect::Html => name.to_string().replace('_', "-"),
            MarkupDialect::Xml => name.as_markup_str().to_owned(),
        }
    }

    pub fn runtime_escape_tokens(self) -> TokenStream {
        let proa_core = crate::paths::runtime("proa_core");
        match self {
            MarkupDialect::Html => quote! {},
            MarkupDialect::Xml => quote! {
                let __proa_prev_escape_dialect =
                    cx.__proa_enter_escape_dialect(#proa_core::shared::escape::EscapeDialect::Xml);
            },
        }
    }

    pub fn runtime_restore_tokens(self) -> TokenStream {
        match self {
            MarkupDialect::Html => quote! {},
            MarkupDialect::Xml => quote! {
                cx.__proa_restore_escape_dialect(__proa_prev_escape_dialect);
            },
        }
    }
}

// ---------------------------------------------------------------------------
// Compile-time warnings via #[deprecated]
// ---------------------------------------------------------------------------

/// A validation warning, carried as structured data so both consumers can
/// materialize it their own way: the macro path lowers each warning to a
/// `#[deprecated(note = "...")]` no-op macro call (via [`Warning::into_tokens`]),
/// while a runtime-template compiler can map it into a serializable diagnostic.
#[derive(Debug, Clone)]
pub struct Warning {
    /// Span of the offending template node (line/column available via
    /// proc-macro2's `span-locations`, which this crate enables).
    pub span: proc_macro2::Span,
    /// Short stable title, e.g. `"a11y: img missing alt attribute"`.
    pub title: String,
    /// Full human-readable message.
    pub message: String,
}

/// Build a structured [`Warning`]. Kept under the historical name so the
/// validator call sites read unchanged; token materialization happens at
/// the [`validate_security`] boundary.
fn emit_warning(span: proc_macro2::Span, title: &str, message: &str) -> Warning {
    Warning {
        span,
        title: title.to_string(),
        message: message.to_string(),
    }
}

impl Warning {
    /// Generate a `#[deprecated(note = "message")]` no-op macro call at the
    /// warning's span. This triggers rustc's `deprecated` lint, which displays
    /// the message with proper file/line/column info without emitting a bogus
    /// `help: use let _ = ...` quick-fix inside HTML templates.
    ///
    /// Respect the caller’s [lint levels](https://doc.rust-lang.org/rustc/lints/levels.html).
    /// Forcing `warn(deprecated)` here duplicates the source excerpt and
    /// conflicts with `forbid(deprecated)`. Test targets omit the helper so
    /// warning-denied tests can exercise templates with known issues.
    ///
    /// TODO: Replace with `Diagnostic::span_warning()` once `proc_macro_diagnostic`
    /// stabilizes on stable Rust. Tracking issue:
    /// <https://github.com/rust-lang/rust/issues/54140>
    pub fn into_tokens(&self) -> TokenStream {
        // A block-local macro gives rustc a short, stable name even inside
        // generic impls. No generated path, user text or counter appears in it.
        let msg = &self.message;
        quote::quote_spanned! {self.span=>
            #[cfg(not(test))]
            {
                #[deprecated(note = #msg)]
                macro_rules! proa_warning { () => {} }
                proa_warning!();
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Diagnostic formatting
// ---------------------------------------------------------------------------

/// Rust renders warnings as the note on a deprecated helper. Give the fix
/// its own line so it stays visible after rustc's longer warning prefix.
fn warning_message(title: &str, help: &str, spec: &str) -> String {
    format!("{title}\nhelp: {help} ({spec})")
}

/// Template errors use the compact `compile_error!` header.
fn diagnostic(title: &str, _note: &str, help: &str, spec: &str) -> String {
    format!("{title}. {help} ({spec})")
}

/// Fit the preview and ellipsis into 60 bytes without splitting a character.
fn expression_preview(mut text: String) -> String {
    if text.len() > 60 {
        text.truncate(text.floor_char_boundary(57));
        text.push_str("...");
    }
    text
}

/// Shorthand for diagnostics without a help section.
fn diagnostic_note(title: &str, note: &str, spec: &str) -> String {
    format!("{title}. {note} ({spec})")
}

// ---------------------------------------------------------------------------
// OWASP security validation (runs at compile time during macro expansion)
// ---------------------------------------------------------------------------

/// URL-bearing attribute names that should be checked for dangerous schemes.
/// Kept in sync with `AttrKey::is_url_attr()` in proa_core — see CVE review
/// Gap A for the full set and the Angular CVE-2026-32635 precedent.
pub fn is_url_attr_name(name: &str) -> bool {
    const URL_ATTR_NAMES: &[&str] = &[
        "href",
        "src",
        "action",
        "formaction",
        "poster",
        "ping",
        "cite",
        "data",
        "background",
        "longdesc",
        "manifest",
        // SVG `xlink:href` is a single-URL attribute and a known
        // `javascript:` vector. Both spellings: `:` as
        // authored, and `-` after the macro's `_`->`-` normalization of
        // `xlink_href`. `srcset` is intentionally excluded: its
        // comma-separated `url descriptor, ...` grammar is not a single URL
        // and would defeat the whole-string scheme check.
        "xlink:href",
        "xlink-href",
    ];

    URL_ATTR_NAMES
        .iter()
        .any(|candidate| name.eq_ignore_ascii_case(candidate))
}

/// True if rendering `node` emits a runtime render call for a dynamic `{expr}`
/// value, as opposed to purely compile-time-static text. Drives the decision
/// to switch content mode for `<script>` / `<style>` children.
fn node_has_dynamic_content(node: &Node) -> bool {
    match node {
        Node::Block(_) => true,
        Node::Fragment(children) => children.iter().any(node_has_dynamic_content),
        Node::Element(el) => el.children.iter().any(node_has_dynamic_content),
        Node::Text(_) | Node::Doctype(_) | Node::XmlDeclaration(_) => false,
    }
}

/// True for HTML event-handler attribute names (`onclick`, `onerror`,
/// `onmouseover`, `onload`, ...). These are JavaScript execution contexts: a
/// value interpolated into one runs as script, so attribute-value escaping
/// cannot make a dynamic value safe. The match is `on` followed by one or more
/// ASCII letters, which covers the standard handler set without flagging
/// unrelated names (no standard HTML attribute starts with `on` except event
/// handlers, and `data-on*` / `aria-*` do not start with `on`).
pub fn is_event_handler_attr_name(name: &str) -> bool {
    let bytes = name.as_bytes();
    bytes.len() > 2
        && bytes[0].eq_ignore_ascii_case(&b'o')
        && bytes[1].eq_ignore_ascii_case(&b'n')
        && bytes[2..].iter().all(u8::is_ascii_alphabetic)
}

/// Canonical static/runtime URL policy. The source-compatible alias keeps
/// existing macro consumers on the single implementation owned by
/// `proa_core`.
pub use proa_html_policy::has_dangerous_url_scheme as is_dangerous_url_value;

/// Walk the AST and collect compile-time security errors/warnings.
///
/// Two classes of check:
///
/// 1. **Hard error — dangerous URL schemes** (`javascript:`, `vbscript:`, and
///    executable `data:` MIME types)
///    in static `href`/`src`/`action`/`formaction` attributes. The `javascript:`
///    pseudo-scheme allows arbitrary script execution on navigation; blocking it
///    at compile time eliminates an entire class of reflected XSS.
///    Reference: OWASP XSS Prevention Cheat Sheet, Rule #7 — "Avoid JavaScript URLs"
///    <https://cheatsheetseries.owasp.org/cheatsheets/Cross_Site_Scripting_Prevention_Cheat_Sheet.html>
///
/// 2. **Cargo warning — dynamic `{expr}` inside `<script>` or `<style>`**.
///    HTML-context escaping (`&`, `<`, `>`) does not prevent injection within
///    JavaScript or CSS. OWASP defines these as separate encoding contexts
///    (Rule #3: JavaScript, Rule #4: CSS) that require their own encoders.
///    Proa is an HTML template engine, not a JS/CSS encoder, so we warn and
///    recommend `data-*` attributes + JSON serialization instead.
///    Reference: OWASP XSS Prevention Cheat Sheet, Rules #3 & #4
///    <https://cheatsheetseries.owasp.org/cheatsheets/Cross_Site_Scripting_Prevention_Cheat_Sheet.html>
///
/// Ancestor context threaded through the validation walk.
struct AncestorCtx<'a> {
    /// Stack of ancestor tag names (outermost first).
    stack: &'a [String],
    /// Whether we're inside a `<script>` or `<style>` element.
    in_script_or_style: bool,
    /// Whether we're inside a raw-text element (`<xmp>`, `<noscript>`,
    /// `<noframes>`). These do not decode character references, so an
    /// HTML-escaped value is displayed with its entities. See CVE review Gap B.
    in_raw_text_element: bool,
    /// Whether we're inside an SVG/MathML/foreignObject subtree.
    /// HTML re-parses content in foreign-content mode, so namespace
    /// confusion can turn HTML-escaped content into executable markup
    /// (the DOMPurify bypass series; CVE review Gap E).
    in_foreign_content: bool,
}

impl<'a> AncestorCtx<'a> {
    fn root() -> Self {
        Self {
            stack: &[],
            in_script_or_style: false,
            in_raw_text_element: false,
            in_foreign_content: false,
        }
    }

    /// The immediate parent tag, if any.
    fn parent(&self) -> Option<&str> {
        self.stack.last().map(|s| s.as_str())
    }

    /// Whether any ancestor matches the given tag name.
    fn has_ancestor(&self, tag: &str) -> bool {
        self.stack.iter().any(|t| t == tag)
    }

    /// Whether any ancestor matches any of the given tag names.
    fn has_ancestor_any(&self, tags: &[&str]) -> bool {
        tags.iter().any(|t| self.has_ancestor(t))
    }
}

/// Tags handled as [RAWTEXT (HTML §13.2.5.3)](https://html.spec.whatwg.org/multipage/parsing.html#rawtext-state)
/// here, excluding `<script>` and `<style>` which get their own diagnostics.
/// Entities are not decoded inside them, so an HTML-escaped dynamic value
/// would show the reader literal `&lt;` and `&amp;`.
fn is_raw_text_element(tag: &str) -> bool {
    // `<title>` and `<textarea>` are escapable raw text (RCDATA) and are not
    // listed: character references are decoded there and only the element's
    // own end tag closes it. The normal text writer escapes `<` and `&`, so an
    // interpolated value is both safe and exact, and a text child is the only
    // way to give a `<textarea>` its initial value. A leading newline stays
    // exact through `emits_textarea_newline`.
    matches!(tag, "xmp" | "noscript" | "noframes")
}

/// Whether to emit one `\n` right after this element's start tag.
///
/// The HTML parser drops a line feed that directly follows a `<textarea>`
/// start tag ([HTML §13.2.6.4.7](https://html.spec.whatwg.org/multipage/parsing.html#parsing-main-inbody)).
/// A form would strip a leading blank line on every save. One
/// emitted `\n` gives the parser its newline to drop and keeps the value
/// exact. A dynamic first child may render a newline, so it always gets one.
fn emits_textarea_newline(tag: &str, el: &Element, dialect: MarkupDialect) -> bool {
    dialect == MarkupDialect::Html
        && tag == "textarea"
        && !el.self_closing
        && content_may_start_with_newline(&el.children).unwrap_or(false)
}

/// Whether the first rendered character of `nodes` may be a newline, or
/// `None` when they render nothing.
fn content_may_start_with_newline(nodes: &[Node]) -> Option<bool> {
    for node in nodes {
        match node {
            Node::Text(lit) => {
                let text = lit.value();
                if !text.is_empty() {
                    // Input preprocessing turns CR and CRLF into a line feed.
                    return Some(text.starts_with(['\n', '\r']));
                }
            }
            Node::Block(_) => return Some(true),
            Node::Fragment(children) => {
                if let Some(starts) = content_may_start_with_newline(children) {
                    return Some(starts);
                }
            }
            Node::Element(_) | Node::Doctype(_) | Node::XmlDeclaration(_) => return Some(false),
        }
    }
    None
}

/// Foreign content containers. Content inside is parsed in the SVG or MathML
/// namespace where browser parser quirks have historically enabled mutation
/// XSS bypasses (see DOMPurify bypass series referenced in CVE review Gap E).
fn is_foreign_content_root(tag: &str) -> bool {
    matches!(tag, "svg" | "math" | "foreignObject")
}

/// Validate security, a11y, and performance rules.
/// Returns `Err(errors)` if hard errors are found (compilation fails).
/// Returns `Ok(warnings)` with a TokenStream of compile-time warnings to be
/// included in the macro output (compilation succeeds but shows warnings).
pub fn validate_security(root: &HtmlRoot) -> Result<TokenStream, TokenStream> {
    let Validation { errors, warnings } = validate(root);
    let warnings = warnings.iter().map(Warning::into_tokens);
    if errors.is_empty() {
        Ok(quote! { #(#warnings)* })
    } else {
        Err(validation_errors(&errors, quote! { #(#warnings)* }))
    }
}

/// The template is an expression. Adjacent `compile_error!` calls outside
/// a block parse as a path, masking all but the first diagnostic with bogus
/// syntax errors. Keep each error's original span inside one expression.
fn validation_errors(errors: &[syn::Error], warnings: TokenStream) -> TokenStream {
    let errors = errors.iter().map(syn::Error::to_compile_error);
    quote! {{ #warnings #(#errors)* }}
}

/// Structured result of the full validation pass (security, a11y,
/// content model, perf hints): errors abort, warnings advise. This is
/// the non-macro entry point; [`validate_security`] materializes the
/// same data as macro tokens.
#[derive(Default)]
pub struct Validation {
    pub errors: Vec<syn::Error>,
    pub warnings: Vec<Warning>,
}

/// A validation result produced under an aggregate diagnostic work budget.
///
/// `limit_reached` means validation stopped as soon as the configured number
/// of errors plus warnings had been produced. Callers must treat that as a
/// failed/incomplete analysis rather than accepting the partial result.
pub struct BoundedValidation {
    pub validation: Validation,
    pub limit_reached: bool,
}

struct BoundedDiagnostics<'budget, T> {
    values: Vec<T>,
    remaining: &'budget Cell<Option<usize>>,
}

impl<'budget, T> BoundedDiagnostics<'budget, T> {
    fn new(remaining: &'budget Cell<Option<usize>>) -> Self {
        Self {
            values: Vec::new(),
            remaining,
        }
    }

    fn push(&mut self, value: T) {
        match self.remaining.get() {
            Some(0) => {}
            Some(remaining) => {
                self.values.push(value);
                self.remaining.set(Some(remaining - 1));
            }
            None => self.values.push(value),
        }
    }

    fn exhausted(&self) -> bool {
        self.remaining.get() == Some(0)
    }

    fn into_vec(self) -> Vec<T> {
        self.values
    }
}

/// Run the full validation pass and return structured errors and warnings.
///
/// The [accessibility] pass reports likely omissions such as missing
/// [control names (WCAG 4.1.2)](https://www.w3.org/TR/WCAG22/#name-role-value).
/// The HTML validator also checks [role definitions](https://www.w3.org/TR/wai-aria-1.2/#role_definitions)
/// and selected [ARIA in HTML requirements](https://www.w3.org/TR/html-aria/#docconformance).
pub fn validate(root: &HtmlRoot) -> Validation {
    validate_with_limit(root, None).validation
}

/// Run validation while admitting at most `maximum` aggregate diagnostics.
///
/// Unlike truncating [`validate`] after the fact, this budget is cooperative:
/// recursive validation walks stop immediately when the last slot is used.
pub fn validate_bounded(root: &HtmlRoot, maximum: usize) -> BoundedValidation {
    validate_with_limit(root, Some(maximum))
}

fn validate_with_limit(root: &HtmlRoot, maximum: Option<usize>) -> BoundedValidation {
    let remaining = Cell::new(maximum);
    let mut errors = BoundedDiagnostics::new(&remaining);
    let mut warnings = BoundedDiagnostics::new(&remaining);
    let ctx = AncestorCtx::root();
    for node in &root.nodes {
        if errors.exhausted() {
            break;
        }
        validate_node(node, &ctx, &mut errors, &mut warnings);
    }
    if !warnings.exhausted() {
        let _ = accessibility::visit(root, |finding| {
            warnings.push(finding.warning());
            if warnings.exhausted() {
                std::ops::ControlFlow::Break(())
            } else {
                std::ops::ControlFlow::Continue(())
            }
        });
    }
    BoundedValidation {
        validation: Validation {
            errors: errors.into_vec(),
            warnings: warnings.into_vec(),
        },
        limit_reached: remaining.get() == Some(0),
    }
}

/// Validate XML-specific restrictions that can be known at macro expansion
/// time. HTML-only a11y/content-model checks intentionally do not run for
/// `xml!`, because XML vocabularies are application-defined.
pub fn validate_xml(root: &HtmlRoot) -> Result<TokenStream, TokenStream> {
    let mut errors = Vec::new();
    for node in &root.nodes {
        validate_xml_node(node, &mut errors);
    }

    if errors.is_empty() {
        Ok(quote! {})
    } else {
        Err(validation_errors(&errors, TokenStream::new()))
    }
}

fn validate_xml_node(node: &Node, errors: &mut Vec<syn::Error>) {
    match node {
        Node::Text(lit) => {
            if lit.value().contains('\0') {
                errors.push(syn::Error::new(
                    lit.span(),
                    "xml!: static text contains U+0000, which is forbidden in XML output",
                ));
            }
        }
        Node::Element(el) => {
            for attr in &el.attrs {
                if let Attribute::Static { value, .. } = attr {
                    if value.value().contains('\0') {
                        errors.push(syn::Error::new(
                            value.span(),
                            "xml!: static attribute value contains U+0000, which is forbidden in XML output",
                        ));
                    }
                }
            }
            for child in &el.children {
                validate_xml_node(child, errors);
            }
        }
        Node::Fragment(children) => {
            for child in children {
                validate_xml_node(child, errors);
            }
        }
        Node::Block(_) | Node::Doctype(_) | Node::XmlDeclaration(_) => {}
    }
}

fn validate_node(
    node: &Node,
    ctx: &AncestorCtx<'_>,
    errors: &mut BoundedDiagnostics<'_, syn::Error>,
    warnings: &mut BoundedDiagnostics<'_, Warning>,
) {
    if errors.exhausted() {
        return;
    }
    match node {
        Node::Element(el) => validate_element(el, ctx, errors, warnings),
        Node::Fragment(children) => {
            for child in children {
                if errors.exhausted() {
                    break;
                }
                validate_node(child, ctx, errors, warnings);
            }
        }
        Node::Block(expr) => {
            validate_block_expr(expr, ctx, warnings);
        }
        _ => {}
    }
}

// proa-perf-ok(scope): compile-time diagnostic messages quote markup; nothing renders here
fn validate_block_expr(
    expr: &Expr,
    ctx: &AncestorCtx<'_>,
    warnings: &mut BoundedDiagnostics<'_, Warning>,
) {
    if warnings.exhausted() {
        return;
    }
    let expr_text = quote::quote!(#expr).to_string();
    let is_raw = expr_text.starts_with("StaticRaw") || expr_text.starts_with("UnsafeRaw");
    let is_unsafe_raw = expr_text.starts_with("UnsafeRaw");
    let ancestor_tag = ctx.stack.last().map(|s| s.as_str()).unwrap_or("unknown");
    let expr_short = expression_preview(expr_text);
    let span = expr.span();

    // OWASP XSS Prevention, Dangerous Contexts:
    // https://cheatsheetseries.owasp.org/cheatsheets/Cross_Site_Scripting_Prevention_Cheat_Sheet.html#dangerous-contexts
    // HTML-context escaping is insufficient inside <script>/<style>.
    // These are distinct encoding contexts that require JS/CSS-specific
    // encoding, which Proa (an HTML engine) does not provide.
    //
    // Skip StaticRaw/UnsafeRaw — these are pre-trusted raw content by design.
    if ctx.in_script_or_style && !is_raw {
        warnings.push(emit_warning(
            span,
            "OWASP XSS: dynamic expr in script/style",
            &format!(
                "OWASP XSS: dynamic expression `{expr_short}` inside <{ancestor_tag}>\n\
                 note: HTML escaping cannot prevent injection in JavaScript or CSS\n\
                 help: pass the value as JSON in a data-* attribute"
            ),
        ));
        if warnings.exhausted() {
            return;
        }
    }

    // CVE review Gap B: raw-text elements.
    //
    // `<title>` / `<textarea>` are RCDATA and never reach this branch: the
    // standard HTML escape is sufficient because `<` → `&lt;` prevents any
    // `</textarea>` bytes from appearing, and the entities decode back to the
    // original text. For `<xmp>` / `<noscript>` / `<noframes>` (raw text, no
    // entity decoding) the escape leaves literal `&lt;` in the output, which
    // is not an XSS but is a rendering bug worth surfacing.
    if ctx.in_raw_text_element
        && !ctx.in_script_or_style
        && !is_raw
        && !is_raw_text_suppressed(expr)
    {
        warnings.push(emit_warning(
            span,
            "raw-text element dynamic interpolation",
            &format!(
                "dynamic expression `{expr_short}` inside raw-text element <{ancestor_tag}>\n\
                 note: escaped entities like `&lt;` appear as literal text (HTML §13.2.5.3)\n\
                 help: render the text in <pre> or use `raw_text_ok(...)` if literal entities are intended"
            ),
        ));
        if warnings.exhausted() {
            return;
        }
    }

    // CVE review Gap E — mXSS via namespace confusion in SVG/MathML.
    //
    // DOMPurify bypass series (2019–2020) demonstrated that HTML-escaped
    // content inside `<svg>` / `<math>` / `<foreignObject>` can become
    // executable after the browser re-parses it in foreign-content mode
    // (MathML `<mglyph>`, SVG `<annotation-xml>`, namespace flips). This is
    // only reachable via raw-HTML passthrough — warn there.
    if ctx.in_foreign_content && is_unsafe_raw && !is_foreign_content_suppressed(expr) {
        warnings.push(emit_warning(
            span,
            "mXSS: UnsafeRaw in foreign content",
            &format!(
                "UnsafeRaw `{expr_short}` inside foreign content <{ancestor_tag}>\n\
                 note: browsers can interpret raw HTML differently inside SVG or MathML and execute scripts\n\
                 help: sanitize the content for SVG or MathML before passing it to UnsafeRaw"
            ),
        ));
    }
}

fn is_named_wrapper_call(expr: &Expr, wrapper_name: &str) -> bool {
    if let Expr::Call(call) = expr {
        if let Expr::Path(path) = call.func.as_ref() {
            if let Some(seg) = path.path.segments.last() {
                return seg.ident == wrapper_name;
            }
        }
    }
    false
}

fn is_raw_text_suppressed(expr: &Expr) -> bool {
    is_named_wrapper_call(expr, "raw_text_ok")
}

fn is_foreign_content_suppressed(expr: &Expr) -> bool {
    is_named_wrapper_call(expr, "foreign_content_ok")
}

fn is_dynamic_style_suppressed(expr: &Expr) -> bool {
    is_named_wrapper_call(expr, "style_ok")
}

// ---------------------------------------------------------------------------
// Element classification helpers for content model validation
// ---------------------------------------------------------------------------

/// Elements that only accept phrasing content (inline) — no block-level children.
fn is_phrasing_only_parent(tag: &str) -> bool {
    matches!(
        tag,
        "p" | "h1"
            | "h2"
            | "h3"
            | "h4"
            | "h5"
            | "h6"
            | "span"
            | "em"
            | "strong"
            | "small"
            | "s"
            | "cite"
            | "q"
            | "dfn"
            | "abbr"
            | "code"
            | "var"
            | "samp"
            | "kbd"
            | "sub"
            | "sup"
            | "i"
            | "b"
            | "u"
            | "mark"
            | "bdi"
            | "bdo"
            | "label"
            | "output"
            | "time"
            | "data"
            | "progress"
            | "meter"
    )
}

/// Flow content elements (block-level) that are NOT valid inside phrasing-only parents.
fn is_block_level(tag: &str) -> bool {
    matches!(
        tag,
        "div"
            | "p"
            | "section"
            | "article"
            | "aside"
            | "header"
            | "footer"
            | "nav"
            | "main"
            | "table"
            | "ul"
            | "ol"
            | "dl"
            | "blockquote"
            | "pre"
            | "form"
            | "fieldset"
            | "details"
            | "dialog"
            | "figure"
            | "h1"
            | "h2"
            | "h3"
            | "h4"
            | "h5"
            | "h6"
            | "hr"
            | "address"
            | "search"
            | "menu"
            | "hgroup"
    )
}

/// Elements that are always [interactive content (HTML §3.2.5.2.7)](https://html.spec.whatwg.org/multipage/dom.html#interactive-content).
fn is_always_interactive(tag: &str) -> bool {
    matches!(
        tag,
        "button" | "select" | "textarea" | "label" | "details" | "embed" | "iframe"
    )
}

/// Only reject nesting when the [interactive content category](https://html.spec.whatwg.org/multipage/dom.html#interactive-content)
/// is known. An expression can omit an optional attribute, disable media
/// controls or choose a hidden input at render time.
fn is_interactive(tag: &str, el: &Element) -> bool {
    if is_always_interactive(tag) {
        return true;
    }
    match tag {
        "a" => accessibility::statically_present(el, "href"),
        "input" => accessibility::static_input_control(el),
        "audio" | "video" => accessibility::statically_present(el, "controls"),
        "img" => accessibility::statically_present(el, "usemap"),
        _ => false,
    }
}

fn is_heading(tag: &str) -> bool {
    matches!(tag, "h1" | "h2" | "h3" | "h4" | "h5" | "h6")
}

fn is_sectioning(tag: &str) -> bool {
    matches!(tag, "article" | "aside" | "nav" | "section")
}

/// Collect attribute names (normalized: underscores → dashes, lowercased) from
/// an element. Returns a set of attribute names present, plus a lookup for
/// static attribute values (needed for conditional checks like `type="image"`).
struct ElementAttrs {
    /// All attribute names present on the element (static, dynamic, or boolean).
    names: Vec<String>,
    /// Static attribute values keyed by normalized name.
    static_values: Vec<(String, String, proc_macro2::Span)>,
}

impl ElementAttrs {
    fn from_element(el: &Element) -> Self {
        let mut names = Vec::new();
        let mut static_values = Vec::new();
        for attr in &el.attrs {
            match attr {
                Attribute::Static { name, value } => {
                    let n = name.as_markup_str().to_ascii_lowercase();
                    static_values.push((n.clone(), value.value(), value.span()));
                    names.push(n);
                }
                Attribute::Dynamic { name, .. } => {
                    names.push(name.as_markup_str().to_ascii_lowercase());
                }
                Attribute::Bool { name } => {
                    names.push(name.as_markup_str().to_ascii_lowercase());
                }
            }
        }
        Self {
            names,
            static_values,
        }
    }

    fn has(&self, name: &str) -> bool {
        self.names.iter().any(|n| n == name)
    }

    fn has_any(&self, names: &[&str]) -> bool {
        names.iter().any(|n| self.has(n))
    }

    fn static_value(&self, name: &str) -> Option<&str> {
        self.static_value_and_span(name).map(|(value, _)| value)
    }

    fn static_value_and_span(&self, name: &str) -> Option<(&str, proc_macro2::Span)> {
        self.static_values
            .iter()
            .find(|(n, _, _)| n == name)
            .map(|(_, v, span)| (v.as_str(), *span))
    }
}

fn attr_name_span(attr: &Attribute) -> (String, proc_macro2::Span) {
    match attr {
        Attribute::Static { name, .. }
        | Attribute::Dynamic { name, .. }
        | Attribute::Bool { name } => (name.to_string().replace('_', "-"), name.span()),
    }
}

fn html_href_allowed_on_tag(tag: &str) -> bool {
    matches!(tag, "a" | "area" | "base" | "link") || tag.contains('-')
}

/// Attributes for which Proa requires an explicit value. RSJS preserves
/// the distinction between an empty string (notably decorative `alt=""`)
/// and a bare boolean attribute when reconstructing HTML from the view tree.
pub fn attr_requires_value(name: &str) -> bool {
    matches!(
        name,
        "accept"
            | "action"
            | "alt"
            | "autocomplete"
            | "charset"
            | "cite"
            | "class"
            | "content"
            | "data"
            | "dir"
            | "form"
            | "height"
            | "href"
            | "id"
            | "name"
            | "poster"
            | "rel"
            | "src"
            | "srcset"
            | "style"
            | "target"
            | "title"
            | "type"
            | "value"
            | "width"
    ) || name.starts_with("aria-")
}

fn validate_attribute_semantics(
    tag: &str,
    el: &Element,
    in_foreign_content: bool,
    errors: &mut BoundedDiagnostics<'_, syn::Error>,
) {
    for attr in &el.attrs {
        if errors.exhausted() {
            break;
        }
        let (attr_name, attr_span) = attr_name_span(attr);

        if attr_name == "href" && !in_foreign_content && !html_href_allowed_on_tag(tag) {
            errors.push(syn::Error::new(
                attr_span,
                diagnostic(
                    &format!("`href` is not valid on <{tag}>"),
                    "`href` only creates links on hyperlink-capable HTML elements",
                    "use <a href=\"...\"> for links, or move the URL into a data-* attribute",
                    "HTML §4.5.1, §4.8.3",
                ),
            ));
        }

        if matches!(attr, Attribute::Bool { .. }) && attr_requires_value(&attr_name) {
            errors.push(syn::Error::new(
                attr_span,
                diagnostic(
                    &format!("`{attr_name}` requires a value"),
                    "this attribute is not a boolean attribute, so writing it without `=...` does not produce valid HTML",
                    &format!("write {attr_name}=\"...\" or {attr_name}={{expr}}"),
                    "HTML §2.3.2",
                ),
            ));
        }
    }
}

fn validate_element(
    el: &Element,
    ctx: &AncestorCtx<'_>,
    errors: &mut BoundedDiagnostics<'_, syn::Error>,
    warnings: &mut BoundedDiagnostics<'_, Warning>,
) {
    if errors.exhausted() {
        return;
    }
    let tag = el.tag_str().to_lowercase();
    let is_script_or_style = tag == "script" || tag == "style";
    let attrs = ElementAttrs::from_element(el);
    let span = el.name.span();

    // -----------------------------------------------------------------------
    // OWASP XSS Prevention, Rule #7: block executable URL schemes
    // -----------------------------------------------------------------------
    for attr in &el.attrs {
        if errors.exhausted() {
            return;
        }
        if let Attribute::Static { name, value } = attr {
            let attr_name = name.to_string().replace('_', "-");
            if is_url_attr_name(&attr_name) && is_dangerous_url_value(&value.value()) {
                errors.push(syn::Error::new(
                    value.span(),
                    diagnostic(
                        &format!("dangerous URL scheme in `{attr_name}` attribute"),
                        "`javascript:`, `vbscript:`, and executable `data:` URIs can execute active content on navigation, enabling Cross-Site Scripting (XSS)",
                        "use a safe scheme (https:, /, #) or pass data via data-* attributes",
                        "OWASP XSS Prevention Cheat Sheet, Rule #7",
                    ),
                ));
            }
        }
    }

    // -----------------------------------------------------------------------
    // HTML §4.8.5, iframe srcdoc:
    // https://html.spec.whatwg.org/multipage/iframe-embed-object.html#attr-iframe-srcdoc
    // CVE review Gap C — dynamic `srcdoc=` / `style=` values are second-order
    // contexts: attribute-value escaping is correct for the attribute itself,
    // but `srcdoc` content re-parses as HTML inside the iframe and `style`
    // content parses as CSS. An attacker who controls the value can still
    // XSS/exfiltrate even through a correctly-escaped attribute. Warn at
    // compile time so developers pick a typed alternative.
    // -----------------------------------------------------------------------
    for attr in &el.attrs {
        if errors.exhausted() {
            return;
        }
        if let Attribute::Dynamic { name, value } = attr {
            let attr_name = name.to_string().replace('_', "-");
            let guidance = match attr_name.as_str() {
                "srcdoc" => Some(
                    "note: the iframe parses this value as HTML, even after attribute escaping\n\
                     help: use fixed HTML for srcdoc and keep untrusted data out of the document",
                ),
                "style" if !is_dynamic_style_suppressed(value) => Some(
                    "note: attribute escaping still lets this value set CSS rules and load external URLs\n\
                     help: use a class, a typed recipe or a static style string",
                ),
                _ => None,
            };
            if let Some(help) = guidance {
                let expr_short = expression_preview(quote::quote!(#value).to_string());
                warnings.push(emit_warning(
                    name.span(),
                    &format!("dynamic {attr_name} attribute"),
                    &format!("dynamic `{attr_name}={{{expr_short}}}`\n{help}"),
                ));
            }
        }
    }

    // -----------------------------------------------------------------------
    // CVE review Gap Q — dynamic inline event handlers (`onclick={expr}`,
    // `onerror={expr}`, ...) interpolate their value into a JavaScript
    // execution context. Attribute-value escaping is applied, but it does not
    // neutralize script inside an `on*` handler, so an attacker-controlled
    // value is XSS on the event. Proa cannot scheme-check arbitrary JS, so we
    // warn at the call site. The idiomatic safe path is a delegated island
    // handler (`on_click`), and a strict Content-Security-Policy that forbids
    // inline event handlers is the defense in depth. This mirrors the warning
    // already emitted for dynamic children of `<script>`/`<style>`.
    // -----------------------------------------------------------------------
    for attr in &el.attrs {
        if errors.exhausted() {
            return;
        }
        if let Attribute::Dynamic { name, value } = attr {
            let attr_name = name.to_string().replace('_', "-");
            if is_event_handler_attr_name(&attr_name) {
                let expr_short = expression_preview(quote::quote!(#value).to_string());
                warnings.push(emit_warning(
                    name.span(),
                    &format!("dynamic {attr_name} event handler"),
                    &format!(
                        "dynamic `{attr_name}={{{expr_short}}}` in an inline event handler\n\
                         note: the browser executes the value as JavaScript even after attribute escaping\n\
                         help: use a delegated island handler such as `on_click` and block inline handlers with Content-Security-Policy"
                    ),
                ));
            }
        }
    }

    // -----------------------------------------------------------------------
    // Attribute semantics that the parser accepts syntactically but HTML does
    // not allow for regular HTML content.
    // -----------------------------------------------------------------------
    validate_attribute_semantics(
        &tag,
        el,
        ctx.in_foreign_content || is_foreign_content_root(&tag),
        errors,
    );
    if errors.exhausted() {
        return;
    }

    // -----------------------------------------------------------------------
    // Required attribute validation (HTML Living Standard)
    // -----------------------------------------------------------------------
    validate_required_attrs(&tag, &attrs, span, errors, warnings);
    if errors.exhausted() {
        return;
    }

    // -----------------------------------------------------------------------
    // Content model nesting validation (HTML Living Standard §3.2.5)
    // -----------------------------------------------------------------------
    validate_nesting(el, &tag, &attrs, ctx, errors);
    if errors.exhausted() {
        return;
    }
    validate_child_restrictions(el, &tag, errors);
    if errors.exhausted() {
        return;
    }
    validate_child_ordering(el, &tag, errors);
    if errors.exhausted() {
        return;
    }

    // -----------------------------------------------------------------------
    // Check the element's ARIA attributes, language and focus order.
    // -----------------------------------------------------------------------
    validate_a11y(el, &tag, &attrs, span, errors, warnings);
    if errors.exhausted() {
        return;
    }

    // -----------------------------------------------------------------------
    // Formatting hints
    // -----------------------------------------------------------------------
    validate_indentation(el, &tag, warnings);
    if errors.exhausted() {
        return;
    }

    // -----------------------------------------------------------------------
    // Performance hints (detect allocations in render path)
    // -----------------------------------------------------------------------
    #[cfg(not(feature = "no-perf-hints"))]
    validate_perf_hints(el, warnings);
    if errors.exhausted() {
        return;
    }

    // Recurse into children with updated ancestor context
    let mut new_stack: Vec<String> = ctx.stack.to_vec();
    new_stack.push(tag.clone());
    let child_ctx = AncestorCtx {
        stack: &new_stack,
        in_script_or_style: is_script_or_style || ctx.in_script_or_style,
        in_raw_text_element: ctx.in_raw_text_element || is_raw_text_element(&tag),
        in_foreign_content: ctx.in_foreign_content || is_foreign_content_root(&tag),
    };
    for child in &el.children {
        if errors.exhausted() {
            break;
        }
        validate_node(child, &child_ctx, errors, warnings);
    }
}

fn validate_indentation(
    el: &Element,
    parent_tag: &str,
    warnings: &mut BoundedDiagnostics<'_, Warning>,
) {
    if warnings.exhausted() {
        return;
    }
    let parent_pos = el.name.start_line_column();
    let opening_end_pos = el.opening_end_line_column();
    if parent_pos.line == 0 || opening_end_pos.line == 0 {
        return;
    }

    for child in &el.children {
        if warnings.exhausted() {
            break;
        }
        validate_child_indentation(parent_tag, parent_pos, opening_end_pos, child, warnings);
    }
}

fn validate_child_indentation(
    parent_tag: &str,
    parent_pos: proc_macro2::LineColumn,
    parent_opening_end_pos: proc_macro2::LineColumn,
    child: &Node,
    warnings: &mut BoundedDiagnostics<'_, Warning>,
) {
    if warnings.exhausted() {
        return;
    }
    match child {
        Node::Element(child_el) => {
            let child_pos = child_el.name.start_line_column();
            if child_pos.line > parent_opening_end_pos.line && child_pos.column == parent_pos.column
            {
                let child_tag = child_el.tag_str();
                let parent_col = parent_pos.column + 1;
                let child_col = child_pos.column + 1;
                warnings.push(emit_warning(
                    child_el.name.span(),
                    "format: nested markup indentation",
                    &format!(
                        "format: `<{child_tag}>` starts at column {child_col}, level with its parent `<{parent_tag}>` at column {parent_col}\n\
                         help: indent the child inside its parent or run `proa fmt`"
                    ),
                ));
            }
        }
        Node::Fragment(children) => {
            for child in children {
                if warnings.exhausted() {
                    break;
                }
                validate_child_indentation(
                    parent_tag,
                    parent_pos,
                    parent_opening_end_pos,
                    child,
                    warnings,
                );
            }
        }
        Node::Text(_) | Node::Block(_) | Node::Doctype(_) | Node::XmlDeclaration(_) => {}
    }
}

// ---------------------------------------------------------------------------
// Category 1: Self-nesting prohibitions
// Category 3: Block-in-inline violations
// Category 4: Interactive content nesting
// ---------------------------------------------------------------------------
/// Check [HTML §3.2.5 content models](https://html.spec.whatwg.org/multipage/dom.html#content-models).
/// [Anchors (§4.5.1)](https://html.spec.whatwg.org/multipage/text-level-semantics.html#the-a-element)
/// and [buttons (§4.10.6)](https://html.spec.whatwg.org/multipage/form-elements.html#the-button-element)
/// restrict interactive descendants. [Forms (§4.10.3)](https://html.spec.whatwg.org/multipage/forms.html#the-form-element)
/// cannot nest. [Labels (§4.10.4)](https://html.spec.whatwg.org/multipage/forms.html#the-label-element)
/// can wrap their control, and [details (§4.11.1)](https://html.spec.whatwg.org/multipage/interactive-elements.html#the-details-element)
/// admits flow content.
// proa-perf-ok(scope): compile-time diagnostic messages quote markup; nothing renders here
fn validate_nesting(
    el: &Element,
    tag: &str,
    attrs: &ElementAttrs,
    ctx: &AncestorCtx<'_>,
    errors: &mut BoundedDiagnostics<'_, syn::Error>,
) {
    if errors.exhausted() {
        return;
    }
    let span = el.name.span();
    // Category 1: Self-nesting prohibitions
    match tag {
        "a" if ctx.has_ancestor("a") => {
            errors.push(syn::Error::new(span, diagnostic(
                "<a> cannot be nested inside another <a>",
                "the browser will auto-close the outer <a> when it encounters the inner one, creating two separate links instead of a nested one — this breaks the link structure and confuses screen readers",
                "move the inner link outside, or use a single <a> wrapping the full content",
                "HTML §4.5.1",
            )));
        }
        "button" if ctx.has_ancestor("button") => {
            errors.push(syn::Error::new(span, diagnostic(
                "<button> cannot be nested inside another <button>",
                "nested buttons create ambiguous click targets — the browser cannot determine which button the user intended to activate, and screen readers cannot convey the nesting",
                "extract the inner button to be a sibling, or restructure the UI",
                "HTML §4.10.6",
            )));
        }
        "form" if ctx.has_ancestor("form") => {
            errors.push(syn::Error::new(span, diagnostic(
                "<form> cannot be nested inside another <form>",
                "the browser will ignore the inner form's start tag, so its inputs submit with the outer form instead — this causes silent data loss or incorrect submissions",
                "use a single form, or split into separate non-nested forms",
                "HTML §4.10.3",
            )));
        }
        "label" if ctx.has_ancestor("label") => {
            errors.push(syn::Error::new(span, diagnostic(
                "<label> cannot be nested inside another <label>",
                "nested labels create ambiguous associations — a click on the inner label may activate either the inner or outer control depending on the browser",
                "use separate labels, each associated with one control via `for` or wrapping",
                "HTML §4.10.4",
            )));
        }
        "header" if ctx.has_ancestor_any(&["header", "footer"]) => {
            errors.push(syn::Error::new(span, diagnostic_note(
                "<header> cannot appear inside <header> or <footer>",
                "landmark nesting creates confusing navigation for screen reader users who use landmarks to jump between page sections",
                "HTML §4.3.8",
            )));
        }
        "footer" if ctx.has_ancestor_any(&["header", "footer"]) => {
            errors.push(syn::Error::new(span, diagnostic_note(
                "<footer> cannot appear inside <header> or <footer>",
                "landmark nesting creates confusing navigation for screen reader users who use landmarks to jump between page sections",
                "HTML §4.3.9",
            )));
        }
        "address" if ctx.has_ancestor("address") => {
            errors.push(syn::Error::new(
                span,
                diagnostic_note(
                    "<address> cannot be nested inside another <address>",
                    "the spec forbids nesting <address> elements",
                    "HTML §4.3.10",
                ),
            ));
        }
        "dfn" if ctx.has_ancestor("dfn") => {
            errors.push(syn::Error::new(
                span,
                diagnostic(
                    "<dfn> cannot be nested inside another <dfn>",
                    "a term definition should not contain another definition",
                    "restructure so each <dfn> defines a single term at one level",
                    "HTML §4.5.8",
                ),
            ));
        }
        _ => {}
    }
    if errors.exhausted() {
        return;
    }

    // <address> also prohibits heading and sectioning content descendants
    if ctx.has_ancestor("address") && (is_heading(tag) || is_sectioning(tag)) {
        errors.push(syn::Error::new(span, diagnostic(
            &format!("<{tag}> cannot appear inside <address>"),
            "<address> only allows phrasing content — headings and sectioning elements are not permitted",
            &format!("move the <{tag}> outside the <address> block"),
            "HTML §4.3.10",
        )));
    }
    if errors.exhausted() {
        return;
    }

    // Category 3: Block-in-inline
    // Phrasing-only parents cannot contain block-level (flow) children.
    if let Some(parent) = ctx.parent() {
        if is_phrasing_only_parent(parent) && is_block_level(tag) {
            let note = if parent == "p" {
                format!("the browser will auto-close the <{parent}> before this <{tag}>, splitting your paragraph in two — this often breaks layout and styling")
            } else {
                "this creates an invalid DOM tree that browsers handle inconsistently and screen readers may misinterpret".to_string()
            };
            errors.push(syn::Error::new(span, diagnostic(
                &format!("<{tag}> cannot be a child of <{parent}> — <{parent}> only allows phrasing (inline) content"),
                &note,
                &format!("wrap the <{tag}> in a container that accepts flow content, or replace the <{parent}> with a <div>"),
                "HTML §3.2.5",
            )));
        }
    }
    if errors.exhausted() {
        return;
    }

    // Category 4: Interactive content nesting
    let interactive = is_interactive(tag, el);
    // An Option-valued expression can omit tabindex altogether. Only a
    // literal establishes this particular content-model violation.
    if interactive || attrs.static_value("tabindex").is_some() {
        for ancestor in ctx.stack.iter().rev() {
            if ancestor == "template" {
                break;
            }
            if matches!(ancestor.as_str(), "a" | "button") {
                // The more specific same-tag diagnostic above takes precedence.
                if ancestor == tag {
                    break;
                }
                let reason = if interactive {
                    "interactive content cannot be nested"
                } else {
                    "a descendant cannot specify tabindex"
                };
                errors.push(syn::Error::new(
                    span,
                    diagnostic(
                        &format!("<{tag}> cannot appear inside <{ancestor}> — {reason}"),
                        "nested controls can make keyboard navigation ambiguous",
                        &format!(
                            "move the <{tag}> outside the <{ancestor}>, or restructure the UI"
                        ),
                        "HTML §4.5.1, §4.10.6",
                    ),
                ));
                break;
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Category 2: Restricted children
// ---------------------------------------------------------------------------
fn validate_child_restrictions(
    el: &Element,
    tag: &str,
    errors: &mut BoundedDiagnostics<'_, syn::Error>,
) {
    if errors.exhausted() {
        return;
    }
    let allowed: Option<&[&str]> = match tag {
        "ul" | "ol" | "menu" => Some(&["li", "script", "template"]),
        "dl" => Some(&["dt", "dd", "div", "script", "template"]),
        "table" => Some(&[
            "caption", "colgroup", "thead", "tbody", "tfoot", "tr", "script", "template",
        ]),
        "thead" | "tbody" | "tfoot" => Some(&["tr", "script", "template"]),
        "tr" => Some(&["td", "th", "script", "template"]),
        "colgroup" => Some(&["col", "template"]),
        "select" => Some(&["option", "optgroup", "hr", "script", "template"]),
        "optgroup" => Some(&["option", "script", "template"]),
        "picture" => Some(&["source", "img", "script", "template"]),
        "hgroup" => Some(&[
            "h1", "h2", "h3", "h4", "h5", "h6", "p", "script", "template",
        ]),
        "head" => Some(&[
            "title", "base", "link", "meta", "style", "script", "noscript", "template",
        ]),
        _ => None,
    };

    if let Some(allowed_children) = allowed {
        for child in &el.children {
            if errors.exhausted() {
                break;
            }
            if let Node::Element(child_el) = child {
                let child_tag = child_el.tag_str().to_lowercase();
                if !allowed_children.contains(&child_tag.as_str()) {
                    let allowed_list = allowed_children
                        .iter()
                        .filter(|c| **c != "script" && **c != "template")
                        .map(|c| format!("<{c}>"))
                        .collect::<Vec<_>>()
                        .join(", ");
                    errors.push(syn::Error::new(child_el.name.span(), diagnostic(
                        &format!("<{child_tag}> is not a valid child of <{tag}>"),
                        &format!("the browser may move this element outside <{tag}> or ignore it, producing a DOM tree that doesn't match your template"),
                        &format!("<{tag}> only accepts: {allowed_list}"),
                        "HTML §3.2.5",
                    )));
                }
            }
            // Node::Block and Node::Text are skipped — we can't validate dynamic
            // children or text nodes in restricted-child parents at compile time.
        }
    }
}

// ---------------------------------------------------------------------------
// Category 5: Child ordering constraints
// ---------------------------------------------------------------------------
fn validate_child_ordering(
    el: &Element,
    tag: &str,
    errors: &mut BoundedDiagnostics<'_, syn::Error>,
) {
    if errors.exhausted() {
        return;
    }
    let static_children: Vec<(usize, String, proc_macro2::Span)> = el
        .children
        .iter()
        .enumerate()
        .filter_map(|(i, child)| {
            if let Node::Element(child_el) = child {
                Some((i, child_el.tag_str().to_lowercase(), child_el.name.span()))
            } else {
                None
            }
        })
        .collect();

    if static_children.is_empty() {
        return;
    }

    match tag {
        // <table>: <caption> must be first; <colgroup> before row groups
        "table" => {
            for (i, (_, child_tag, child_span)) in static_children.iter().enumerate() {
                if errors.exhausted() {
                    return;
                }
                if child_tag == "caption" && i != 0 {
                    errors.push(syn::Error::new(*child_span, diagnostic(
                        "<caption> must be the first child of <table>",
                        "placing it after other table content may cause it to be ignored or mispositioned",
                        "move the <caption> to be the first element inside <table>",
                        "HTML §4.9.1",
                    )));
                }
            }
            let mut seen_row_content = false;
            for (_, child_tag, child_span) in &static_children {
                if errors.exhausted() {
                    return;
                }
                if matches!(child_tag.as_str(), "thead" | "tbody" | "tfoot" | "tr") {
                    seen_row_content = true;
                }
                if child_tag == "colgroup" && seen_row_content {
                    errors.push(syn::Error::new(*child_span, diagnostic(
                        "<colgroup> must appear before row content in <table>",
                        "column groups defined after <thead>/<tbody>/<tfoot>/<tr> may not be applied",
                        "move the <colgroup> before the first <thead>, <tbody>, <tfoot>, or <tr>",
                        "HTML §4.9.1",
                    )));
                }
            }
        }

        "fieldset" => {
            for (i, (_, child_tag, child_span)) in static_children.iter().enumerate() {
                if errors.exhausted() {
                    return;
                }
                if child_tag == "legend" && i != 0 {
                    errors.push(syn::Error::new(*child_span, diagnostic(
                        "<legend> must be the first child of <fieldset>",
                        "browsers only render <legend> as the fieldset's caption when it's the first child — placing it elsewhere makes it render as normal content and the fieldset loses its accessible label",
                        "move the <legend> to be the first element inside <fieldset>",
                        "HTML §4.10.15",
                    )));
                }
            }
        }

        "details" => {
            for (i, (_, child_tag, child_span)) in static_children.iter().enumerate() {
                if errors.exhausted() {
                    return;
                }
                if child_tag == "summary" && i != 0 {
                    errors.push(syn::Error::new(*child_span, diagnostic(
                        "<summary> must be the first child of <details>",
                        "browsers only render <summary> as the disclosure toggle when it's the first child — otherwise a default \"Details\" toggle is generated and your <summary> renders as regular content",
                        "move the <summary> to be the first element inside <details>",
                        "HTML §4.11.1",
                    )));
                }
            }
        }

        "figure" => {
            let last_idx = static_children.len() - 1;
            for (i, (_, child_tag, child_span)) in static_children.iter().enumerate() {
                if errors.exhausted() {
                    return;
                }
                if child_tag == "figcaption" && i != 0 && i != last_idx {
                    errors.push(syn::Error::new(*child_span, diagnostic(
                        "<figcaption> must be the first or last child of <figure>",
                        "assistive technology expects the caption at the start or end — placing it in the middle may break the association with the figure's content",
                        "move the <figcaption> to the first or last position inside <figure>",
                        "HTML §4.4.11",
                    )));
                }
            }
        }

        _ => {}
    }
}

/// Validate required HTML attributes. The text alternative checks support
/// [WCAG 1.1.1 Non-text Content](https://www.w3.org/TR/WCAG22/#non-text-content)
/// for [images](https://html.spec.whatwg.org/multipage/embedded-content.html#the-img-element),
/// [linked areas](https://html.spec.whatwg.org/multipage/image-maps.html#the-area-element)
/// and [image buttons](https://html.spec.whatwg.org/multipage/input.html#image-button-state-(type=image)).
fn validate_required_attrs(
    tag: &str,
    attrs: &ElementAttrs,
    span: proc_macro2::Span,
    errors: &mut BoundedDiagnostics<'_, syn::Error>,
    warnings: &mut BoundedDiagnostics<'_, Warning>,
) {
    if errors.exhausted() {
        return;
    }
    match tag {
        // -----------------------------------------------------------------
        // <img> — requires (src or srcset) AND alt
        // HTML §4.8.3: https://html.spec.whatwg.org/multipage/embedded-content.html#the-img-element
        // WCAG 1.1.1: https://www.w3.org/TR/WCAG22/#non-text-content
        // -----------------------------------------------------------------
        "img" => {
            if !attrs.has_any(&["src", "srcset"]) {
                errors.push(syn::Error::new(
                    span,
                    diagnostic(
                        "<img> is missing `src` or `srcset` attribute",
                        "without it the browser renders a broken image icon",
                        "add src=\"/path/to/image.jpg\" or srcset=\"...\" with responsive sources",
                        "HTML §4.8.3",
                    ),
                ));
            }
            if !attrs.has("alt") {
                // Warning-level: decorative images may intentionally omit alt (though alt="" is preferred).
                warnings.push(emit_warning(
                    span,
                    "a11y: img missing alt attribute",
                    &warning_message(
                        "a11y: <img> is missing `alt` attribute",
                        "add alt=\"description\" for informative images, or alt=\"\" for decorative images",
                        "WCAG 1.1.1, HTML §4.8.3",
                    ),
                ));
            }
        }

        // -----------------------------------------------------------------
        // <link> — requires (href or imagesrcset) AND (rel or itemprop)
        // HTML §4.2.4: https://html.spec.whatwg.org/multipage/semantics.html#the-link-element
        // -----------------------------------------------------------------
        "link" => {
            if !attrs.has_any(&["href", "imagesrcset"]) {
                errors.push(syn::Error::new(
                    span,
                    diagnostic(
                        "<link> is missing `href` or `imagesrcset`",
                        "without it the browser ignores the element entirely",
                        "add href=\"/path/to/resource\"",
                        "HTML §4.2.4",
                    ),
                ));
            }
            if !attrs.has_any(&["rel", "itemprop"]) {
                errors.push(syn::Error::new(
                    span,
                    diagnostic(
                        "<link> is missing `rel` attribute",
                        "without `rel` the browser doesn't know the relationship, so the element has no effect",
                        "add rel=\"stylesheet\", rel=\"icon\", rel=\"preload\", etc.",
                        "HTML §4.2.4",
                    ),
                ));
            }
        }

        // -----------------------------------------------------------------
        // <meta> — requires one of (name, http-equiv, charset, itemprop, property)
        //          AND content when name/http-equiv/itemprop/property is used
        // HTML §4.2.5: https://html.spec.whatwg.org/multipage/semantics.html#the-meta-element
        // HTML+RDFa §4: https://www.w3.org/TR/html-rdfa/#extensions-to-the-html5-syntax
        // With property, name/http-equiv/charset are not required; content is required.
        // Open Graph uses this HTML+RDFa extension: https://ogp.me/
        // -----------------------------------------------------------------
        "meta" => {
            let has_discriminant =
                attrs.has_any(&["name", "http-equiv", "charset", "itemprop", "property"]);
            if !has_discriminant {
                errors.push(syn::Error::new(
                    span,
                    diagnostic(
                        "<meta> is missing a required attribute",
                        "must have one of: name, http-equiv, charset, itemprop, or property — without one the element has no effect",
                        "example: <meta name=\"description\" content=\"...\" /> or <meta property=\"og:title\" content=\"...\" />",
                        "HTML §4.2.5",
                    ),
                ));
            }
            if attrs.has_any(&["name", "http-equiv", "itemprop", "property"])
                && !attrs.has("content")
            {
                errors.push(syn::Error::new(
                    span,
                    diagnostic(
                        "<meta> is missing the `content` attribute",
                        "the content attribute provides the metadata value — without it the element has no effect",
                        "add content=\"...\" with the appropriate value",
                        "HTML §4.2.5",
                    ),
                ));
            }
        }

        // -----------------------------------------------------------------
        // <base> — requires href or target (at least one)
        // HTML §4.2.3: https://html.spec.whatwg.org/multipage/semantics.html#the-base-element
        // -----------------------------------------------------------------
        "base" if !attrs.has_any(&["href", "target"]) => {
            errors.push(syn::Error::new(
                span,
                diagnostic(
                    "<base> is missing `href` or `target`",
                    "without either attribute the element has no effect",
                    "add href=\"/\" or target=\"_blank\"",
                    "HTML §4.2.3",
                ),
            ));
        }

        // -----------------------------------------------------------------
        // <bdo> — requires dir
        // HTML §4.5.25: https://html.spec.whatwg.org/multipage/text-level-semantics.html#the-bdo-element
        // -----------------------------------------------------------------
        "bdo" if !attrs.has("dir") => {
            errors.push(syn::Error::new(
                span,
                diagnostic(
                    "<bdo> is missing the `dir` attribute",
                    "the override direction is undefined — the element is meaningless without dir",
                    "add dir=\"ltr\" or dir=\"rtl\"",
                    "HTML §4.5.25",
                ),
            ));
        }

        // -----------------------------------------------------------------
        // <map> — requires name
        // HTML §4.8.14: https://html.spec.whatwg.org/multipage/image-maps.html#the-map-element
        // -----------------------------------------------------------------
        "map" if !attrs.has("name") => {
            errors.push(syn::Error::new(
                span,
                diagnostic(
                    "<map> is missing the `name` attribute",
                    "no image can reference this map without a name",
                    "add name=\"my-map\" and use <img usemap=\"#my-map\">",
                    "HTML §4.8.14",
                ),
            ));
        }

        // -----------------------------------------------------------------
        // <track> — requires src
        // HTML §4.8.12: https://html.spec.whatwg.org/multipage/media.html#the-track-element
        // -----------------------------------------------------------------
        "track" if !attrs.has("src") => {
            errors.push(syn::Error::new(
                span,
                diagnostic(
                    "<track> is missing the `src` attribute",
                    "without it the browser has no track data to load",
                    "add src=\"/captions/en.vtt\" pointing to a WebVTT file",
                    "HTML §4.8.12",
                ),
            ));
        }

        // -----------------------------------------------------------------
        // <data> — requires value
        // HTML §4.5.13: https://html.spec.whatwg.org/multipage/text-level-semantics.html#the-data-element
        // -----------------------------------------------------------------
        "data" if !attrs.has("value") => {
            errors.push(syn::Error::new(
                span,
                diagnostic(
                    "<data> is missing the `value` attribute",
                    "without value it has no semantic benefit over <span>",
                    "add value=\"...\" with the machine-readable representation",
                    "HTML §4.5.13",
                ),
            ));
        }

        // -----------------------------------------------------------------
        // <object> — requires data
        // HTML §4.8.7: https://html.spec.whatwg.org/multipage/iframe-embed-object.html#the-object-element
        // -----------------------------------------------------------------
        "object" if !attrs.has("data") => {
            errors.push(syn::Error::new(
                span,
                diagnostic(
                    "<object> is missing the `data` attribute",
                    "without it the browser has nothing to load",
                    "add data=\"/path/to/resource\"",
                    "HTML §4.8.7",
                ),
            ));
        }

        // -----------------------------------------------------------------
        // <area> — requires alt when href is present
        // HTML §4.8.15: https://html.spec.whatwg.org/multipage/image-maps.html#the-area-element
        // WCAG 1.1.1: https://www.w3.org/TR/WCAG22/#non-text-content
        // -----------------------------------------------------------------
        "area" if attrs.has("href") && !attrs.has("alt") => {
            errors.push(syn::Error::new(
                span,
                diagnostic(
                    "<area> with `href` is missing the `alt` attribute",
                    "screen reader users have no way to know what the link does without alt",
                    "add alt=\"description of the linked area\"",
                    "HTML §4.8.15, WCAG 1.1.1",
                ),
            ));
        }

        // -----------------------------------------------------------------
        // <input type="image"> — requires src AND alt
        // HTML §4.10.5.1.19: https://html.spec.whatwg.org/multipage/input.html#image-button-state-(type=image)
        // WCAG 1.1.1: https://www.w3.org/TR/WCAG22/#non-text-content
        // -----------------------------------------------------------------
        "input"
            if attrs
                .static_value("type")
                .is_some_and(|v| v.eq_ignore_ascii_case("image")) =>
        {
            if !attrs.has("src") {
                errors.push(syn::Error::new(
                    span,
                    diagnostic(
                        "<input type=\"image\"> is missing the `src` attribute",
                        "the browser renders a broken image icon as the submit button",
                        "add src=\"/path/to/button-image.png\"",
                        "HTML §4.10.5.1.19",
                    ),
                ));
            }
            if !attrs.has("alt") {
                errors.push(syn::Error::new(
                    span,
                    diagnostic(
                        "<input type=\"image\"> is missing the `alt` attribute",
                        "assistive technology cannot convey the button's purpose without alt",
                        "add alt=\"Submit\" or alt=\"Search\" describing the action",
                        "HTML §4.10.5.1.19, WCAG 1.1.1",
                    ),
                ));
            }
        }

        _ => {}
    }
}

// ===========================================================================
// Accessibility validation
// ===========================================================================

/// Concrete roles in [WAI-ARIA 1.2 §5.4](https://www.w3.org/TR/wai-aria-1.2/#role_definitions).
/// The abstract taxonomy below is never valid as an authored role.
const VALID_ARIA_ROLES: &[&str] = &[
    // Widget roles
    "alert",
    "alertdialog",
    "button",
    "checkbox",
    "combobox",
    "dialog",
    "grid",
    "gridcell",
    "link",
    "listbox",
    "log",
    "marquee",
    "menu",
    "menubar",
    "menuitem",
    "menuitemcheckbox",
    "menuitemradio",
    "option",
    "progressbar",
    "radio",
    "radiogroup",
    "scrollbar",
    "searchbox",
    "separator",
    "slider",
    "spinbutton",
    "status",
    "switch",
    "tab",
    "tablist",
    "tabpanel",
    "textbox",
    "timer",
    "toolbar",
    "tooltip",
    "tree",
    "treegrid",
    "treeitem",
    // Document structure roles
    "application",
    "article",
    "blockquote",
    "caption",
    "cell",
    "code",
    "columnheader",
    "definition",
    "deletion",
    "directory",
    "document",
    "emphasis",
    "feed",
    "figure",
    "generic",
    "group",
    "heading",
    "img",
    "insertion",
    "list",
    "listitem",
    "math",
    "meter",
    "none",
    "note",
    "paragraph",
    "presentation",
    "row",
    "rowgroup",
    "rowheader",
    "strong",
    "subscript",
    "superscript",
    "table",
    "term",
    "time",
    // Landmark roles
    "banner",
    "complementary",
    "contentinfo",
    "form",
    "main",
    "navigation",
    "region",
    "search",
];

/// Roles defined outside the core vocabulary, including deprecated but
/// still recognized publishing roles. See [DPUB-ARIA 1.1 §3.1](https://www.w3.org/TR/dpub-aria-1.1/#role_definitions)
/// and [Graphics-ARIA 1.0 §4.1](https://www.w3.org/TR/graphics-aria-1.0/#role_definitions).
const EXTENDED_ARIA_ROLES: &[&str] = &[
    "doc-abstract",
    "doc-acknowledgments",
    "doc-afterword",
    "doc-appendix",
    "doc-backlink",
    "doc-biblioentry",
    "doc-bibliography",
    "doc-biblioref",
    "doc-chapter",
    "doc-colophon",
    "doc-conclusion",
    "doc-cover",
    "doc-credit",
    "doc-credits",
    "doc-dedication",
    "doc-endnote",
    "doc-endnotes",
    "doc-epigraph",
    "doc-epilogue",
    "doc-errata",
    "doc-example",
    "doc-footnote",
    "doc-foreword",
    "doc-glossary",
    "doc-glossref",
    "doc-index",
    "doc-introduction",
    "doc-noteref",
    "doc-notice",
    "doc-pagebreak",
    "doc-pagefooter",
    "doc-pageheader",
    "doc-pagelist",
    "doc-part",
    "doc-preface",
    "doc-prologue",
    "doc-pullquote",
    "doc-qna",
    "doc-subtitle",
    "doc-tip",
    "doc-toc",
    "graphics-document",
    "graphics-object",
    "graphics-symbol",
];

/// [WAI-ARIA 1.2 §5.2.1](https://www.w3.org/TR/wai-aria-1.2/#isAbstract)
/// prohibits using [abstract roles](https://www.w3.org/TR/wai-aria-1.2/#abstract_roles)
/// directly in content.
const ABSTRACT_ARIA_ROLES: &[&str] = &[
    "command",
    "composite",
    "input",
    "landmark",
    "range",
    "roletype",
    "section",
    "sectionhead",
    "select",
    "structure",
    "widget",
    "window",
];

/// [WAI-ARIA 1.2 §6.7](https://www.w3.org/TR/wai-aria-1.2/#state_prop_def)
/// plus the description and braille attributes from the
/// [ARIA 1.3 draft](https://www.w3.org/TR/wai-aria-1.3/#state_prop_def).
const VALID_ARIA_ATTRS: &[&str] = &[
    // Global
    "atomic",
    "braillelabel",
    "brailleroledescription",
    "busy",
    "controls",
    "current",
    "describedby",
    "description",
    "details",
    "disabled",
    "dropeffect",
    "errormessage",
    "flowto",
    "grabbed",
    "haspopup",
    "hidden",
    "invalid",
    "keyshortcuts",
    "label",
    "labelledby",
    "live",
    "owns",
    "relevant",
    "roledescription",
    // Widget
    "autocomplete",
    "checked",
    "expanded",
    "level",
    "modal",
    "multiline",
    "multiselectable",
    "orientation",
    "placeholder",
    "pressed",
    "readonly",
    "required",
    "selected",
    "sort",
    "valuemax",
    "valuemin",
    "valuenow",
    "valuetext",
    // Relationship
    "activedescendant",
    "colcount",
    "colindex",
    "colspan",
    "posinset",
    "rowcount",
    "rowindex",
    "rowspan",
    "setsize",
];

/// Elements that prohibit all ARIA roles and attributes under
/// [ARIA in HTML §4](https://www.w3.org/TR/html-aria/#docconformance),
/// for example [`meta`](https://www.w3.org/TR/html-aria/#el-meta).
const ARIA_PROHIBITED_ELEMENTS: &[&str] = &["meta", "head", "style", "script", "col", "colgroup"];

/// [Required states and properties](https://www.w3.org/TR/wai-aria-1.2/#requiredState)
/// come from the [ARIA role definitions](https://www.w3.org/TR/wai-aria-1.2/#role_definitions).
/// A [scrollbar](https://www.w3.org/TR/wai-aria-1.2/#scrollbar) must identify
/// what it scrolls. A [spinbutton](https://www.w3.org/TR/wai-aria-1.2/#spinbutton)
/// can have no current value, so `aria-valuenow` is conditional guidance there.
fn required_aria_attrs_for_role(role: &str) -> Option<&'static [&'static str]> {
    match role {
        "checkbox" | "menuitemcheckbox" | "menuitemradio" | "radio" | "switch" => {
            Some(&["aria-checked"])
        }
        "combobox" => Some(&["aria-controls", "aria-expanded"]),
        "heading" => Some(&["aria-level"]),
        "meter" | "slider" => Some(&["aria-valuenow"]),
        "scrollbar" => Some(&["aria-controls", "aria-valuenow"]),
        // separator only requires aria-valuenow when focusable — handled separately
        "option" => Some(&["aria-selected"]),
        _ => None,
    }
}

/// Host semantics can supply required states. For instance, a native
/// checkbox exposes its checked state even when the author omits `checked`.
/// See [ARIA in HTML](https://www.w3.org/TR/html-aria/#docconformance).
fn native_state(tag: &str, attrs: &ElementAttrs, attr: &str) -> bool {
    match (tag, attr) {
        ("input", "aria-checked") => attrs.static_value("type").is_some_and(|ty| {
            ty.eq_ignore_ascii_case("checkbox") || ty.eq_ignore_ascii_case("radio")
        }),
        ("input", "aria-valuenow") => attrs
            .static_value("type")
            .is_some_and(|ty| ty.eq_ignore_ascii_case("range")),
        ("meter", "aria-valuenow") | ("option", "aria-selected") => true,
        ("select", "aria-controls" | "aria-expanded") => {
            implicit_role(tag, attrs) == Some("combobox")
        }
        (_, "aria-level") => is_heading(tag),
        _ => false,
    }
}

/// Compare only a common prefix of the byte slices. A malformed name can be
/// empty or contain multibyte characters, including across the prefix boundary.
fn similar_prefix(name: &str, candidate: &str, width: usize) -> bool {
    let n = width.min(name.len()).min(candidate.len());
    n > 0 && name.as_bytes()[..n] == candidate.as_bytes()[..n]
}

/// The [WAI-ARIA 1.2 §6.2.4 value types](https://www.w3.org/TR/wai-aria-1.2/#propcharacteristic_value)
/// distinguish a single keyword from a space-separated list of keywords.
fn valid_aria_values(attr: &str) -> Option<&'static [&'static str]> {
    match attr {
        "atomic" | "busy" | "disabled" | "modal" | "multiline" | "multiselectable" | "readonly"
        | "required" => Some(&["true", "false"]),
        "autocomplete" => Some(&["inline", "list", "both", "none"]),
        "checked" | "pressed" => Some(&["true", "false", "mixed", "undefined"]),
        "current" => Some(&["page", "step", "location", "date", "time", "true", "false"]),
        "dropeffect" => Some(&["copy", "execute", "link", "move", "none", "popup"]),
        "expanded" | "grabbed" | "hidden" | "selected" => Some(&["true", "false", "undefined"]),
        "haspopup" => Some(&["true", "false", "menu", "listbox", "tree", "grid", "dialog"]),
        "invalid" => Some(&["true", "false", "grammar", "spelling"]),
        "live" => Some(&["assertive", "off", "polite"]),
        "orientation" => Some(&["horizontal", "vertical", "undefined"]),
        "relevant" => Some(&["additions", "all", "removals", "text"]),
        "sort" => Some(&["ascending", "descending", "none", "other"]),
        _ => None,
    }
}

/// Check each token of a [multi-value ARIA attribute](https://www.w3.org/TR/wai-aria-1.2/#enumerated-attribute-values).
fn valid_aria_tokens(attr: &str, value: &str, allowed: &[&str]) -> bool {
    let accepts = |token: &str| allowed.iter().any(|v| v.eq_ignore_ascii_case(token));
    if matches!(attr, "relevant" | "dropeffect") {
        !value.trim_ascii().is_empty() && value.split_ascii_whitespace().all(accepts)
    } else {
        accepts(value)
    }
}

/// Check only constraints decidable on this element. See the ARIA 1.2
/// [integer and number types](https://www.w3.org/TR/wai-aria-1.2/#propcharacteristic_value),
/// [aria-posinset](https://www.w3.org/TR/wai-aria-1.2/#aria-posinset),
/// [aria-rowspan](https://www.w3.org/TR/wai-aria-1.2/#aria-rowspan) and
/// [range values](https://www.w3.org/TR/wai-aria-1.2/#aria-valuenow).
fn aria_constraint(attr: &str, value: &str, attrs: &ElementAttrs) -> Option<&'static str> {
    let integer = || value.trim_ascii().parse::<i64>().ok();
    let number = |key| {
        attrs
            .static_value(key)?
            .trim_ascii()
            .parse::<f64>()
            .ok()
            .filter(|v| v.is_finite())
    };
    match attr {
        "level" | "colindex" | "rowindex" | "colspan" | "posinset"
            if !matches!(integer(), Some(1..)) =>
        {
            Some("use an integer of at least 1")
        }
        "rowspan" if !matches!(integer(), Some(0..)) => Some("use a nonnegative integer"),
        "rowcount" | "colcount" | "setsize" if !matches!(integer(), Some(-1..)) => {
            Some("use a nonnegative count or -1 for an unknown total")
        }
        "posinset"
            if attrs
                .static_value("aria-setsize")
                .and_then(|v| v.trim_ascii().parse::<i64>().ok())
                .is_some_and(|n| n >= 0 && integer().is_some_and(|i| i > n)) =>
        {
            Some("use a position no greater than aria-setsize")
        }
        "valuemin" | "valuemax" | "valuenow"
            if !value.trim_ascii().parse::<f64>().is_ok_and(f64::is_finite) =>
        {
            Some("use a finite number")
        }
        "valuemax"
            if number("aria-valuemin")
                .zip(number("aria-valuemax"))
                .is_some_and(|(min, max)| min > max) =>
        {
            Some("use a maximum no smaller than aria-valuemin")
        }
        "valuenow"
            if number("aria-valuenow").is_some_and(|now| {
                number("aria-valuemin").is_some_and(|min| now < min)
                    || number("aria-valuemax").is_some_and(|max| now > max)
            }) =>
        {
            Some("keep the current value within the declared range")
        }
        // https://www.w3.org/TR/wai-aria-1.2/#aria-checked
        "checked"
            if value.eq_ignore_ascii_case("mixed")
                && matches!(
                    attrs
                        .static_value("role")
                        .and_then(accessibility::first_recognized_role),
                    Some("radio" | "menuitemradio" | "switch")
                ) =>
        {
            Some("use true or false for a radio or switch")
        }
        _ => None,
    }
}

/// Use the [BCP 47 grammar (RFC 5646 §2.1)](https://www.rfc-editor.org/rfc/rfc5646.html#section-2.1)
/// to rule out impossible subtag shapes such as `en_US`. The [HTML `lang` attribute](https://html.spec.whatwg.org/multipage/dom.html#attr-lang)
/// supports [WCAG 3.1.1 Language of Page](https://www.w3.org/TR/WCAG22/#language-of-page)
/// and [SC 3.1.2 Language of Parts](https://www.w3.org/TR/WCAG22/#language-of-parts).
/// Registry membership and language detection require separate checks.
fn plausible_language_tag(tag: &str) -> bool {
    let mut parts = tag.split('-');
    let first = parts.next().unwrap_or_default();
    ((2..=8).contains(&first.len())
        || (matches!(first, "i" | "I" | "x" | "X") && tag.contains('-')))
        && first.bytes().all(|b| b.is_ascii_alphabetic())
        && parts.all(|p| (1..=8).contains(&p.len()) && p.bytes().all(|b| b.is_ascii_alphanumeric()))
}

/// Subset of the [HTML-AAM §3.5 role mappings](https://www.w3.org/TR/html-aam-1.0/#html-element-role-mappings)
/// used to flag [redundant roles](https://www.w3.org/TR/html-aria/#avoid-specifying-redundant-roles).
fn implicit_role(tag: &str, attrs: &ElementAttrs) -> Option<&'static str> {
    match tag {
        "a" if attrs.has("href") => Some("link"),
        "article" => Some("article"),
        "aside" => Some("complementary"),
        "button" => Some("button"),
        "details" => Some("group"),
        "dialog" => Some("dialog"),
        "form" => Some("form"),
        "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => Some("heading"),
        "header" => Some("banner"),
        "footer" => Some("contentinfo"),
        "hr" => Some("separator"),
        "li" => Some("listitem"),
        "main" => Some("main"),
        "meter" => Some("meter"),
        "nav" => Some("navigation"),
        "ol" | "ul" => Some("list"),
        "option" => Some("option"),
        "output" => Some("status"),
        "progress" => Some("progressbar"),
        "search" => Some("search"),
        "select"
            if attrs.has("multiple")
                || attrs
                    .static_value("size")
                    .is_some_and(|size| size.trim_ascii().parse::<u32>().is_ok_and(|n| n > 1)) =>
        {
            Some("listbox")
        }
        "select" => Some("combobox"),
        "summary" => Some("button"),
        "table" => Some("table"),
        "tbody" | "thead" | "tfoot" => Some("rowgroup"),
        "td" => Some("cell"),
        "textarea" => Some("textbox"),
        "th" => Some("columnheader"),
        "tr" => Some("row"),
        "img" => match attrs.static_value("alt") {
            Some("") => Some("presentation"),
            Some(_) => Some("img"),
            None => None,
        },
        "input" => input_role(attrs.static_value("type")),
        _ => None,
    }
}

/// Known input roles without a list. HTML type keywords are ASCII case-insensitive.
/// See [ARIA in HTML §4](https://www.w3.org/TR/html-aria/#el-input-text).
fn input_role(kind: Option<&str>) -> Option<&'static str> {
    let lower;
    let kind = match kind {
        Some(v) if v.bytes().any(|b| b.is_ascii_uppercase()) => {
            lower = v.to_ascii_lowercase();
            Some(lower.as_str())
        }
        other => other,
    };
    match kind {
        Some("button") | Some("image") | Some("reset") | Some("submit") => Some("button"),
        Some("checkbox") => Some("checkbox"),
        Some("radio") => Some("radio"),
        Some("range") => Some("slider"),
        Some("number") => Some("spinbutton"),
        Some("search") => Some("searchbox"),
        Some("email") | Some("tel") | Some("text") | Some("url") | None => Some("textbox"),
        Some("hidden") => None, // not exposed to accessibility tree
        _ => None,
    }
}

/// Native alternatives for common roles, following the [ARIA in HTML author requirements](https://www.w3.org/TR/html-aria/#rules-wd).
fn native_element_for_role(role: &str) -> Option<&'static str> {
    match role {
        "button" => Some("<button>"),
        "link" => Some("<a href>"),
        "heading" => Some("<h1>–<h6>"),
        "list" => Some("<ul> or <ol>"),
        "listitem" => Some("<li>"),
        "navigation" => Some("<nav>"),
        "main" => Some("<main>"),
        "complementary" => Some("<aside>"),
        "banner" => Some("<header>"),
        "contentinfo" => Some("<footer>"),
        "search" => Some("<search>"),
        "textbox" => Some("<input> or <textarea>"),
        "checkbox" => Some("<input type=\"checkbox\">"),
        "radio" => Some("<input type=\"radio\">"),
        "img" => Some("<img>"),
        "table" => Some("<table>"),
        "row" => Some("<tr>"),
        "cell" => Some("<td>"),
        "progressbar" => Some("<progress>"),
        "slider" => Some("<input type=\"range\">"),
        _ => None,
    }
}

/// Check [roles and states (WCAG 4.1.2)](https://www.w3.org/TR/WCAG22/#name-role-value)
/// against [WAI-ARIA 1.2 §5.4](https://www.w3.org/TR/wai-aria-1.2/#role_definitions)
/// and the element restrictions in [ARIA in HTML §4](https://www.w3.org/TR/html-aria/#docconformance).
/// [Focus order (SC 2.4.3)](https://www.w3.org/TR/WCAG22/#focus-order) and
/// [keyboard access (SC 2.1.1)](https://www.w3.org/TR/WCAG22/#keyboard) also
/// depend on the rendered page.
fn validate_a11y(
    el: &Element,
    tag: &str,
    attrs: &ElementAttrs,
    span: proc_macro2::Span,
    errors: &mut BoundedDiagnostics<'_, syn::Error>,
    warnings: &mut BoundedDiagnostics<'_, Warning>,
) {
    if errors.exhausted() {
        return;
    }
    // Opt-out: `<div _a11y_ok ...>` skips a11y validation for this
    // element. The attribute is stripped from the emitted HTML by
    // `render_static_element`. Use only when mirroring external
    // markup byte-for-byte (e.g., the eBay SRP demo's
    // `<div role="heading">` which intentionally tracks eBay's
    // production output rather than authoring fresh accessible
    // markup); for newly authored elements, fix the underlying
    // accessibility issue instead.
    //
    // The `ElementAttrs` constructor normalizes `_` → `-` for
    // attribute names (HTML convention), so the source-level
    // `_a11y_ok` is stored as `-a11y-ok`. The leading dash is
    // intentional: HTML attribute names can't start with `-`, so
    // the form is unambiguously a framework opt-out.
    if attrs.has("-a11y-ok") {
        return;
    }

    // -------------------------------------------------------------------
    // P0: ARIA role validation
    // -------------------------------------------------------------------
    if let Some((role_value, span)) = attrs.static_value_and_span("role") {
        // A later concrete fallback can serve browsers that do not know
        // the first token. Authors still must not use abstract roles.
        let recognized = accessibility::first_recognized_role(role_value);
        for role in role_value.split_ascii_whitespace() {
            if errors.exhausted() {
                return;
            }
            if ABSTRACT_ARIA_ROLES
                .iter()
                .any(|r| r.eq_ignore_ascii_case(role))
            {
                errors.push(syn::Error::new(
                    span,
                    diagnostic(
                        &format!("a11y: \"{role}\" is an abstract ARIA role and cannot be used in content"),
                        "abstract roles exist only as base concepts for the ARIA taxonomy — they are never valid on an element",
                        "use a concrete role instead (e.g., \"button\", \"checkbox\", \"slider\")",
                        "WAI-ARIA 1.2 §5.4",
                    ),
                ));
            } else if recognized.is_none() {
                // Match beyond a shared namespace prefix. Otherwise the
                // first suggestion for a mistyped doc-chapter is document.
                let role_lower = role.to_ascii_lowercase();
                let width = ["doc-", "graphics-"]
                    .iter()
                    .find(|prefix| role_lower.starts_with(**prefix))
                    .map_or(3, |prefix| prefix.len() + 3);
                let suggestion = VALID_ARIA_ROLES
                    .iter()
                    .chain(EXTENDED_ARIA_ROLES)
                    .filter(|r| similar_prefix(&role_lower, r, width))
                    .take(3)
                    .map(|r| format!("\"{r}\""))
                    .collect::<Vec<_>>();
                let hint = if suggestion.is_empty() {
                    String::new()
                } else {
                    format!(" Did you mean {}?", suggestion.join(", "))
                };
                errors.push(syn::Error::new(
                    span,
                    diagnostic(
                        &format!("a11y: \"{role}\" is not a valid ARIA role"),
                        "screen readers rely on valid roles to convey element semantics — an unrecognized role is ignored",
                        &format!("use a concrete ARIA role or supply a recognized fallback.{hint}"),
                        "WAI-ARIA 1.2 §5.4",
                    ),
                ));
            }
        }

        // P1: Required ARIA attributes per role
        let first_role = recognized.unwrap_or("");
        if let Some(required) = required_aria_attrs_for_role(first_role) {
            for req_attr in required {
                if errors.exhausted() {
                    return;
                }
                if !native_state(tag, attrs, req_attr)
                    && (!attrs.has(req_attr)
                        || attrs.static_value(req_attr).is_some_and(|v| {
                            v.trim_ascii().is_empty()
                                || (matches!(
                                    *req_attr,
                                    "aria-expanded" | "aria-selected" | "aria-checked"
                                ) && v.eq_ignore_ascii_case("undefined"))
                        }))
                {
                    errors.push(syn::Error::new(
                        span,
                        diagnostic(
                            &format!("a11y: role=\"{first_role}\" requires the `{req_attr}` attribute"),
                            &format!("assistive technology uses this attribute to convey the widget's state — without it, the {first_role} appears broken to screen reader users"),
                            &format!("add {req_attr}=\"...\" with the appropriate value"),
                            "WAI-ARIA 1.2 §5.4",
                        ),
                    ));
                }
            }
        }
        // separator only requires aria-valuenow when focusable (has tabindex)
        if first_role == "separator" && attrs.has("tabindex") && !attrs.has("aria-valuenow") {
            errors.push(syn::Error::new(
                span,
                diagnostic(
                    "a11y: focusable role=\"separator\" (has tabindex) requires the `aria-valuenow` attribute",
                    "a focusable separator acts as a splitter/resize handle — assistive technology needs aria-valuenow to convey the current position",
                    "add aria-valuenow=\"...\" or remove tabindex if this is a static divider",
                    "WAI-ARIA 1.2 §5.4",
                ),
            ));
        }

        // P2: Redundant role — explicit role matches implicit role
        if let Some(implicit) = implicit_role(tag, attrs) {
            if role_value == implicit {
                warnings.push(emit_warning(
                    span,
                    &format!("a11y: redundant role={role_value} on {tag}"),
                    &warning_message(
                        &format!("a11y: <{tag} role=\"{role_value}\"> is redundant"),
                        "remove the role attribute",
                        "HTML-AAM 1.0",
                    ),
                ));
            }
        }

        // A composite graphic can be made of several elements, such as
        // bars in a chart. Replacing the container with a void <img>
        // would discard the drawing. It still needs an accessible name.
        // https://www.w3.org/TR/wai-aria-1.2/#img
        let composite_image = first_role == "img" && !el.children.is_empty();
        if matches!(tag, "div" | "span") && !composite_image {
            if let Some(native) = native_element_for_role(first_role) {
                warnings.push(emit_warning(
                    span,
                    &format!("a11y: prefer {native} over {tag} role={first_role}"),
                    &warning_message(
                        &format!("a11y: prefer {native} over <{tag} role=\"{first_role}\">"),
                        &format!("replace <{tag} role=\"{first_role}\"> with {native}"),
                        "WCAG 4.1.2",
                    ),
                ));
            }
        }
    }
    if errors.exhausted() {
        return;
    }

    // -------------------------------------------------------------------
    // P0: ARIA attribute names
    // P1: ARIA attribute values
    // -------------------------------------------------------------------
    for attr in &el.attrs {
        if errors.exhausted() {
            return;
        }
        let (attr_name, static_val) = match attr {
            Attribute::Static { name, value } => (
                name.as_markup_str().to_ascii_lowercase(),
                Some(value.value()),
            ),
            Attribute::Dynamic { name, .. } => (name.as_markup_str().to_ascii_lowercase(), None),
            Attribute::Bool { name } => (name.as_markup_str().to_ascii_lowercase(), None),
        };

        if let Some(aria_suffix) = attr_name.strip_prefix("aria-") {
            // Validate attribute name
            if !VALID_ARIA_ATTRS.contains(&aria_suffix) {
                // Try to suggest a close match
                let suggestion = VALID_ARIA_ATTRS
                    .iter()
                    .filter(|a| similar_prefix(aria_suffix, a, 4))
                    .take(3)
                    .map(|a| format!("\"aria-{a}\""))
                    .collect::<Vec<_>>();
                let hint = if suggestion.is_empty() {
                    String::new()
                } else {
                    format!(" Did you mean {}?", suggestion.join(", "))
                };
                let attr_span = match attr {
                    Attribute::Static { name, .. }
                    | Attribute::Dynamic { name, .. }
                    | Attribute::Bool { name } => name.span(),
                };
                errors.push(syn::Error::new(
                    attr_span,
                    diagnostic(
                        &format!("a11y: \"aria-{aria_suffix}\" is not a valid ARIA attribute"),
                        "ARIA defines 48 attributes — using an invalid one has no effect and may indicate a typo",
                        &format!("check the attribute name for typos.{hint}"),
                        "WAI-ARIA 1.2 §6",
                    ),
                ));
            }

            // Validate enumerated values (only for static attributes)
            if let Some(value) = &static_val {
                let attr_span = match attr {
                    Attribute::Static { value, .. } => value.span(),
                    _ => span,
                };
                if let Some(help) = aria_constraint(aria_suffix, value, attrs) {
                    errors.push(syn::Error::new(
                        attr_span,
                        format!("a11y: invalid aria-{aria_suffix} value \"{value}\". {help} (WAI-ARIA 1.2 §6)"),
                    ));
                }
                if let Some(valid_values) = valid_aria_values(aria_suffix) {
                    if !valid_aria_tokens(aria_suffix, value, valid_values) {
                        let options = valid_values.join(", ");
                        errors.push(syn::Error::new(
                            attr_span,
                            diagnostic(
                                &format!(
                                    "a11y: \"{value}\" is not a valid value for aria-{aria_suffix}"
                                ),
                                "screen readers may ignore or misinterpret an invalid value",
                                &format!("use one of the valid values: {options}"),
                                "WAI-ARIA 1.2 §6.2",
                            ),
                        ));
                    }
                }
            }
        }
    }
    if errors.exhausted() {
        return;
    }

    // -------------------------------------------------------------------
    // P2: ARIA prohibited on certain elements
    // -------------------------------------------------------------------
    if ARIA_PROHIBITED_ELEMENTS.contains(&tag) {
        let has_role = attrs.has("role");
        let has_aria = attrs.names.iter().any(|n| n.starts_with("aria-"));

        if has_role || has_aria {
            errors.push(syn::Error::new(
                span,
                diagnostic(
                    &format!("a11y: <{tag}> does not allow ARIA roles or attributes"),
                    "this element is not exposed to the accessibility tree, so ARIA attributes have no effect and indicate a structural error",
                    "remove the role and aria-* attributes from this element",
                    "ARIA in HTML §4",
                ),
            ));
        }
    }
    if errors.exhausted() {
        return;
    }

    // -------------------------------------------------------------------
    // Positive order is a review hint under WCAG 2.4.3, not a failure by itself.
    // https://www.w3.org/TR/WCAG22/#focus-order
    // -------------------------------------------------------------------
    if let Some((tabindex_str, span)) = attrs.static_value_and_span("tabindex") {
        if let Ok(tabindex) = tabindex_str.parse::<i32>() {
            if tabindex > 0 {
                warnings.push(emit_warning(
                    span,
                    &format!("a11y: tabindex={tabindex} overrides tab order"),
                    &warning_message(
                        &format!("a11y: tabindex=\"{tabindex}\" overrides the natural document tab order"),
                        "use tabindex=\"0\" to add to natural order, or tabindex=\"-1\" for programmatic focus only",
                        "WCAG 2.4.3",
                    ),
                ));
                if errors.exhausted() {
                    return;
                }
            }
            // Non-interactive element with tabindex="0" but no role
            if tabindex == 0 && !is_always_interactive(tag) && !attrs.has("role") {
                match tag {
                    "a" if attrs.has("href") => {} // already interactive
                    "input" | "select" | "textarea" | "button" | "summary" => {}
                    // Native cells and rows already have roles, including in a
                    // grid with roving tabindex. Check click handling separately.
                    "td" | "th" | "tr" => {}
                    "pre" => {} // Keyboard access to a scrollable code sample.
                    _ => {
                        warnings.push(emit_warning(
                            span,
                            &format!("a11y: {tag} has tabindex=0 but no role"),
                            &warning_message(
                                &format!("a11y: <{tag}> has tabindex=\"0\" but no ARIA role"),
                                "add role=\"button\", role=\"link\", or another appropriate role",
                                "WCAG 4.1.2",
                            ),
                        ));
                    }
                }
            }
        }
    }

    // -------------------------------------------------------------------
    // WCAG 3.1.1 https://www.w3.org/TR/WCAG22/#language-of-page
    // HTML defines the empty string as an unknown language.
    // https://html.spec.whatwg.org/multipage/dom.html#attr-lang
    // -------------------------------------------------------------------
    if tag == "html"
        && (!attrs.has("lang")
            || attrs
                .static_value("lang")
                .is_some_and(|v| !plausible_language_tag(v)))
    {
        warnings.push(emit_warning(
            attrs
                .static_value_and_span("lang")
                .map_or(span, |(_, value)| value),
            "a11y: missing or malformed html language",
            &warning_message(
                "a11y: <html> needs a valid language tag in `lang`",
                "add lang=\"en\" (or the appropriate BCP 47 language tag)",
                "WCAG 3.1.1",
            ),
        ));
        if errors.exhausted() {
            return;
        }
    } else if tag != "html" {
        // HTML permits lang="" to mark an unknown language. A declared
        // language change still needs a usable BCP 47 tag for pronunciation.
        // https://www.w3.org/TR/WCAG22/#language-of-parts
        if let Some((lang, span)) = attrs.static_value_and_span("lang") {
            if !lang.is_empty() && !plausible_language_tag(lang) {
                warnings.push(emit_warning(
                    span,
                    "a11y: malformed language of a passage",
                    &warning_message(
                        "a11y: malformed `lang` on this passage",
                        "use a BCP 47 language tag such as lang=\"pt-BR\"",
                        "WCAG 3.1.2, RFC 5646 §2.1",
                    ),
                ));
            }
        }
    }

    // -------------------------------------------------------------------
    // Advisory only. Access keys can conflict with user-agent shortcuts.
    // https://html.spec.whatwg.org/multipage/interaction.html#the-accesskey-attribute
    // -------------------------------------------------------------------
    if attrs.has("accesskey") {
        warnings.push(emit_warning(
            attrs
                .static_value_and_span("accesskey")
                .map_or(span, |(_, value)| value),
            &format!("a11y: {tag} uses accesskey"),
            &warning_message(
                &format!("a11y: <{tag}> uses the `accesskey` attribute"),
                "check for conflicts with browser and assistive technology shortcuts",
                "HTML accesskey",
            ),
        ));
    }
}

// ===========================================================================
// Performance hints (detect allocations in the render hot path)
// ===========================================================================

/// Check if an expression is wrapped in `perf_ok(...)` — suppresses perf hints.
#[cfg(not(feature = "no-perf-hints"))]
fn is_perf_suppressed(expr: &Expr) -> bool {
    if let Expr::Call(call) = expr {
        if let Expr::Path(path) = call.func.as_ref() {
            if let Some(seg) = path.path.segments.last() {
                return seg.ident == "perf_ok";
            }
        }
    }
    false
}

/// Emit a perf warning at the given expression span.
#[cfg(not(feature = "no-perf-hints"))]
fn perf_warn(
    warnings: &mut BoundedDiagnostics<'_, Warning>,
    span: proc_macro2::Span,
    title: &str,
    _note: &str,
    help: &str,
) {
    if warnings.exhausted() {
        return;
    }
    let msg = format!(
        "perf: {title}\nhelp: {help}\nnote: wrap in perf_ok() to suppress if intentional (https://proa.so/docs/guides/performance)"
    );
    warnings.push(emit_warning(span, &format!("perf: {title}"), &msg));
}

/// Check an expression for common allocation patterns.
#[cfg(not(feature = "no-perf-hints"))]
fn check_expr_perf(
    expr: &Expr,
    span: proc_macro2::Span,
    warnings: &mut BoundedDiagnostics<'_, Warning>,
) {
    if warnings.exhausted() || is_perf_suppressed(expr) {
        return;
    }

    match expr {
        // format!() — always allocates a String
        Expr::Macro(m) => {
            if let Some(seg) = m.mac.path.segments.last() {
                let name = seg.ident.to_string();
                if name == "format" {
                    perf_warn(
                        warnings,
                        span,
                        "format!() inside html! allocates a String on every render",
                        "this creates a heap allocation in the render hot path",
                        "for text content, use inline segments: \"$\"{price}\" / night\" — \
                         for attributes, pre-compute the value before rendering",
                    );
                } else if name == "vec" {
                    perf_warn(
                        warnings,
                        span,
                        "vec![] inside html! allocates a Vec on every render",
                        "heap-allocates a vector in the render hot path",
                        "use a const array or slice: &[1, 2, 3] instead of vec![1, 2, 3]",
                    );
                }
            }
        }

        // .to_string(), .to_owned(), .join(), .collect()
        Expr::MethodCall(m) => {
            let method = m.method.to_string();
            let span = m.method.span();
            match method.as_str() {
                "to_string" => perf_warn(
                    warnings,
                    span,
                    ".to_string() inside html! allocates a String on every render",
                    "primitives (integers, floats) implement WebRender directly — \
                     no conversion to String needed",
                    "remove .to_string() and pass the value directly: {count} not {count.to_string()}",
                ),
                "to_owned" => perf_warn(
                    warnings,
                    span,
                    ".to_owned() inside html! clones into a new String on every render",
                    "&str implements WebRender directly — cloning to String is unnecessary",
                    "use the &str directly: {name} not {name.to_owned()}",
                ),
                "join" => perf_warn(
                    warnings,
                    span,
                    ".join() inside html! collects into a String on every render",
                    "allocates a String to concatenate the elements",
                    "use a template for loop with a renderable final expression to write each element directly to the buffer",
                ),
                "collect" => perf_warn(
                    warnings,
                    span,
                    ".collect() inside html! allocates a collection on every render",
                    "creates a heap-allocated Vec (or similar) in the render hot path",
                    "iterate the original iterator directly instead of collecting first",
                ),
                _ => {}
            }
        }

        // String::from()
        Expr::Call(call) => {
            if let Expr::Path(path) = call.func.as_ref() {
                let segs: Vec<_> = path
                    .path
                    .segments
                    .iter()
                    .map(|s| s.ident.to_string())
                    .collect();
                if segs == ["String", "from"] {
                    perf_warn(
                        warnings,
                        span,
                        "String::from() inside html! allocates on every render",
                        "creates a heap-allocated String from a &str",
                        "use the &str directly — &str implements WebRender",
                    );
                }
            }
        }

        // String literal in block position: {"literal"} instead of "literal"
        Expr::Lit(lit) => {
            if matches!(lit.lit, syn::Lit::Str(_)) {
                perf_warn(
                    warnings,
                    span,
                    "string literal in {\"...\"} is runtime-escaped — use a text node instead",
                    "a string literal in braces triggers runtime escape scanning, \
                     but a bare text node \"...\" is escaped at compile time and \
                     compiled into the static byte run",
                    "change {\"text\"} to \"text\" (remove the braces)",
                );
            }
        }

        _ => {}
    }
}

/// Validate performance hints for an element's children and attributes.
#[cfg(not(feature = "no-perf-hints"))]
fn validate_perf_hints(el: &Element, warnings: &mut BoundedDiagnostics<'_, Warning>) {
    if warnings.exhausted() {
        return;
    }
    // Phase 1: Check child expressions
    for child in &el.children {
        if warnings.exhausted() {
            return;
        }
        if let Node::Block(expr) = child {
            check_expr_perf(expr, expr.span(), warnings);
        }
    }

    // Phase 2: Check dynamic attribute values
    for attr in &el.attrs {
        if warnings.exhausted() {
            return;
        }
        if let Attribute::Dynamic { value, .. } = attr {
            let value_span = value.span();
            // String literal in dynamic attribute: class={"value"} instead of class="value"
            if !is_perf_suppressed(value) {
                if let Expr::Lit(lit) = value.as_ref() {
                    if matches!(lit.lit, syn::Lit::Str(_)) {
                        perf_warn(
                            warnings,
                            value_span,
                            "dynamic attribute with a literal value breaks static consolidation",
                            "class={\"value\"} triggers a runtime attribute write, \
                             but class=\"value\" is compiled into the static byte run at zero cost",
                            "change attr={\"value\"} to attr=\"value\" (remove the braces)",
                        );
                    }
                }
            }

            // Also check for format!(), .to_string(), etc. in attribute values
            check_expr_perf(value, value_span, warnings);
        }
    }
}

/// Check if a node is fully static (can be rendered at compile time)
pub fn is_static_node(node: &Node) -> bool {
    match node {
        // Text literals are always static - we can escape them at compile time
        Node::Text(_) => true,
        Node::Element(el) => is_static_element(el),
        Node::Block(_) => false, // Expressions are never static
        Node::Fragment(children) => children.iter().all(is_static_node),
        Node::Doctype(_) | Node::XmlDeclaration(_) => true,
    }
}

/// Check if an element is fully static
fn is_static_element(el: &Element) -> bool {
    // All attributes must be static (literal values, not expressions)
    // We can escape attribute values at compile time
    let attrs_static = el
        .attrs
        .iter()
        .all(|attr| matches!(attr, Attribute::Static { .. } | Attribute::Bool { .. }));

    if !attrs_static {
        return false;
    }

    // All children must be static
    el.children.iter().all(is_static_node)
}

/// Escape text for HTML content at compile time
pub fn escape_text_compile_time(s: &str, out: &mut String, dialect: MarkupDialect) {
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '\u{00A0}' if dialect == MarkupDialect::Html => out.push_str("&nbsp;"),
            '\0' if dialect == MarkupDialect::Html => out.push('\u{FFFD}'),
            '\0' => debug_assert!(
                false,
                "xml! static validation should reject U+0000 before codegen"
            ),
            _ => out.push(c),
        }
    }
}

/// Escape text for attribute values at compile time
pub fn escape_attr_compile_time(s: &str, out: &mut String, dialect: MarkupDialect) {
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            '\u{00A0}' if dialect == MarkupDialect::Html => out.push_str("&nbsp;"),
            '\0' if dialect == MarkupDialect::Html => out.push('\u{FFFD}'),
            '\0' => debug_assert!(
                false,
                "xml! static validation should reject U+0000 before codegen"
            ),
            _ => out.push(c),
        }
    }
}

/// Render a static node to a string (at macro expansion time)
pub fn render_static_node(node: &Node, out: &mut String, dialect: MarkupDialect) {
    match node {
        Node::Text(lit) => {
            // Escape text at compile time
            escape_text_compile_time(&lit.value(), out, dialect);
        }
        Node::Element(el) => {
            render_static_element(el, out, dialect);
        }
        Node::Fragment(children) => {
            for child in children {
                render_static_node(child, out, dialect);
            }
        }
        Node::Doctype(content) => {
            out.push_str(content);
            if dialect == MarkupDialect::Html {
                out.push_str(PROA_DOCTYPE_MARKER);
            }
        }
        Node::XmlDeclaration(declaration) => {
            write!(out, "{declaration}").expect("writing XML declaration to String cannot fail");
        }
        Node::Block(_) => unreachable!("Block nodes are not static"),
    }
}

/// What action to take for reverse-tabnabbing defence on an `<a target="_blank">`.
///
/// Prevents reverse tabnabbing: when `target="_blank"` opens a new window, the
/// opened page can access `window.opener` and redirect the original tab to a
/// phishing page. `noopener` severs that reference; `noreferrer` additionally
/// strips the Referer header.
///
/// Modern browsers (HTML spec PR #6188, 2021) default to noopener, but linters
/// (eslint-plugin-react, axe-core) still flag it and older browsers lack the default.
///
/// Reference: OWASP HTML5 Security Cheat Sheet — Tabnabbing
/// <https://cheatsheetseries.owasp.org/cheatsheets/HTML5_Security_Cheat_Sheet.html#tabnabbing>
enum NoopenerAction {
    /// No action needed (not `<a target="_blank">`, dynamic attrs, or already has `noopener`).
    None,
    /// No `rel` attribute present — inject `rel="noopener noreferrer"`.
    Inject,
    /// A static `rel` exists but lacks `noopener` — append ` noopener noreferrer` to its value.
    /// Contains the existing `rel` value.
    Merge(String),
}

fn noopener_rel_action(tag: &str, attrs: &[Attribute]) -> NoopenerAction {
    if tag != "a" {
        return NoopenerAction::None;
    }
    let mut has_target_blank = false;
    let mut existing_rel: Option<String> = None;
    for attr in attrs {
        match attr {
            Attribute::Static { name, value } => {
                let n = name.to_string().replace('_', "-");
                if n == "target" && value.value() == "_blank" {
                    has_target_blank = true;
                } else if n == "rel" {
                    let v = value.value();
                    if v.to_ascii_lowercase().contains("noopener") {
                        // Already has noopener — nothing to do.
                        return NoopenerAction::None;
                    }
                    existing_rel = Some(v);
                }
            }
            Attribute::Dynamic { name, .. } => {
                let n = name.to_string().replace('_', "-");
                // If target or rel is dynamic, we can't decide at compile time —
                // fall back to the runtime check in elem.rs.
                if n == "target" || n == "rel" {
                    return NoopenerAction::None;
                }
            }
            _ => {}
        }
    }
    if !has_target_blank {
        return NoopenerAction::None;
    }
    match existing_rel {
        None => NoopenerAction::Inject,
        Some(v) => NoopenerAction::Merge(v),
    }
}

/// Whether `attr` has the given name (after the parser's `_`→`-`
/// flattening). Used to detect framework opt-out attrs (e.g.
/// `_a11y_ok`) that must be filtered before HTML emission. Compare
/// `want` in either underscore or dashed form; both forms are
/// normalized to dashed before matching.
fn attr_name_is(attr: &Attribute, want: &str) -> bool {
    let name = match attr {
        Attribute::Static { name, .. }
        | Attribute::Dynamic { name, .. }
        | Attribute::Bool { name } => name.to_string(),
    };
    name.replace('_', "-") == want.replace('_', "-")
}

/// Render a static element to a string
// proa-perf-ok(scope): this IS the template system's compile-time static renderer (pre-escaped runs)
fn render_static_element(el: &Element, out: &mut String, dialect: MarkupDialect) {
    // Use `tag_str()` so hyphenated custom-element tags (`rsjs-island`)
    // round-trip into the emitted HTML with their dash intact; the parser
    // stores them with `-` flattened to `_`.
    let tag = dialect.emitted_tag(el);

    out.push('<');
    out.push_str(&tag);

    // Reverse tabnabbing defense — see noopener_rel_action() for OWASP reference.
    // When merging, skip the existing `rel` attr here and write the merged value below.
    let noopener = if dialect == MarkupDialect::Html {
        noopener_rel_action(&tag, &el.attrs)
    } else {
        NoopenerAction::None
    };
    let skip_rel = matches!(noopener, NoopenerAction::Merge(_));
    for attr in &el.attrs {
        // Strip the `_a11y_ok` opt-out attribute from output. Its
        // only purpose is to silence `validate_a11y`; it must not
        // reach the rendered HTML.
        if dialect == MarkupDialect::Html && attr_name_is(attr, "_a11y_ok") {
            continue;
        }
        if skip_rel {
            if let Attribute::Static { name, .. } = attr {
                if name.to_string().replace('_', "-") == "rel" {
                    continue;
                }
            }
        }
        render_static_attr(attr, out, dialect);
    }

    match noopener {
        NoopenerAction::None => {}
        NoopenerAction::Inject => {
            out.push_str(" rel=\"noopener noreferrer\"");
        }
        NoopenerAction::Merge(existing) => {
            out.push_str(" rel=\"");
            escape_attr_compile_time(&existing, out, dialect);
            out.push_str(" noopener noreferrer\"");
        }
    }

    if finish_start_tag(el, &tag, dialect, out) {
        for child in &el.children {
            render_static_node(child, out, dialect);
        }
        out.push_str("</");
        out.push_str(&tag);
        out.push('>');
    }
}

/// Finish a start tag and return whether children and an end tag follow.
/// A DSL slash means “no children”. In [HTML §13.1.2.1](https://html.spec.whatwg.org/multipage/syntax.html#start-tags)
/// the slash cannot close a normal element. Omitting `</div>` after an
/// empty `aria-hidden` overlay hides its following siblings from assistive
/// technology and can trap focus ([WCAG 2.1.2](https://www.w3.org/TR/WCAG22/#no-keyboard-trap)).
fn finish_start_tag(el: &Element, tag: &str, dialect: MarkupDialect, out: &mut String) -> bool {
    if el.self_closing
        && (dialect == MarkupDialect::Xml || crate::parse::is_svg_leaf(el.name.as_markup_str()))
    {
        out.push_str("/>");
        return false;
    }
    out.push('>');
    if emits_textarea_newline(tag, el, dialect) {
        out.push('\n');
    }
    !el.self_closing || dialect == MarkupDialect::Xml || !crate::parse::is_html_void_element(tag)
}

/// Render a static attribute to a string
fn render_static_attr(attr: &Attribute, out: &mut String, dialect: MarkupDialect) {
    match attr {
        Attribute::Static { name, value } => {
            let attr_name = dialect.attr_name(name);
            out.push(' ');
            out.push_str(&attr_name);
            out.push_str("=\"");
            // Escape attribute value at compile time
            escape_attr_compile_time(&value.value(), out, dialect);
            out.push('"');
        }
        Attribute::Bool { name } => {
            let attr_name = dialect.attr_name(name);
            out.push_str(&dialect.bool_attr_bytes(&attr_name));
        }
        Attribute::Dynamic { .. } => unreachable!("Dynamic attributes are not static"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parse::HtmlRoot;

    #[test]
    fn dynamic_rcdata_is_accepted_while_raw_text_warnings_remain() {
        // Escapable raw text decodes entities, so an escaped value is exact.
        for source in [
            "<title>{value}</title>",
            r#"<textarea aria-label="Notes">{value}</textarea>"#,
        ] {
            let root: HtmlRoot = syn::parse_str(source).unwrap();
            let validation = validate(&root);
            assert!(validation.errors.is_empty(), "{source}");
            assert!(validation.warnings.is_empty(), "{source}");
        }
        // Raw text does not, so the reader would see `&lt;` and `&amp;`.
        for tag in ["xmp", "noscript", "noframes"] {
            let root: HtmlRoot = syn::parse_str(&format!("<{tag}>{{value}}</{tag}>")).unwrap();
            let validation = validate(&root);
            assert!(validation.errors.is_empty());
            assert!(
                validation
                    .warnings
                    .iter()
                    .any(|w| w.title == "raw-text element dynamic interpolation"
                        && w.message.contains("raw_text_ok")),
                "{tag}: {:?}",
                validation.warnings
            );
        }
    }

    #[test]
    fn compiler_hints_separate_the_fix_from_the_problem() {
        for source in [
            r#"<img src="logo.svg" />"#,
            r#"<div tabindex="2">"Item"</div>"#,
            "<div style={theme}></div>",
            "<p onclick={handler}>\"Open\"</p>",
            "<script>{code}</script>",
            "<iframe srcdoc={body}></iframe>",
            "<pre><xmp>{raw}</xmp></pre>",
            "<div>\n<p>\"Child\"</p>\n</div>",
        ] {
            let root: HtmlRoot = syn::parse_str(source).unwrap();
            let warnings = validate(&root).warnings;
            assert!(!warnings.is_empty(), "{source}");
            for warning in warnings {
                let (problem, help) = warning
                    .message
                    .split_once("\nhelp: ")
                    .unwrap_or_else(|| panic!("{source}: {warning:?}"));
                assert!(!problem.is_empty() && !help.is_empty(), "{source}");
            }
        }
    }

    #[test]
    fn long_unicode_expression_does_not_panic_while_building_a_warning() {
        // The byte budget for a preview can end inside a multibyte scalar.
        let source = r#"<script>{"VALUE"}</script>"#.replace("VALUE", &"界".repeat(30));
        let root: HtmlRoot = syn::parse_str(&source).unwrap();
        let validation = validate(&root);
        let warning = validation
            .warnings
            .iter()
            .find(|w| w.title.contains("script/style"))
            .unwrap();
        assert!(warning.message.contains("界..."));
        assert_eq!(warning.span.start().column, "<script>{".len());
    }

    #[test]
    fn indentation_warning_for_unindented_child_element() {
        let root: HtmlRoot = syn::parse_str(
            r#"<div>
<span>"x"</span>
</div>"#,
        )
        .unwrap();

        assert!(validate(&root)
            .warnings
            .iter()
            .any(|w| w.title == "format: nested markup indentation"));
    }

    #[test]
    fn indentation_allows_child_element_indented_past_parent() {
        let root: HtmlRoot = syn::parse_str(
            r#"<div>
    <span>"x"</span>
</div>"#,
        )
        .unwrap();

        assert!(!validate(&root)
            .warnings
            .iter()
            .any(|w| w.title == "format: nested markup indentation"));
    }

    #[test]
    fn bounded_validation_caps_aggregate_diagnostics_and_stops() {
        let root: HtmlRoot =
            syn::parse_str(r#"<div><img/><img/><img/><img/><img/><img/><img/><img/></div>"#)
                .unwrap();

        let bounded = validate_bounded(&root, 1);

        assert!(bounded.limit_reached);
        assert_eq!(
            bounded.validation.errors.len() + bounded.validation.warnings.len(),
            1
        );

        let zero = validate_bounded(&root, 0);
        assert!(zero.limit_reached);
        assert!(zero.validation.errors.is_empty());
        assert!(zero.validation.warnings.is_empty());
    }

    #[cfg(not(feature = "no-perf-hints"))]
    #[test]
    fn perf_hint_anchors_to_expression_span_and_avoids_must_use_quick_fix() {
        let root: HtmlRoot =
            syn::parse_str(r#"<p class="kicker">{format!("SERVER {}", 2026)}</p>"#).unwrap();

        let validation = validate(&root);
        assert!(validation.errors.is_empty());
        assert_eq!(validation.warnings.len(), 1);
        let warning = &validation.warnings[0];
        assert!(
            warning
                .message
                .contains("https://proa.so/docs/guides/performance"),
            "{}",
            warning.message
        );
        // The offending expression starts at `format!(...)` (0-based column 19), not `<p` (column 1).
        assert_eq!(
            warning.span.start().column,
            19,
            "expected warning anchored on format!() expression, got {:?}",
            warning.span.start()
        );

        let tokens = warning.into_tokens().to_string();
        assert!(tokens.contains("deprecated"), "{tokens}");
        assert!(!tokens.contains("must_use"), "{tokens}");
    }
}
