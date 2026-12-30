// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

//! Review hints for a small, unambiguous subset of inline CSS. These run
//! only in source tooling. Never infer the cascade from a class name, or
//! reject a build based on dimensions without measuring the clickable area.

use super::{static_attr_value, Attribute, Element, Node};
use std::collections::HashMap;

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

/// [SC 2.5.8](https://www.w3.org/TR/WCAG22/#target-size-minimum) has
/// spacing, equivalent control, inline, user-agent and essential exceptions.
pub(super) fn inline_style(el: &Element, mut hint: impl FnMut(&'static str, &str, &str)) {
    let Some(style) = static_attr_value(el, "style") else {
        return;
    };
    if el.attrs.iter().any(|attr| {
        let (Attribute::Bool { name }
        | Attribute::Dynamic { name, .. }
        | Attribute::Static { name, .. }) = attr;
        matches!(
            name.as_markup_str(),
            "disabled" | "hidden" | "inert" | "class" | "-a11y-ok"
        )
    }) {
        return;
    }
    let css = style.to_ascii_lowercase();
    let mut declarations = HashMap::new();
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
        // (including variables and gradients), comments and priority changes.
        let key = match property.trim_ascii() {
            "background" => "background-color",
            k @ ("color" | "background-color" | "font-size" | "font-weight" | "width"
            | "height" | "display" | "box-sizing") => k,
            _ => return,
        };
        if value.contains(['(', '/', '!', '\\']) || declarations.insert(key, value).is_some() {
            return;
        }
    }
    let display = declarations.get("display").copied();
    if display == Some("none") {
        return;
    }

    if el
        .children
        .iter()
        .any(|n| matches!(n, Node::Text(t) if !t.value().trim().is_empty()))
    {
        if let Some(minimum) = low_contrast(&declarations) {
            hint("a11y/text-contrast",
                &format!("inline colors fall below {minimum}:1 contrast"),
                "Check computed foreground, background and text size. Ordinary text needs 4.5:1 and large text 3:1 (WCAG 1.4.3).");
        }
    }

    let target = match el.name.as_markup_str() {
        "button" => true,
        "a" => {
            static_attr_value(el, "href").is_some()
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

    fn possible_title(nodes: &[Node], context: Context) -> bool {
        nodes.iter().any(|node| match node {
            Node::Block(_) => matches!(context, Context::Html | Context::MathText),
            Node::Fragment(children) => possible_title(children, context),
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
                            Some(Attribute::Dynamic { .. }) => Context::Html,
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
                    // Empty titles have a separate diagnostic.
                    Context::Html if is("title") => return true,
                    Context::Html
                        if [
                            "template",
                            "iframe",
                            "textarea",
                            "style",
                            "script",
                            "noscript",
                            "xmp",
                            "noframes",
                            "noembed",
                            "plaintext",
                        ]
                        .into_iter()
                        .any(is) =>
                    {
                        return false
                    }
                    _ => context,
                };
                possible_title(&el.children, child_context)
            }
            _ => false,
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
                && !possible_title(&el.children, Context::Html) =>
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
