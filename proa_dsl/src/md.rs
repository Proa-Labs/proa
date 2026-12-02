// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Shared semantic parser for raw and token-composed Markdown templates.
//!
//! The raw-template grammar has one lexical rule, identical at every depth:
//! text outside `{ ... }` is Markdown, and text inside is a Rust expression
//! parsed by `syn`. Control flow is therefore ordinary Rust (`if`, `for`,
//! `match`, ...) whose branches render their final expression, and Markdown
//! re-enters a branch only through a nested `md_sync!` / `md!` call. No word
//! is ever reserved in Markdown text, and a line means the same thing whether
//! it sits at the top level or inside a branch.
//!
//! Compiler code generation and source tooling consume these same nodes.
//! Raw expressions retain their authored literal ranges; token expressions
//! retain their ordinary Rust spans.

use proc_macro2::{Span, TokenStream, TokenTree};
use quote::{ToTokens, TokenStreamExt};
use std::ops::{Deref, Range};
use std::rc::Rc;
use syn::parse::{Parse, ParseStream};
use syn::spanned::Spanned;
use syn::{braced, Expr, LitStr};

mod code;
mod source;
mod syntax;

/// Location of an expression in authored source, before template dedenting.
#[derive(Clone, Debug)]
pub enum ExprLocation {
    /// Byte range in an unencoded template passed directly to `parse_tpl`.
    Decoded(Range<usize>),
    /// Byte range in the complete Rust literal token, including its delimiters.
    Literal { span: Span, range: Range<usize> },
    /// Ordinary Rust tokens, including named-argument values.
    Rust(Span),
}

/// A Rust expression together with its location in the authored template.
#[derive(Clone, Debug)]
pub struct TemplateExpr {
    pub expr: Expr,
    pub location: ExprLocation,
    source: Option<SlotSource>,
}

/// Where a slot's parsed text sits, so sub-expression spans can be mapped back
/// to the authored literal by tooling.
#[derive(Clone, Debug)]
struct SlotSource {
    /// Span of the whole parsed slot; sub-spans from the same parse join with it.
    whole: Span,
    /// Decoded template offset of the parsed text's first byte.
    origin: usize,
    len: usize,
    literal: Option<Rc<source::LiteralMap>>,
}

impl TemplateExpr {
    /// An expression written as ordinary Rust tokens, such as a named argument
    /// or a custom grammar's output. Its span is already a source location.
    pub fn rust(expr: Expr, span: Span) -> Self {
        Self {
            expr,
            location: ExprLocation::Rust(span),
            source: None,
        }
    }

    /// Locate a sub-expression of this slot in the authored template.
    ///
    /// `span` must belong to the same parse as `self.expr`: a span of one of its
    /// sub-expressions, or of tokens inside a nested macro call within it. This
    /// is how tooling points a diagnostic at an `if` condition or a `for`
    /// iterator rather than at the whole slot. Returns `None` when the span is
    /// not part of this slot, or when spans carry no location at all (inside a
    /// running proc macro).
    pub fn locate(&self, span: Span) -> Option<ExprLocation> {
        self.locate_token_range(span, 0..span.byte_range().len())
    }

    /// Map bytes within a token parsed from this slot (for example, a nested
    /// template literal). Compose this with enclosing slots to reach the file.
    pub fn locate_token_range(&self, span: Span, range: Range<usize>) -> Option<ExprLocation> {
        let source = self.source.as_ref()?;
        source.whole.join(span)?;
        let relative = span.byte_range();
        if range.start > range.end || range.end > relative.len() || relative.end > source.len {
            return None;
        }
        let decoded = source.origin + relative.start + range.start
            ..source.origin + relative.start + range.end;
        Some(match &source.literal {
            Some(literal) => literal.locate(decoded),
            None => ExprLocation::Decoded(decoded),
        })
    }

    fn attach(&mut self, literal: &Rc<source::LiteralMap>) {
        if let Some(source) = &mut self.source {
            source.literal = Some(Rc::clone(literal));
        }
    }
}

impl Deref for TemplateExpr {
    type Target = Expr;
    fn deref(&self) -> &Expr {
        &self.expr
    }
}

impl ToTokens for TemplateExpr {
    fn to_tokens(&self, tokens: &mut proc_macro2::TokenStream) {
        tokens.append_all(self.expr.to_token_stream());
    }
}

/// One node of a raw Markdown template.
///
/// Control flow is not a separate node kind: an `{if ...}` or `{for ...}` slot
/// is an [`Expr::If`] / [`Expr::ForLoop`] like any other slot expression, and
/// code generation lowers it through the control-flow lowering shared with the
/// HTML and XML macros.
#[derive(Clone, Debug)]
pub enum TplNode {
    Text(String),
    Expr(TemplateExpr),
}

