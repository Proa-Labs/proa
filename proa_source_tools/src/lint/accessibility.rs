// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

//! Source-only reviews of media and inline CSS. Never infer a soundtrack
//! from a file name or a computed style from a class name.

use super::{attr_name, Attribute, Element, Node};
use proa_dsl::consolidate::accessibility::{editable, has_roving_option, Fieldset};
use proc_macro2::Span;
use quote::ToTokens;
use std::collections::HashMap;
use syn::Expr;

/// [ARIA controls](https://www.w3.org/TR/wai-aria-1.2/#aria-controls)
/// can name more than one ID. Keep literal IDs separate from Rust bindings
/// with the same spelling. The latter are evidence of a shared reference,
/// not proof that an ID will render.
#[derive(Eq, PartialEq, Hash)]
pub(super) enum ListboxId {
    Literal(String),
    Binding(String),
}

impl ListboxId {
    pub(super) fn from_attribute(el: &Element, key: &str) -> Option<Self> {
        let attr = el
            .attrs
            .iter()
            .find(|attr| attr_name(attr).as_markup_str().eq_ignore_ascii_case(key))?;
        match attr {
            Attribute::Static { value, .. } => Some(Self::Literal(value.value())),
            Attribute::Dynamic { value, .. } => {
                let mut expr = value.as_ref();
                // server_attr forwards the same value during SSR. Do not
                // equate calls in general: new_id() can change each time.
                if let Expr::Call(call) = expr {
                    let Expr::Path(path) = call.func.as_ref() else {
                        return None;
                    };
                    let segments = &path.path.segments;
                    let forwards = match segments.len() {
                        2 => segments[0].ident == "rsjs",
                        3 => segments[0].ident == "proa" && segments[1].ident == "rsjs",
                        _ => false,
                    };
                    if !forwards
                        || segments.last()?.ident != "server_attr"
                        || call.args.len() != 1
                        || path.qself.is_some()
                    {
                        return None;
                    }
                    expr = call.args.first()?;
                }
                let mut base = expr;
                while let Expr::Field(field) = base {
                    base = &field.base;
                }
                matches!(base, Expr::Path(path) if path.path.get_ident().is_some())
                    .then(|| Self::Binding(expr.to_token_stream().to_string()))
            }
            _ => None,
        }
    }
}

/// [WCAG 2.2 relative luminance](https://www.w3.org/TR/WCAG22/#dfn-relative-luminance)
/// for opaque sRGB #RGB / #RRGGBB literals.
fn luminance(color: &str) -> Option<f64> {
    let hex = color.strip_prefix('#')?;
    if !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let bits = u32::from_str_radix(hex, 16).ok()?;
    let (width, mask) = match hex.len() {
        3 => (4, 15u32),
        6 => (8, 255u32),
        _ => return None,
    };
    let channel = |i: u32| {
        let c = f64::from((bits >> (i * width)) & mask) / f64::from(mask);
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    Some(0.2126 * channel(2) + 0.7152 * channel(1) + 0.0722 * channel(0))
}

fn px(s: &str) -> Option<f64> {
    let n = s.strip_suffix("px")?.parse::<f64>().ok()?;
    (n.is_finite() && n >= 0.0).then_some(n)
}

/// [SC 1.4.3](https://www.w3.org/TR/WCAG22/#contrast-minimum). Use the
/// lower threshold when size or weight could make this large text. Compare
/// before rounding. The [large text thresholds](https://www.w3.org/TR/WCAG22/#dfn-large-scale)
/// of 14 pt bold and 18 pt are 18⅔ and 24 [CSS px](https://www.w3.org/TR/css-values-4/#absolute-lengths).
fn low_contrast(style: &HashMap<&str, &str>) -> Option<f64> {
    let fg = luminance(style.get("color")?)?;
    let bg = luminance(style.get("background-color")?)?;
    let ratio = (fg.max(bg) + 0.05) / (fg.min(bg) + 0.05);
    let normal = style.get("font-weight").is_some_and(|weight| {
        *weight == "normal" || weight.parse::<u16>().is_ok_and(|n| (1..700).contains(&n))
    });
    let small = style
        .get("font-size")
        .and_then(|size| px(size))
        .is_some_and(|size| size < 14.0 * 96.0 / 72.0 || (normal && size < 24.0));
    let minimum = if small { 4.5 } else { 3.0 };
    (ratio < minimum).then_some(minimum)
}

fn attribute<'a>(el: &'a Element, key: &str) -> Option<&'a Attribute> {
    el.attrs
        .iter()
        .find(|a| attr_name(a).as_markup_str().eq_ignore_ascii_case(key))
}

