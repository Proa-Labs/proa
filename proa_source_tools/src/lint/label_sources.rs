// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

//! These optional checks point to likely omissions in text alternatives.
//! An ID can be outside the template. Only the browser knows the response
//! type of an embedded resource and the final accessible name.

use super::{attr_name, Attribute, Element, Node};
use proa_dsl::consolidate::accessibility::{first_recognized_role, presentational_image};
use proc_macro2::Span;
use std::cell::OnceCell;
use std::collections::{HashMap, HashSet};

fn attr<'a>(el: &'a Element, key: &str) -> Option<&'a Attribute> {
    el.attrs
        .iter()
        .find(|a| attr_name(a).as_markup_str().eq_ignore_ascii_case(key))
}

fn text(a: Option<&Attribute>) -> bool {
    match a {
        Some(Attribute::Static { value, .. }) => !value.value().trim().is_empty(),
        Some(Attribute::Dynamic { .. }) => true,
        _ => false,
    }
}

fn is(el: &Element, key: &str, expected: &str) -> bool {
    matches!(attr(el, key), Some(Attribute::Static { value, .. }) if value.value().eq_ignore_ascii_case(expected))
}

fn blank(nodes: &[Node], visible_only: bool) -> bool {
    nodes.iter().all(|node| match node {
        Node::Text(s) => s.value().trim().is_empty(),
        Node::Fragment(children) => blank(children, visible_only),
        Node::Element(el) if visible_only => {
            is(el, "aria-hidden", "true") || empty_source(el, true) || decorative_icon(el)
        }
        _ => false,
    })
}

/// A [decorative image](https://www.w3.org/WAI/WCAG22/Techniques/html/H67)
/// alone cannot name a button. Defer to the missing-alt diagnostic when
/// the attribute is absent and allow other possible names at runtime.
fn decorative_icon(el: &Element) -> bool {
    el.name.as_markup_str().eq_ignore_ascii_case("img")
        && (presentational_image(el)
            || (is(el, "alt", "")
                && ["aria-label", "aria-labelledby", "title"]
                    .iter()
                    .all(|key| !text(attr(el, key)))))
}

// Follow ordinary wrappers when checking a control's own text. For an
// ID reference, stop at the first child element because even hidden
// descendants can contribute to the referenced name.
fn empty_source(el: &Element, visible_only: bool) -> bool {
    ["span", "div", "label", "p", "strong", "em", "small", "svg"]
        .iter()
        .any(|tag| el.name.as_markup_str().eq_ignore_ascii_case(tag))
        && [
            "aria-label",
            "aria-labelledby",
            "title",
            "role",
            "contenteditable",
            "aria-live",
            "-a11y-ok",
        ]
        .iter()
        .all(|key| attr(el, key).is_none())
        && blank(&el.children, visible_only)
}

/// [HTML §4.10.4](https://html.spec.whatwg.org/multipage/forms.html#the-label-element)
/// assigns a label without `for` to its first labelable descendant.
/// A hidden subtree can still contain that descendant. Only
/// [type=hidden](https://html.spec.whatwg.org/multipage/forms.html#category-label)
/// excludes an input from this category.
fn labelable(el: &Element) -> bool {
    let tag = el.name.as_markup_str();
    [
        "button", "meter", "output", "progress", "select", "textarea",
    ]
    .iter()
    .any(|n| tag.eq_ignore_ascii_case(n))
        || (tag.eq_ignore_ascii_case("input")
            && !is(el, "type", "hidden")
            && !matches!(attr(el, "type"), Some(Attribute::Dynamic { .. })))
}

fn first_labelable(nodes: &[Node]) -> Option<&Element> {
    nodes.iter().find_map(|node| match node {
        Node::Fragment(children) => first_labelable(children),
        Node::Element(el) if labelable(el) => Some(el),
        Node::Element(el) if !inert_content(el) => first_labelable(&el.children),
        _ => None,
    })
}

fn inert_content(el: &Element) -> bool {
    ["template", "style", "script", "noscript", "label"]
        .iter()
        .any(|t| el.name.as_markup_str().eq_ignore_ascii_case(t))
}

// A wrapping label can supply text independently of its control.
// Options and the control's value do not supply an outer label.
fn possible_label(el: &Element) -> bool {
    fn possible_text(nodes: &[Node]) -> bool {
        nodes.iter().any(|child| match child {
            Node::Text(s) => !s.value().trim().is_empty(),
            Node::Block(_) => true,
            Node::Doctype(_) | Node::XmlDeclaration(_) => false,
            Node::Fragment(children) => possible_text(children),
            Node::Element(el) => {
                let tag = el.name.as_markup_str();
                if labelable(el)
                    || tag.eq_ignore_ascii_case("input")
                    || inert_content(el)
                    || is(el, "aria-hidden", "true")
                    || matches!(
                        attr(el, "hidden"),
                        Some(Attribute::Bool { .. } | Attribute::Static { .. })
                    )
                {
                    return false;
                }
                tag.contains('-')
                    || ["title", "aria-label", "aria-labelledby"]
                        .iter()
                        .any(|key| text(attr(el, key)))
                    || (tag.eq_ignore_ascii_case("img") && text(attr(el, "alt")))
                    || possible_text(&el.children)
            }
        })
    }
    el.name.as_markup_str().eq_ignore_ascii_case("label")
        && (possible_text(&el.children)
            || ["title", "aria-label", "aria-labelledby"]
                .iter()
                .any(|key| text(attr(el, key))))
}