/// Contextual rules derived from the Markdown surrounding one template slot.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MdSlotContext {
    /// True when the slot sits inside an inline Markdown construct (link/image,
    /// heading, emphasis, strikethrough, table cell) that rejects block children.
    pub inline: bool,
    /// True when the slot sits inside a Markdown link or image destination
    /// (`[label]({url})`, `![alt]({url})`, `[label](<{url}>)`), where runtime
    /// strings need URL-destination escaping rather than prose escaping.
    pub url_destination: bool,
}

/// Identify slots whose surrounding Markdown requires inline content or
/// URL-destination escaping.
/// Rust slots are opaque single values when resolving links, headings, inline
/// formatting (including GFM strikethrough), and table cells; their Rust layout
/// is not Markdown layout.
/// The returned entries follow expression order, without changing authored bytes.
pub fn slot_contexts(nodes: &[TplNode]) -> Vec<MdSlotContext> {
    use pulldown_cmark::{Event, LinkType, Options, Parser, Tag, TagEnd};

    let mut source = String::new();
    let mut slots = Vec::new();
    for node in nodes {
        match node {
            TplNode::Text(text) => source.push_str(text),
            TplNode::Expr(_) => {
                slots.push(source.len());
                source.push('x');
            }
        }
    }
    let mut contexts = vec![MdSlotContext::default(); slots.len()];
    if slots.is_empty() {
        return contexts;
    }

    let options = Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH;
    let mut active_links: Vec<(std::ops::Range<usize>, usize, bool)> = Vec::new();
    for (event, range) in Parser::new_ext(&source, options).into_offset_iter() {
        // Track the furthest byte consumed by child events inside each active
        // inline link/image so we know where its `[label]` ends before `](dest)`.
        if let Some((_, label_end, _)) = active_links.last_mut() {
            if !matches!(event, Event::End(TagEnd::Link | TagEnd::Image)) {
                *label_end = (*label_end).max(range.end);
            }
        }
        match event {
            Event::Start(Tag::Link { link_type, .. } | Tag::Image { link_type, .. }) => {
                for (slot, ctx) in slots.iter().zip(&mut contexts) {
                    ctx.inline |= range.contains(slot);
                }
                let is_inline = matches!(link_type, LinkType::Inline);
                let label_start = if source[range.start..].starts_with("![") {
                    range.start + 2
                } else {
                    range.start + 1
                };
                active_links.push((range, label_start.min(source.len()), is_inline));
            }
            Event::End(TagEnd::Link | TagEnd::Image) => {
                if let Some((link_range, label_end, is_inline)) = active_links.pop() {
                    if is_inline {
                        if let Some(dest_range) =
                            inline_link_destination_range(&source, &link_range, label_end)
                        {
                            for (slot, ctx) in slots.iter().zip(&mut contexts) {
                                if dest_range.contains(slot) {
                                    ctx.inline = true;
                                    ctx.url_destination = true;
                                }
                            }
                        }
                    }
                    if let Some((_, parent_label_end, _)) = active_links.last_mut() {
                        *parent_label_end = (*parent_label_end).max(link_range.end);
                    }
                }
            }
            Event::Start(
                Tag::Heading { .. }
                | Tag::Emphasis
                | Tag::Strong
                | Tag::Strikethrough
                | Tag::TableCell,
            ) => {
                for (slot, ctx) in slots.iter().zip(&mut contexts) {
                    ctx.inline |= range.contains(slot);
                }
            }
            _ => {}
        }
    }
    contexts
}

/// A link or image destination written in a Markdown template.
#[derive(Clone, Debug)]
pub struct LinkDestination {
    /// The destination URL. For an interpolated destination such as
    /// `public/{name}.svg`, only its static text before the first slot.
    pub text: String,
    /// Whether a `{...}` slot follows `text` inside the destination.
    pub interpolated: bool,
    /// Location of `text` in the authored literal, or of the link when the
    /// destination text cannot be found verbatim (for example a reference
    /// definition or a backslash escape).
    pub location: ExprLocation,
}