fn has_source(el: &Element) -> bool {
    matches!(attribute(el, "src"), Some(Attribute::Static { value, .. }) if !value.value().trim().is_empty())
}

/// [SC 1.2.2 Captions (Prerecorded)](https://www.w3.org/TR/WCAG22/#captions-prerecorded)
/// concerns audio in synchronized media. A [caption track (H95)](https://www.w3.org/WAI/WCAG22/Techniques/html/H95)
/// is only one way to provide captions. A muted player may still contain
/// audio. A silent film, open captions or a clearly labeled alternative for
/// text need separate judgment, so never emit a compiler warning here.
fn review_captions(el: &Element) -> bool {
    fn scan(nodes: &[Node], source: &mut bool) -> bool {
        nodes.iter().any(|node| match node {
            Node::Block(_) => true, // A component can supply tracks.
            Node::Fragment(nodes) => scan(nodes, source),
            Node::Element(child) => match child.name.as_markup_str() {
                tag if tag.eq_ignore_ascii_case("source") => {
                    *source |= has_source(child);
                    false
                }
                tag if tag.eq_ignore_ascii_case("track") => {
                    let captions = match attribute(child, "kind") {
                        Some(Attribute::Static { value, .. }) => {
                            value.value().eq_ignore_ascii_case("captions")
                        }
                        Some(Attribute::Dynamic { .. }) => true,
                        _ => false,
                    };
                    captions
                        && (has_source(child)
                            || matches!(attribute(child, "src"), Some(Attribute::Dynamic { .. })))
                }
                _ => false,
            },
            _ => false,
        })
    }
    let mut source = has_source(el);
    !scan(&el.children, &mut source) && source
}

/// Inert video can remain visible, but an inactive control has no pointer
/// target and is [exempt from text contrast](https://www.w3.org/WAI/WCAG22/Understanding/contrast-minimum.html#inactive-controls).
#[derive(Default, Clone, Copy)]
pub(super) struct ContentScope {
    hidden: bool,
    inert: bool,
    inactive_control: bool,
    form: Fieldset,
    editable: bool,
}

impl ContentScope {
    pub(super) fn enter(&mut self, el: &Element) -> Self {
        // A conditional attribute may be removed, for example when a
        // dialog opens. Keep checking the content of those states.
        let present = |key| {
            matches!(
                attribute(el, key),
                Some(Attribute::Static { .. } | Attribute::Bool { .. })
            )
        };
        let tag = el.name.as_markup_str();
        let template = tag.eq_ignore_ascii_case("template");
        // [Template contents](https://html.spec.whatwg.org/multipage/scripting.html#template-contents)
        // form a separate tree. A disabled fieldset outside a declarative
        // shadow root cannot disable controls inside it.
        let form = if template {
            Default::default()
        } else {
            // Preserve the first [legend](https://html.spec.whatwg.org/multipage/form-elements.html#attr-fieldset-disabled)
            // across siblings, including fragments and hidden legends.
            self.form.enter(
                tag,
                tag.eq_ignore_ascii_case("fieldset") && present("disabled"),
            )
        };
        // [Disabled fieldsets](https://html.spec.whatwg.org/multipage/form-control-infrastructure.html#concept-fe-disabled)
        // disable controls outside their first legend. The [contrast
        // exception](https://www.w3.org/TR/WCAG22/#contrast-minimum) covers
        // text inside the control, but not neighboring links or instructions.
        let inactive_control = self.inactive_control
            || ([
                "button", "input", "select", "textarea", "option", "optgroup",
            ]
            .iter()
            .any(|t| tag.eq_ignore_ascii_case(t))
                && (form.controls_disabled() || present("disabled")));
        Self {
            form,
            inactive_control,
            editable: !template && editable(el, self.editable),
            hidden: self.hidden || template || present("hidden"),
            inert: self.inert || present("inert"),
        }
    }

    /// A listbox can be the [editing host](https://html.spec.whatwg.org/multipage/interaction.html#editing-host)
    /// itself. When the host is outside, a link may instead be ordinary text.
    pub(super) fn listbox_has_focus_target(self, parent: Self, el: &Element) -> bool {
        // The tabindex can be supplied by a Rust expression.
        attribute(el, "tabindex").is_some()
            || (!parent.editable
                && (self.editable
                    || matches!(
                        attribute(el, "contenteditable"),
                        Some(Attribute::Dynamic { .. })
                    )))
            || has_roving_option(el, self.form, self.editable)
    }