#[derive(Default)]
struct Sources {
    empty: HashMap<String, bool>,
    labels: HashSet<String>,
    dynamic_label: bool,
}

/// [Accessible Name 1.2 §4.3.2](https://www.w3.org/TR/accname-1.2/#computation-steps)
/// includes directly referenced hidden labels. Never skip a source just
/// because it is hidden. Record only obvious empty text containers.
/// Controls, images and Rust slots may contribute their own text.
/// Duplicate IDs and references outside the template remain unknown.
fn index(nodes: &[Node], ids: &mut Sources) {
    for node in nodes {
        match node {
            Node::Fragment(children) => index(children, ids),
            Node::Element(el) => {
                let tag = el.name.as_markup_str();
                if tag.eq_ignore_ascii_case("template") {
                    continue;
                }
                if attr(el, "for").is_some() && possible_label(el) {
                    match attr(el, "for") {
                        Some(Attribute::Static { value, .. }) => {
                            ids.labels.insert(value.value());
                        }
                        Some(Attribute::Dynamic { .. }) => ids.dynamic_label = true,
                        _ => {}
                    }
                }
                if let Some(Attribute::Static { value, .. }) = attr(el, "id") {
                    let empty = empty_source(el, false);
                    ids.empty
                        .entry(value.value())
                        .and_modify(|v| *v = false)
                        .or_insert(empty);
                }
                index(&el.children, ids);
            }
            _ => {}
        }
    }
}

/// [ACT 8fc3b6](https://www.w3.org/WAI/standards-guidelines/act/rules/8fc3b6/)
/// checks an object that actually loads image, audio or video data.
/// Its [fallback](https://html.spec.whatwg.org/multipage/iframe-embed-object.html#the-object-element)
/// appears when the resource fails. That text cannot label a loaded movie.
/// Use a declared type in preference to a filename. Never fetch the URL.
fn media_object(el: &Element) -> bool {
    if attr(el, "role").is_some() {
        return false;
    }
    let Some(Attribute::Static { value, .. }) = attr(el, "data") else {
        return false;
    };
    let url = value.value();
    let url = url.trim();
    if url.is_empty() {
        return false;
    }
    if let Some(kind) = attr(el, "type") {
        let Attribute::Static { value, .. } = kind else {
            return false;
        };
        let mime = value.value();
        let mime = mime.split(';').next().unwrap_or_default().trim();
        return mime.split_once('/').is_some_and(|(kind, subtype)| {
            !subtype.is_empty()
                && ["audio", "video", "image"]
                    .iter()
                    .any(|s| kind.eq_ignore_ascii_case(s))
        });
    }
    let path = url.split(['?', '#']).next().unwrap_or_default();
    // Ignore a hostname such as //icons.svg, but keep a doubled slash in
    // a path such as /icons//map.svg.
    let host_path = path.strip_prefix("//").or_else(|| {
        path.split_once("://")
            .filter(|(scheme, _)| !scheme.contains('/'))
            .map(|(_, rest)| rest)
    });
    let path = host_path.map_or(path, |rest| rest.split_once('/').map_or("", |(_, p)| p));
    path.rsplit_once('.').is_some_and(|(_, ext)| {
        [
            "png", "jpg", "jpeg", "avif", "webp", "gif", "svg", "mp3", "wav", "ogg", "m4a", "mp4",
            "webm", "mov",
        ]
        .iter()
        .any(|s| ext.eq_ignore_ascii_case(s))
    })
}