/// Link and image destinations in parsed template text, with the decoded byte
/// range of each destination's text (see [`LinkDestination`]).
///
/// `text_offsets` maps every byte of the concatenated `Text` nodes to the
/// decoded template (see [`parse_tpl_mapped`]). Links inside code are skipped,
/// as are destinations that begin with a slot, whose value the slot itself
/// carries.
fn located_link_destinations(
    nodes: &[TplNode],
    text_offsets: &[usize],
) -> Vec<(String, bool, Option<Range<usize>>)> {
    use pulldown_cmark::{Event, LinkType, Options, Parser, Tag, TagEnd};

    const SLOT_SENTINEL: char = '\u{E000}';
    let mut source = String::new();
    let mut offsets: Vec<Option<usize>> = Vec::new();
    let mut text_cursor = 0;
    for node in nodes {
        match node {
            TplNode::Text(text) => {
                source.push_str(text);
                offsets.extend((0..text.len()).map(|i| text_offsets.get(text_cursor + i).copied()));
                text_cursor += text.len();
            }
            TplNode::Expr(_) => {
                source.push(SLOT_SENTINEL);
                offsets.extend([None; SLOT_SENTINEL.len_utf8()]);
            }
        }
    }

    let options = Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH;
    // Open links: whole range, end of the label seen so far, inline, URL.
    let mut active: Vec<(Range<usize>, usize, bool, String)> = Vec::new();
    let mut destinations = Vec::new();
    for (event, range) in Parser::new_ext(&source, options).into_offset_iter() {
        // Child events extend the label; the destination follows its `](`.
        if let Some((_, label_end, _, _)) = active.last_mut() {
            if !matches!(event, Event::End(TagEnd::Link | TagEnd::Image)) {
                *label_end = (*label_end).max(range.end);
            }
        }
        match event {
            Event::Start(
                Tag::Link {
                    link_type,
                    dest_url,
                    ..
                }
                | Tag::Image {
                    link_type,
                    dest_url,
                    ..
                },
            ) => {
                let label_start = if source[range.start..].starts_with("![") {
                    range.start + 2
                } else {
                    range.start + 1
                };
                active.push((
                    range,
                    label_start.min(source.len()),
                    matches!(link_type, LinkType::Inline),
                    dest_url.into_string(),
                ));
            }
            Event::End(TagEnd::Link | TagEnd::Image) => {
                let Some((link, label_end, inline, url)) = active.pop() else {
                    continue;
                };
                if let Some((_, parent_label_end, _, _)) = active.last_mut() {
                    *parent_label_end = (*parent_label_end).max(link.end);
                }
                let (text, interpolated) = match url.find(SLOT_SENTINEL) {
                    Some(at) => (url[..at].to_string(), true),
                    None => (url, false),
                };
                if text.is_empty() {
                    continue;
                }
                let found = inline
                    .then(|| inline_link_destination_range(&source, &link, label_end))
                    .flatten()
                    .filter(|destination| source[destination.clone()].starts_with(&text))
                    .map(|destination| destination.start..destination.start + text.len())
                    .unwrap_or(link.start..link.start + 1);
                let decoded = offsets
                    .get(found.start)
                    .copied()
                    .flatten()
                    .zip(offsets.get(found.end - 1).copied().flatten())
                    .map(|(start, last)| start..last + 1);
                destinations.push((found.start, text, interpolated, decoded));
            }
            _ => {}
        }
    }
    // Links close inside out; report destinations in document order.
    destinations.sort_by_key(|(start, ..)| *start);
    destinations
        .into_iter()
        .map(|(_, text, interpolated, decoded)| (text, interpolated, decoded))
        .collect()
}

/// Locate the byte range of the URL destination inside an inline CommonMark
/// link or image `[label](dest)` / `[label](<dest>)` / `[label](dest "title")`.
fn inline_link_destination_range(
    source: &str,
    link_range: &std::ops::Range<usize>,
    label_end: usize,
) -> Option<std::ops::Range<usize>> {
    let bytes = source.as_bytes();
    let end = link_range.end.min(bytes.len());
    let mut i = label_end.clamp(link_range.start, end);
    // Advance to the closing `]` of the label, then require `(`.
    while i < end && bytes[i] != b']' {
        if bytes[i] == b'\\' && i + 1 < end {
            i += 2;
        } else {
            i += 1;
        }
    }
    if i + 1 >= end || bytes[i] != b']' || bytes[i + 1] != b'(' {
        return None;
    }
    i += 2;
    // Skip leading ASCII whitespace inside `(...)`.
    while i < end && matches!(bytes[i], b' ' | b'\t' | b'\r' | b'\n') {
        i += 1;
    }
    if i >= end {
        return None;
    }
    if bytes[i] == b'<' {
        let dest_start = i + 1;
        let mut j = dest_start;
        while j < end {
            if bytes[j] == b'\\' && j + 1 < end {
                j += 2;
            } else if bytes[j] == b'>' {
                return Some(dest_start..j);
            } else {
                j += 1;
            }
        }
        return None;
    }
    let dest_start = i;
    let mut j = dest_start;
    let mut paren_depth = 0usize;
    while j < end {
        match bytes[j] {
            b'\\' if j + 1 < end => j += 2,
            b' ' | b'\t' | b'\r' | b'\n' => break,
            b'(' => {
                paren_depth += 1;
                j += 1;
            }
            b')' => {
                if paren_depth == 0 {
                    break;
                }
                paren_depth -= 1;
                j += 1;
            }
            _ => j += 1,
        }
    }
    (j > dest_start).then_some(dest_start..j)
}