    pub(super) fn review(self, el: &Element, mut hint: impl FnMut(Span, &'static str, &str, &str)) {
        if self.hidden || attribute(el, "-a11y-ok").is_some() {
            return;
        }
        if el.name.as_markup_str().eq_ignore_ascii_case("video") && review_captions(el) {
            hint(
                el.name.span(),
                "a11y/video-captions",
                "no caption track is visible for this video",
                "For prerecorded video with sound, check for open captions or provide a track with kind=\"captions\". Verify timing and non-speech sounds (WCAG 1.2.2).",
            );
        }
        if self.inert {
            return;
        }
        if let Some(Attribute::Static { value, .. }) = attribute(el, "style") {
            inline_style(
                el,
                &value.value(),
                self.inactive_control,
                |code, message, help| hint(value.span(), code, message, help),
            );
        }
    }
}

/// [SC 1.4.12 Text Spacing](https://www.w3.org/TR/WCAG22/#text-spacing)
/// requires overrides to work without loss of content or functionality.
/// These are test settings, not minimum defaults. Inspect only literal
/// inline `!important` declarations following the ACT checks for
/// [line height](https://www.w3.org/WAI/standards-guidelines/act/rules/78fd32/),
/// [letter spacing](https://www.w3.org/WAI/standards-guidelines/act/rules/24afc2/)
/// and [word spacing](https://www.w3.org/WAI/standards-guidelines/act/rules/9e45ec/).
fn review_spacing(style: &HashMap<&str, &str>, mut hint: impl FnMut(&'static str, &str, &str)) {
    for (property, minimum) in [
        ("line-height", 1.5),
        ("letter-spacing", 0.12),
        ("word-spacing", 0.16),
    ] {
        let Some((raw, priority)) = style.get(property).and_then(|s| s.split_once('!')) else {
            continue;
        };
        if priority.trim_ascii() != "important" {
            continue;
        }
        let raw = raw.trim_ascii();
        let line = property == "line-height";
        let number = |s: &str| {
            s.parse::<f64>()
                .ok()
                .filter(|n| n.is_finite() && (!line || *n >= 0.0))
        };
        let ratio = if let Some(em) = raw.strip_suffix("em") {
            number(em)
        } else if let Some(length) = raw.strip_suffix("px").and_then(number) {
            if length == 0.0 {
                Some(0.0)
            } else {
                style
                    .get("font-size")
                    .and_then(|s| px(s))
                    .filter(|s| *s > 0.0)
                    .map(|size| length / size)
            }
        } else if let Some(percent) = raw.strip_suffix('%').filter(|_| line) {
            number(percent).map(|n| n / 100.0)
        } else {
            number(raw).filter(|n| line || *n == 0.0)
        };
        if matches!(raw, "normal" | "initial") || ratio.is_some_and(|n| n < minimum) {
            let context = if line { " where text wraps" } else { "" };
            hint("a11y/text-spacing",
                &format!("inline {property} with !important can block text spacing changes{context}"),
                &format!("Remove !important. Test {property} at {minimum} times the font size and check for clipping or overlap (WCAG 1.4.12)."));
        }
    }
}

/// [SC 2.5.8](https://www.w3.org/TR/WCAG22/#target-size-minimum) has
/// spacing, equivalent control, inline, user-agent and essential exceptions.
fn inline_style(
    el: &Element,
    style: &str,
    inactive: bool,
    mut hint: impl FnMut(&'static str, &str, &str),
) {
    if attribute(el, "class").is_some() {
        return;
    }
    let css = style.to_ascii_lowercase();
    let mut declarations = HashMap::new();
    let mut has_spacing = false;
    for line in css
        .split(';')
        .map(str::trim_ascii)
        .filter(|s| !s.is_empty())
    {
        let Some((property, raw)) = line.split_once(':') else {
            return;
        };
        let value = raw.trim_ascii();
        // Skip unknown declarations, duplicate properties, CSS functions
        // (including variables and gradients), comments and priorities on
        // anything except the spacing declarations under review.
        let key = match property.trim_ascii() {
            "background" => "background-color",
            k @ ("color" | "background-color" | "font-size" | "font-weight" | "width"
            | "height" | "display" | "box-sizing" | "max-width") => k,
            k @ ("line-height" | "letter-spacing" | "word-spacing") => {
                has_spacing = true;
                k
            }
            _ => return,
        };
        if value.contains(['(', '/', '\\'])
            || (value.contains('!')
                && !matches!(key, "line-height" | "letter-spacing" | "word-spacing"))
            || declarations.insert(key, value).is_some()
        {
            return;
        }
    }
    let display = declarations.get("display").copied();
    if display == Some("none") {
        return;
    }

    let has_text = el
        .children
        .iter()
        .any(|n| matches!(n, Node::Text(t) if !t.value().trim().is_empty()));
    if has_text && has_spacing {
        review_spacing(&declarations, &mut hint);
    }
    if inactive {
        return;
    }
    if has_text {
        if let Some(minimum) = low_contrast(&declarations) {
            hint("a11y/text-contrast",
                &format!("inline colors fall below {minimum}:1 contrast"),
                "Check computed foreground, background and text size. Ordinary text needs 4.5:1 and large text 3:1 (WCAG 1.4.3).");
        }
    }

    let target = match el.name.as_markup_str() {
        tag if tag.eq_ignore_ascii_case("button") => true,
        tag if tag.eq_ignore_ascii_case("a") => {
            matches!(attribute(el, "href"), Some(Attribute::Static { .. }))
                && matches!(
                    display,
                    Some("block" | "inline-block" | "flex" | "inline-flex")
                )
        }
        _ => false,
    };
    if target
        && ["width", "height"].iter().any(|prop| {
            declarations
                .get(prop)
                .and_then(|v| px(v))
                .is_some_and(|n| n < 24.0)
        })
    {
        hint("a11y/target-size",
            "an inline target dimension is below 24 CSS pixels",
            "Measure the clickable area and spacing. Check the 24 by 24 CSS pixel minimum and exceptions (WCAG 2.5.8).");
    }
}

/// A standalone [HTML document](https://html.spec.whatwg.org/multipage/semantics.html#the-title-element)
/// needs a descriptive title for [WCAG 2.4.2](https://www.w3.org/TR/WCAG22/#page-titled).
/// [ACT 2779a5](https://www.w3.org/WAI/standards-guidelines/act/rules/2779a5/)
/// looks for an HTML title in the document, even when the head is implicit.
/// Only hint in source tooling. An email subject or embedding context can
/// supply the title, and `{cx.head()}` can supply it at render time.
/// Follow scripting-enabled HTML parsing for fallback content. See
/// [in head](https://html.spec.whatwg.org/multipage/parsing.html#parsing-main-inhead)
/// and [in body](https://html.spec.whatwg.org/multipage/parsing.html#parsing-main-inbody).
/// A slot inside `noscript` supplies text in that mode, never an HTML title.
/// In the [PLAINTEXT state](https://html.spec.whatwg.org/multipage/parsing.html#plaintext-state),
/// even closing tags are text. Only an earlier title can name the page.
/// This check follows the authored tree. It does not model browser recovery
/// from malformed nesting in foreign content or `select` elements.
pub(super) fn missing_title(nodes: &[Node]) -> Option<proc_macro2::Span> {
    // A foreign title normally names a graphic. HTML parsing resumes
    // inside [integration points](https://html.spec.whatwg.org/multipage/parsing.html#html-integration-point),
    // including [MathML text](https://html.spec.whatwg.org/multipage/parsing.html#mathml-text-integration-point).
    #[derive(Clone, Copy)]
    enum Context {
        Html,
        Svg,
        Math,
        MathText,
        Annotation,
    }

    // The first of these in document order ends the search, even when
    // it appears inside a fragment or a deeply nested element.
    #[derive(Clone, Copy)]
    enum Stop {
        PossibleTitle,
        Plaintext,
    }

    // Nested dynamic annotations can reach the same subtree in both modes.
    // Cache by node identity in this immutable tree and by template state
    // to avoid exponential work. The addresses are never dereferenced.
    type Annotations = HashMap<(*const Element, bool), Option<Stop>>;

    /// The encoding decides whether `annotation-xml` is an
    /// [HTML integration point](https://html.spec.whatwg.org/multipage/parsing.html#html-integration-point).
    /// A Rust expression can choose either interpretation at render time.
    fn dynamic_annotation(
        el: &Element,
        in_template: bool,
        cache: &mut Annotations,
    ) -> Option<Stop> {
        let key = (std::ptr::from_ref(el), in_template);
        if let Some(&stop) = cache.get(&key) {
            return stop;
        }

        // Either mode can supply a title. Only stop looking at later
        // siblings if both modes have irrevocably entered plaintext.
        let html = search(&el.children, Context::Html, in_template, cache);
        let math = search(&el.children, Context::Annotation, in_template, cache);
        let stop = match (html, math) {
            (Some(Stop::PossibleTitle), _) | (_, Some(Stop::PossibleTitle)) => {
                Some(Stop::PossibleTitle)
            }
            (Some(Stop::Plaintext), Some(Stop::Plaintext)) => Some(Stop::Plaintext),
            _ => None,
        };
        cache.insert(key, stop);
        stop
    }

    fn search(
        nodes: &[Node],
        context: Context,
        in_template: bool,
        cache: &mut Annotations,
    ) -> Option<Stop> {
        nodes.iter().find_map(|node| match node {
            Node::Block(_)
                if !in_template && matches!(context, Context::Html | Context::MathText) =>
            {
                Some(Stop::PossibleTitle)
            }
            Node::Fragment(children) => search(children, context, in_template, cache),
            Node::Element(el) => {
                let tag = el.name.as_markup_str();
                let is = |name: &str| tag.eq_ignore_ascii_case(name);
                // [Tree construction](https://html.spec.whatwg.org/multipage/parsing.html#tree-construction)
                // switches back to HTML for a MathML text element's immediate
                // children except mglyph and malignmark. Fragments add no node.
                let context = match context {
                    Context::MathText if is("mglyph") || is("malignmark") => Context::Math,
                    Context::MathText => Context::Html,
                    other => other,
                };
                let child_context = match context {
                    Context::Svg if is("foreignObject") || is("desc") || is("title") => {
                        Context::Html
                    }
                    Context::Math | Context::Annotation
                        if ["mi", "mo", "mn", "ms", "mtext"].into_iter().any(is) =>
                    {
                        Context::MathText
                    }
                    Context::Math | Context::Annotation if is("annotation-xml") => {
                        let encoding = el.attrs.iter().find(|a| {
                            super::attr_name(a)
                                .as_markup_str()
                                .eq_ignore_ascii_case("encoding")
                        });
                        match encoding {
                            Some(Attribute::Dynamic { .. }) => {
                                return dynamic_annotation(el, in_template, cache);
                            }
                            Some(Attribute::Static { value, .. })
                                if ["text/html", "application/xhtml+xml"]
                                    .iter()
                                    .any(|v| value.value().eq_ignore_ascii_case(v)) =>
                            {
                                Context::Html
                            }
                            _ => Context::Annotation,
                        }
                    }
                    // An immediate svg child of annotation-xml starts SVG
                    // regardless of encoding. See [HTML §13.2.6](https://html.spec.whatwg.org/multipage/parsing.html#tree-construction).
                    Context::Html | Context::Annotation if is("svg") => Context::Svg,
                    Context::Annotation => Context::Math,
                    Context::Html if is("math") => Context::Math,
                    Context::Html if is("plaintext") => return Some(Stop::Plaintext),
                    // Template titles are inert, but their surrounding markup
                    // can still switch the tokenizer to plaintext.
                    Context::Html if is("template") => {
                        return search(&el.children, Context::Html, true, cache);
                    }
                    // Empty titles have a separate diagnostic.
                    Context::Html if is("title") => {
                        return (!in_template).then_some(Stop::PossibleTitle);
                    }
                    Context::Html
                        if [
                            "iframe", "textarea", "style", "script", "noscript", "xmp", "noframes",
                            "noembed",
                        ]
                        .into_iter()
                        .any(is) =>
                    {
                        return None
                    }
                    _ => context,
                };
                search(&el.children, child_context, in_template, cache)
            }
            _ => None,
        })
    }

    nodes.iter().find_map(|node| match node {
        Node::Fragment(children) => missing_title(children),
        Node::Element(el)
            if el.name.as_markup_str().eq_ignore_ascii_case("html")
                && !el.attrs.iter().any(|a| {
                    super::attr_name(a)
                        .as_markup_str()
                        .eq_ignore_ascii_case("-a11y-ok")
                })
                && !matches!(
                    search(&el.children, Context::Html, false, &mut Annotations::new()),
                    Some(Stop::PossibleTitle)
                ) =>
        {
            Some(el.name.span())
        }
        _ => None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn luminance_and_large_text_boundaries() {
        assert_eq!(luminance("#000"), Some(0.0));
        assert_eq!(luminance("#fff"), Some(1.0));
        assert_eq!(luminance("#abc"), luminance("#aabbcc"));
        assert_eq!(luminance("#abcd"), None);
        assert_eq!(luminance("#ab🦀"), None);
        let mut css = HashMap::from([
            ("color", "#777"),
            ("background-color", "#fff"),
            ("font-size", "16px"),
        ]);
        assert_eq!(low_contrast(&css), Some(4.5)); // 4.478..., even if displayed as 4.5
        css.insert("color", "#767676");
        assert_eq!(low_contrast(&css), None);
        css.insert("color", "#888");
        css.insert("font-size", "19px");
        css.insert("font-weight", "bold");
        assert_eq!(low_contrast(&css), None);
        css.insert("font-weight", "400");
        assert_eq!(low_contrast(&css), Some(4.5));
        css.insert("font-size", "24px");
        assert_eq!(low_contrast(&css), None);
    }
}