/// An empty reference need not erase a working [native name](https://www.w3.org/TR/html-aam-1.0/#accessible-name-and-description-computation).
/// Be conservative about possible labels, including ones that follow the control.
fn needs_label(el: &Element, tag: &str, wrapped: bool, ids: &Sources) -> bool {
    if matches!(
        tag,
        "input" | "button" | "textarea" | "select" | "meter" | "progress"
    ) && (wrapped
        || match attr(el, "id") {
            Some(Attribute::Dynamic { .. }) => true,
            Some(Attribute::Static { value, .. }) => {
                ids.dynamic_label || ids.labels.contains(&value.value())
            }
            _ => false,
        })
    {
        return false;
    }
    match tag {
        "input" => {
            !matches!(attr(el, "type"), Some(Attribute::Dynamic { .. }))
                && !["hidden", "submit", "reset", "image"]
                    .iter()
                    .any(|kind| is(el, "type", kind))
                && !(is(el, "type", "button") && text(attr(el, "value")))
        }
        "img" => !text(attr(el, "alt")),
        // The text of a [select-only combobox](https://www.w3.org/WAI/ARIA/apg/patterns/combobox/)
        // is its value. The [combobox role](https://www.w3.org/TR/wai-aria-1.2/#combobox)
        // needs a separate author-provided name. Keep the native value
        // fallback for input[type=button] above.
        "button" | "div" | "span"
            if matches!(attr(el, "role"), Some(Attribute::Static { value, .. })
                if first_recognized_role(&value.value()) == Some("combobox")) =>
        {
            true
        }
        "a" if attr(el, "href").is_none() => false,
        "a" | "button" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => blank(&el.children, true),
        "select" | "textarea" | "meter" | "progress" | "iframe" | "object" => true,
        _ => false,
    }
}

pub(super) fn check(nodes: &[Node], report: &mut impl FnMut(Span, &'static str, &str, &str)) {
    // Only build a map if an actual literal reference needs resolving.
    let ids = OnceCell::new();
    walk(nodes, None, false, &mut |el, wrapped| {
        let tag = el.name.as_markup_str();
        let reference = attr(el, "aria-labelledby");
        if reference.is_none() && !tag.eq_ignore_ascii_case("object") {
            return;
        }
        if text(attr(el, "aria-label")) || text(attr(el, "title")) {
            return;
        }
        if let Some(Attribute::Static { value, .. }) = reference {
            let labels = value.value();
            if !labels.trim_ascii().is_empty() {
                let ids = ids.get_or_init(|| {
                    let mut map = Sources::default();
                    index(nodes, &mut map);
                    map
                });
                if labels
                    .split_ascii_whitespace()
                    .all(|id| ids.empty.get(id) == Some(&true))
                    && needs_label(el, &tag.to_ascii_lowercase(), wrapped, ids)
                {
                    report(value.span(), "a11y/empty-label-reference",
                        "aria-labelledby points only to empty text elements",
                        "Add text to a referenced label or point to the text that names this element. Check the rendered name after loading (WCAG 1.3.1, 4.1.2).");
                }
                return;
            }
        }
        if tag.eq_ignore_ascii_case("object") && !text(reference) && media_object(el) {
            report(el.name.span(), "a11y/object-name",
                "this object may embed media without an accessible name",
                "Name the embedded media with aria-labelledby, aria-label or title. Check the loaded resource as well as its fallback (WCAG 1.1.1).");
        }
    });
}

fn hidden_by_style(el: &Element) -> bool {
    match attr(el, "style") {
        Some(Attribute::Static { value, .. }) => value
            .value()
            .to_ascii_lowercase()
            .split(';')
            .filter_map(|declaration| declaration.split_once(':'))
            .any(|(key, val)| {
                matches!(key.trim(), "display" | "visibility")
                    && ["none", "hidden", "collapse"]
                        .iter()
                        .any(|v| val.trim_start().starts_with(v))
            }),
        _ => false,
    }
}

fn walk(
    nodes: &[Node],
    target: Option<&Element>,
    in_label: bool,
    check: &mut impl FnMut(&Element, bool),
) {
    for node in nodes {
        match node {
            Node::Fragment(children) => walk(children, target, in_label, check),
            Node::Element(el) => {
                let tag = el.name.as_markup_str();
                let label = tag.eq_ignore_ascii_case("label");
                // A separate HTML error already explains nested labels.
                if (label && in_label)
                    || ["template", "script", "style", "noscript"]
                        .iter()
                        .any(|t| tag.eq_ignore_ascii_case(t))
                    || hidden_by_style(el)
                    || ["hidden", "inert"].iter().any(|key| {
                        matches!(
                            attr(el, key),
                            Some(Attribute::Bool { .. } | Attribute::Static { .. })
                        )
                    })
                    || is(el, "aria-hidden", "true")
                {
                    continue;
                }
                // A dynamic style or visibility flag on an outer page wrapper
                // does not remove the need to name controls when shown.
                if attr(el, "-a11y-ok").is_none()
                    && !["style", "hidden", "inert", "aria-hidden"]
                        .iter()
                        .any(|key| matches!(attr(el, key), Some(Attribute::Dynamic { .. })))
                {
                    check(el, target.is_some_and(|control| std::ptr::eq(el, control)));
                }
                // Explicit labels are resolved by ID in the index, including
                // those appearing after the control. A dynamic for can vanish.
                let target = if label {
                    match attr(el, "for") {
                        Some(Attribute::Static { .. } | Attribute::Bool { .. }) => None,
                        _ if possible_label(el) => first_labelable(&el.children),
                        _ => None,
                    }
                } else {
                    target
                };
                walk(&el.children, target, in_label || label, check);
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests;