/// Identify slots whose surrounding Markdown requires inline content.
pub fn inline_slot_contexts(nodes: &[TplNode]) -> Vec<bool> {
    slot_contexts(nodes)
        .into_iter()
        .map(|ctx| ctx.inline)
        .collect()
}

// -- public entry --

/// One `name = expr` argument following the template literal, mirroring
/// `format!`'s named arguments.
#[derive(Clone, Debug)]
pub struct MdTemplateArg {
    pub name: syn::Ident,
    pub value: Expr,
}

/// Template-mode macro input: the Markdown literal plus optional named
/// arguments.
///
/// Named arguments exist for IDE ergonomics: an expression written as macro
/// tokens (`min = stats.min`) keeps its real source spans, so
/// go-to-definition, rename, and type diagnostics work on it — none of which
/// is possible for an expression parsed back out of the string's content.
#[derive(Clone, Debug)]
pub struct MdTemplateInput {
    pub lit: LitStr,
    pub args: Vec<MdTemplateArg>,
}

impl MdTemplateInput {
    /// Parse with the same layout and grammar used by the Markdown macros.
    /// Named arguments are ordinary bindings surrounding these nodes; they
    /// must not be substituted into expressions, which would capture locals.
    pub fn parse_nodes(&self) -> syn::Result<Vec<TplNode>> {
        for (index, arg) in self.args.iter().enumerate() {
            if self.args[..index]
                .iter()
                .any(|prior| prior.name == arg.name)
            {
                return Err(syn::Error::new(
                    arg.name.span(),
                    format!("duplicate named argument `{}`", arg.name),
                ));
            }
        }
        let source = source::MappedLiteral::new(&self.lit);
        let mut nodes =
            parse_tpl(&source.text).map_err(|message| syn::Error::new(self.lit.span(), message))?;
        source.map_nodes(&mut nodes, self.lit.span());
        Ok(nodes)
    }

    /// CommonMark link and image destinations written in the template, in
    /// document order, with their location in the authored literal. Links
    /// inside code spans or fenced blocks are skipped; see [`LinkDestination`]
    /// for destinations that interpolate slots.
    pub fn link_destinations(&self) -> syn::Result<Vec<LinkDestination>> {
        let source = source::MappedLiteral::new(&self.lit);
        let mut text_offsets = Vec::new();
        let nodes = parse_tpl_mapped(&source.text, Some(&mut text_offsets))
            .map_err(|message| syn::Error::new(self.lit.span(), message))?;
        let literal = source.literal_map(self.lit.span());
        Ok(located_link_destinations(&nodes, &text_offsets)
            .into_iter()
            .map(|(text, interpolated, decoded)| LinkDestination {
                text,
                interpolated,
                location: decoded.map_or(ExprLocation::Rust(self.lit.span()), |range| {
                    literal.locate(range)
                }),
            })
            .collect())
    }

    /// Bind argument values once, in source order, before rendering the nodes.
    /// A tuple evaluates every initializer in the caller's scope before any
    /// argument name is bound. Rust then handles shadowing, closures, nested
    /// macros, and ownership without a second implementation of its scopes.
    pub fn argument_binding(&self) -> Option<syn::Local> {
        if self.args.is_empty() {
            return None;
        }
        let names = self.args.iter().map(|arg| &arg.name);
        let values = self.args.iter().map(|arg| &arg.value);
        let syn::Stmt::Local(binding) = syn::parse_quote! (
            #[deny(unused_variables)]
            let (#(#names,)*) = (#(#values,)*);
        ) else {
            unreachable!()
        };
        Some(binding)
    }
}

impl Parse for MdTemplateInput {
    fn parse(input: ParseStream) -> syn::Result<Self> {
        let lit: LitStr = input.parse()?;
        let mut args = Vec::new();
        while !input.is_empty() {
            input.parse::<syn::Token![,]>()?;
            if input.is_empty() {
                break; // trailing comma
            }
            let name: syn::Ident = input.parse()?;
            input.parse::<syn::Token![=]>()?;
            let value: Expr = input.parse()?;
            args.push(MdTemplateArg { name, value });
        }
        Ok(MdTemplateInput { lit, args })
    }
}

/// Parse the body of `md!` or `md_sync!`, naming the macro in the diagnostic
/// when the tokens are not a string template.
///
/// The body is one string literal, optionally followed by `, name = value`
/// arguments. Anything else, including token composition such as
/// `{a} "x" {b}`, is rejected with [`template_shape_error`], so the compiler,
/// the linter, and the formatter report the same message.
pub fn parse_template_input(macro_name: &str, tokens: TokenStream) -> syn::Result<MdTemplateInput> {
    match syn::parse2::<MdTemplateInput>(tokens.clone()) {
        Ok(template) => Ok(template),
        Err(parse_error) => Err(template_shape_error(macro_name, &tokens).unwrap_or(parse_error)),
    }
}

/// Explain a body that is not a string template.
///
/// Returns `None` when the body starts with a string literal followed by a
/// comma or nothing: it is shaped like a template, so the ordinary parse error
/// for its named arguments is the more specific message.
pub fn template_shape_error(macro_name: &str, tokens: &TokenStream) -> Option<syn::Error> {
    let mut tokens = tokens.clone().into_iter();
    let Some(first) = tokens.next() else {
        return Some(syn::Error::new(
            Span::call_site(),
            format!(
                "`{macro_name}!` takes a string template; to render nothing, write `{macro_name}! {{ \"\" }}`"
            ),
        ));
    };
    let is_string = matches!(&first, TokenTree::Literal(_))
        && syn::parse2::<LitStr>(TokenStream::from(first.clone())).is_ok();
    if !is_string {
        let in_sequence = if macro_name == "md" {
            "render each value in turn: `a.render_md(cx).resolve().await?;`"
        } else {
            "use a tuple: `(a, b).render_md(cx)`"
        };
        return Some(syn::Error::new(
            first.span(),
            format!(
                "`{macro_name}!` takes a string template; write the Markdown and its `{{slots}}` inside one string, such as `{macro_name}! {{ \"**{{child}}**\" }}`. To render values in sequence without authoring Markdown, {in_sequence}"
            ),
        ));
    }
    match tokens.next() {
        None => None,
        Some(TokenTree::Punct(punct)) if punct.as_char() == ',' => None,
        Some(stray) => Some(syn::Error::new(
            stray.span(),
            format!(
                "unexpected tokens after the template string; `{macro_name}!` takes one string with its slots inside it, such as `{macro_name}! {{ \"**{{child}}**\" }}`, optionally followed by `, name = value` arguments"
            ),
        )),
    }
}

pub fn bare_ident(expr: &Expr) -> Option<&syn::Ident> {
    let Expr::Path(path) = expr else { return None };
    if path.attrs.is_empty() && path.qself.is_none() {
        path.path.get_ident()
    } else {
        None
    }
}

const CONTROL_HINT: &str = r#"

Text inside `{ ... }` is Rust, including the bodies of `if`, `for`, and `match`. A branch renders its final expression, so write Markdown there as a nested template: `{if ready { md_sync! { "**In stock**" } } else { "Backordered" }}`. Plain Markdown is never parsed inside a slot."#;

/// Parse a slot's Rust source, pointing authors who wrote Markdown inside a
/// control body at the nested-template form.
fn parse_slot(source: &str) -> Result<Expr, String> {
    syn::parse_str::<Expr>(source).map_err(|error| {
        let mut message = format!("bad expression `{source}`: {error}");
        let keyword = source.split(|c: char| !c.is_ascii_alphabetic()).next();
        if matches!(
            keyword,
            Some("if" | "for" | "match" | "while" | "loop" | "else")
        ) {
            message.push_str(CONTROL_HINT);
        }
        message
    })
}

/// Split a decoded template into Markdown text and Rust slot expressions.
///
/// Only four things are special in text: `{` opens a slot, `{{` and `}}` are
/// literal braces, and Markdown code blocks or inline code spans are copied
/// verbatim. A slot runs to the brace that balances its opener under Rust
/// lexical rules, so nested blocks, strings, and nested template literals
/// never need escaping.
pub fn parse_tpl(input: &str) -> Result<Vec<TplNode>, String> {
    parse_tpl_mapped(input, None)
}

/// [`parse_tpl`], optionally recording the `input` offset of every byte of the
/// returned `Text` nodes, concatenated in node order. `{{`/`}}` escapes make
/// text shorter than its source, so offsets are recorded per byte.
fn parse_tpl_mapped(
    input: &str,
    mut text_offsets: Option<&mut Vec<usize>>,
) -> Result<Vec<TplNode>, String> {
    let mut record = |range: Range<usize>| {
        if let Some(offsets) = text_offsets.as_deref_mut() {
            offsets.extend(range);
        }
    };
    let bytes = input.as_bytes();
    let mut nodes = Vec::new();
    let mut text = String::new();
    let mut pos = 0;
    let mut code = code::CodeContexts::new(input);

    while pos < bytes.len() {
        if let Some(end) = code.end_at(pos) {
            text.push_str(&input[pos..end]);
            record(pos..end);
            pos = end;
            continue;
        }

        match bytes[pos] {
            b'{' => {
                if bytes.get(pos + 1) == Some(&b'{') {
                    text.push('{');
                    record(pos..pos + 1);
                    pos += 2;
                    continue;
                }
                if !text.is_empty() {
                    nodes.push(TplNode::Text(std::mem::take(&mut text)));
                }
                let content_start = pos + 1;
                let end = syntax::rust_brace_end(input, content_start)?;
                let content = &input[content_start..end];
                let trimmed = content.trim();
                let origin =
                    content_start + (trimmed.as_ptr() as usize - content.as_ptr() as usize);
                let expr = parse_slot(trimmed)?;
                let whole = expr.span();
                nodes.push(TplNode::Expr(TemplateExpr {
                    expr,
                    location: ExprLocation::Decoded(origin..origin + trimmed.len()),
                    source: Some(SlotSource {
                        whole,
                        origin,
                        len: trimmed.len(),
                        literal: None,
                    }),
                }));
                code.exclude_slot(pos..end + 1);
                pos = end + 1;
            }
            b'}' => {
                if bytes.get(pos + 1) == Some(&b'}') {
                    text.push('}');
                    record(pos..pos + 1);
                    pos += 2;
                    continue;
                }
                return Err(format!(
                    "unexpected `}}` at byte {pos}; write `}}}}` for a literal closing brace"
                ));
            }
            _ => {
                let ch = input[pos..].chars().next().unwrap();
                text.push(ch);
                record(pos..pos + ch.len_utf8());
                pos += ch.len_utf8();
            }
        }
    }
    if !text.is_empty() {
        nodes.push(TplNode::Text(text));
    }
    Ok(nodes)
}

/// Token composition: `{a} "x" {b}`.
///
/// Authored code cannot use this form; `md!` and `md_sync!` reject it with
/// [`template_shape_error`]. It remains the shape in which the editor
/// projection (`editors/lsp`) presents a template to rust-analyzer, with every
/// `{slot}` at its authored position and the Markdown around it blanked, so
/// the macros still expand it under `cfg(rust_analyzer)` to keep slot
/// diagnostics and the template's result type available in the IDE.
#[derive(Clone, Debug)]
pub struct MdRoot {
    pub nodes: Vec<MdNode>,
}

#[derive(Clone, Debug)]
pub struct MdNode {
    pub kind: MdNodeKind,
    pub starts_new_line: bool,
}

#[derive(Clone, Debug)]
pub enum MdNodeKind {
    Text { value: LitStr, dedent: bool },
    Block(Box<Expr>),
}

#[derive(Clone, Copy)]
struct SourceLines {
    start: usize,
    end: usize,
}

fn source_lines(start: Span, end: Span) -> Option<SourceLines> {
    let start = start.start().line;
    let end = end.end().line;
    // Real invocation spans carry stable line locations on the workspace MSRV.
    // Synthetic spans report zero; keep their historical token-only behavior
    // rather than inventing boundaries that the caller did not author.
    if start == 0 || end == 0 {
        None
    } else {
        Some(SourceLines { start, end })
    }
}

pub fn dedent_multiline_literal(value: String) -> String {
    let common_indent = value
        .split('\n')
        .skip(1)
        .filter(|line| {
            !line
                .trim_matches(|character| matches!(character, ' ' | '\t' | '\r'))
                .is_empty()
        })
        .map(|line| {
            line.as_bytes()
                .iter()
                .take_while(|byte| matches!(byte, b' ' | b'\t'))
                .count()
        })
        .min()
        .unwrap_or(0);

    if common_indent == 0 {
        return value;
    }

    let mut output = String::with_capacity(value.len());
    let mut lines = value.split('\n');
    output.push_str(lines.next().unwrap_or_default());
    for line in lines {
        output.push('\n');
        if line
            .trim_matches(|character| matches!(character, ' ' | '\t' | '\r'))
            .is_empty()
        {
            if line.ends_with('\r') {
                output.push('\r');
            }
        } else {
            output.push_str(&line[common_indent..]);
        }
    }
    output
}

pub fn text_value(value: &LitStr, dedent: bool) -> String {
    let value = value.value();
    if dedent {
        dedent_multiline_literal(value)
    } else {
        value
    }
}

/// Whether a literal was written as a multiline raw string.
///
/// The literal token keeps its authored spelling even when it reaches a macro
/// through another expansion (a nested `md_sync!` inside a raw template), so
/// the prefix is read from the token rather than from `source_text`.
pub fn is_multiline_raw_literal(value: &LitStr) -> bool {
    value.token().to_string().starts_with('r') && value.value().contains(['\n', '\r'])
}

impl Parse for MdRoot {
    fn parse(input: ParseStream) -> syn::Result<Self> {
        let mut nodes = Vec::new();
        let mut previous_end_line = None;
        while !input.is_empty() {
            let (kind, lines) = if input.peek(LitStr) {
                let value: LitStr = input.parse()?;
                let lines = source_lines(value.span(), value.span());
                let dedent = is_multiline_raw_literal(&value);
                (MdNodeKind::Text { value, dedent }, lines)
            } else if input.peek(syn::token::Brace) {
                let content;
                let braces = braced!(content in input);
                let lines = source_lines(braces.span.open(), braces.span.close());
                (MdNodeKind::Block(Box::new(content.parse()?)), lines)
            } else {
                return Err(input.error("expected string literal or {expression}"));
            };

            let starts_new_line = match (previous_end_line, lines) {
                (Some(previous_end), Some(current)) => current.start > previous_end,
                _ => false,
            };
            previous_end_line = lines.map(|lines| lines.end);
            nodes.push(MdNode {
                kind,
                starts_new_line,
            });
        }
        Ok(MdRoot { nodes })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strikethrough_slots_require_inline_children_but_escaped_tildes_do_not() {
        let nodes = parse_tpl("{outside} ~~{inside}~~").unwrap();
        assert_eq!(inline_slot_contexts(&nodes), [false, true]);
        let nodes = parse_tpl(r"\~\~{child}\~\~").unwrap();
        assert_eq!(inline_slot_contexts(&nodes), [false]);
    }

    #[test]
    fn slot_contexts_identify_inline_link_and_image_destinations() {
        let nodes = parse_tpl(
            "[{label}]({href}) ![{alt}]({img}) ![]({bare}) [angle](<{angle}>) [titled]({url} \"{title}\")",
        )
        .unwrap();
        let ctxs = slot_contexts(&nodes);
        let expected = [
            MdSlotContext {
                inline: true,
                url_destination: false,
            }, // label
            MdSlotContext {
                inline: true,
                url_destination: true,
            }, // href
            MdSlotContext {
                inline: true,
                url_destination: false,
            }, // alt
            MdSlotContext {
                inline: true,
                url_destination: true,
            }, // img
            MdSlotContext {
                inline: true,
                url_destination: true,
            }, // bare
            MdSlotContext {
                inline: true,
                url_destination: true,
            }, // angle
            MdSlotContext {
                inline: true,
                url_destination: true,
            }, // url
            MdSlotContext {
                inline: true,
                url_destination: false,
            }, // title
        ];
        assert_eq!(ctxs, expected);

        let nested = parse_tpl("[![{alt}]({img})]({href})").unwrap();
        assert_eq!(
            slot_contexts(&nested),
            [
                MdSlotContext {
                    inline: true,
                    url_destination: false,
                },
                MdSlotContext {
                    inline: true,
                    url_destination: true,
                },
                MdSlotContext {
                    inline: true,
                    url_destination: true,
                },
            ]
        );
    }

    fn kinds(input: &str) -> Vec<String> {
        parse_tpl(input)
            .unwrap()
            .into_iter()
            .map(|node| match node {
                TplNode::Text(text) => format!("text{text:?}"),
                TplNode::Expr(expr) => format!("expr({})", expr.to_token_stream()),
            })
            .collect()
    }

    #[test]
    fn prose_is_never_control_flow_at_any_depth() {
        assert_eq!(
            kinds("if enabled {label}\n"),
            ["text\"if enabled \"", "expr(label)", "text\"\\n\""]
        );
        assert_eq!(
            kinds("for guests in rooms {count}\n"),
            ["text\"for guests in rooms \"", "expr(count)", "text\"\\n\""]
        );
    }

    #[test]
    fn control_flow_is_one_rust_slot() {
        let nodes = kinds(
            r#"{if show {
    md_sync! { "- {label}\n" }
}}
"#,
        );
        assert_eq!(nodes.len(), 2, "{nodes:?}");
        assert!(nodes[0].starts_with("expr(if show {"), "{nodes:?}");
        assert_eq!(nodes[1], "text\"\\n\"");
        let nested = parse_tpl(
            r##"{for x in xs { md_sync! { r#"
    - {x} }} not a closer
"# } }}"##,
        )
        .unwrap();
        assert!(matches!(&nested[0], TplNode::Expr(expr) if matches!(expr.expr, Expr::ForLoop(_))));
    }

    #[test]
    fn markdown_in_a_control_body_is_rejected_with_the_nested_template_hint() {
        let error = parse_tpl("{if ready { Available } else { **Sold out** }}").unwrap_err();
        assert!(error.starts_with("bad expression `if ready"), "{error}");
        assert!(error.contains("nested template"), "{error}");
        let plain = parse_tpl("{self.title ++}").unwrap_err();
        assert!(!plain.contains("nested template"), "{plain}");
    }

    #[test]
    fn escapes_and_code_stay_literal() {
        assert_eq!(kinds("Use {{expr}} here"), ["text\"Use {expr} here\""]);
        assert_eq!(
            kinds("`{literal}` and {x}"),
            ["text\"`{literal}` and \"", "expr(x)"]
        );
        assert_eq!(
            kinds("```rust\nThing { field }\n```\n{x}"),
            ["text\"```rust\\nThing { field }\\n```\\n\"", "expr(x)"]
        );
        assert!(parse_tpl("lonely }").unwrap_err().contains("`}}`"));
        assert!(parse_tpl("{open").unwrap_err().contains("`{{`"));
    }

    #[test]
    fn unmatched_and_escaped_backticks_do_not_hide_slots() {
        for source in [
            "a `` {value} ` end",
            "a ``` {value} `` end",
            r"Escaped \`{value}`",
            r"Escaped \\\`{value}`",
        ] {
            let nodes = parse_tpl(source).unwrap();
            assert_eq!(
                nodes
                    .iter()
                    .filter(|node| matches!(node, TplNode::Expr(_)))
                    .count(),
                1,
                "{source}"
            );
        }
        for source in [
            "a `` {literal} `` end",
            r"Even \\`{literal}`",
            r"Escaped \``{literal}`",
            "a `` {literal} ` still code `` end",
        ] {
            assert!(
                parse_tpl(source)
                    .unwrap()
                    .iter()
                    .all(|node| matches!(node, TplNode::Text(_))),
                "{source}"
            );
        }
    }

    #[test]
    fn sub_expressions_locate_inside_their_slot() {
        let nodes =
            parse_tpl(r#"ab {if self.stock > 0 { md_sync! { "x" } } else { other }} c"#).unwrap();
        let TplNode::Expr(slot) = &nodes[1] else {
            panic!("{nodes:?}");
        };
        let Expr::If(expr_if) = &slot.expr else {
            panic!("{slot:?}");
        };
        let Some(ExprLocation::Decoded(range)) = slot.locate(expr_if.cond.span()) else {
            panic!("condition not located");
        };
        assert_eq!(
            &r#"ab {if self.stock > 0 { md_sync! { "x" } } else { other }} c"#[range],
            "self.stock > 0"
        );
        let foreign: Expr = syn::parse_str("elsewhere").unwrap();
        assert!(slot.locate(foreign.span()).is_none());
    }

    #[test]
    fn named_arguments_bind_outside_control_expressions() {
        let template: MdTemplateInput = syn::parse_str(
            r####"r###"{if show { md_sync! { "x" } }}{for item in items { item }}"###, show = flag, items = &values"####,
        )
        .unwrap();
        let nodes = template.parse_nodes().unwrap();
        let rendered: Vec<String> = nodes
            .iter()
            .map(|node| match node {
                TplNode::Expr(expr) => expr.to_token_stream().to_string(),
                TplNode::Text(text) => text.clone(),
            })
            .collect();
        let binding = template.argument_binding().unwrap();
        assert_eq!(
            binding.to_token_stream().to_string(),
            "# [deny (unused_variables)] let (show , items ,) = (flag , & values ,) ;"
        );
        assert!(rendered[0].starts_with("if show {"), "{rendered:?}");
        assert!(
            rendered[1].starts_with("for item in items {"),
            "{rendered:?}"
        );
    }

    #[test]
    fn link_destinations_locate_urls_after_their_labels() {
        let input: MdTemplateInput = syn::parse_str(
            r####"r###"
            ![Brand](public/images/brand.svg)

            [Dynamic]({url}) and ![Versioned](public/logo.svg?v={version})

            `![InlineCode](public/inline.svg)`

            ```md
            ![FenceCode](public/fence.svg)
            ```

            [Docs](</docs/guide.md>) and [see (public/images/brand.svg) {{x}}](public/images/brand.svg)
            "###"####,
        )
        .unwrap();
        let token = input.lit.token().to_string();
        let found: Vec<_> = input
            .link_destinations()
            .unwrap()
            .into_iter()
            .map(|destination| {
                let ExprLocation::Literal { range, .. } = destination.location.clone() else {
                    panic!("unmapped destination {destination:?}");
                };
                let line = token[..range.start].matches('\n').count();
                assert_eq!(&token[range.clone()], destination.text, "{destination:?}");
                let before = token[..range.start].trim_end_matches('<');
                assert!(
                    before.ends_with("]("),
                    "points at the label: {destination:?}"
                );
                (destination.text, destination.interpolated, line)
            })
            .collect();
        assert_eq!(
            found,
            [
                ("public/images/brand.svg".to_string(), false, 1),
                ("public/logo.svg?v=".to_string(), true, 3),
                ("/docs/guide.md".to_string(), false, 11),
                ("public/images/brand.svg".to_string(), false, 11),
            ]
        );
    }
}
