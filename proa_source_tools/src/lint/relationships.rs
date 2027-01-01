// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

//! Check the visible part of an ARIA relationship in one HTML template.
//! These source hints support [WCAG 1.3.1](https://www.w3.org/TR/WCAG22/#info-and-relationships)
//! and [4.1.2](https://www.w3.org/TR/WCAG22/#name-role-value). A parent
//! can live in another component and browser accessibility trees vary.
//! Never turn an inferred missing relationship into a compiler error.

use super::{attr_name, Attribute, Element, Node};
use proa_dsl::consolidate::accessibility::InlineVisibility;
use proc_macro2::Span;
use std::borrow::Cow;
use std::collections::HashMap;

/// [WAI-ARIA 1.2 §5.2.7](https://www.w3.org/TR/wai-aria-1.2/#scope).
/// These requirements are not the reverse of §5.2.6. For example, a
/// radio can occur outside a radiogroup.
fn parents(role: &str) -> &'static [&'static str] {
    match role {
        "caption" => &["figure", "grid", "table", "treegrid"],
        "cell" | "columnheader" | "gridcell" | "rowheader" => &["row"],
        "listitem" => &["list", "directory"],
        "menuitem" | "menuitemcheckbox" | "menuitemradio" => &["menu", "menubar", "group"],
        "option" => &["listbox", "group"],
        "row" => &["grid", "table", "treegrid", "rowgroup"],
        "rowgroup" => &["grid", "table", "treegrid"],
        "tab" => &["tablist"],
        "treeitem" => &["tree", "group"],
        _ => &[],
    }
}

/// [WAI-ARIA 1.2 §5.2.6](https://www.w3.org/TR/wai-aria-1.2/#mustContain)
/// expects at least one matching role. A group takes its item types from
/// the containing widget. A standalone group has no such requirement.
const REQUIRED_ITEMS: [(&[&str], &[&str]); 9] = [
    (&["feed"], &["article"]),
    (&["grid", "table", "treegrid", "rowgroup"], &["row"]),
    (&["list"], &["listitem"]),
    (&["listbox"], &["option"]),
    (
        &["menu", "menubar"],
        &["menuitem", "menuitemcheckbox", "menuitemradio"],
    ),
    (&["radiogroup"], &["radio"]),
    (&["row"], &["cell", "columnheader", "gridcell", "rowheader"]),
    (&["tablist"], &["tab"]),
    (&["tree"], &["treeitem"]),
];

fn attr<'a>(el: &'a Element, key: &str) -> Option<&'a Attribute> {
    el.attrs
        .iter()
        .find(|a| attr_name(a).as_markup_str().eq_ignore_ascii_case(key))
}

fn literal(attr: &Attribute) -> Option<String> {
    if let Attribute::Static { value, .. } = attr {
        Some(value.value())
    } else {
        None
    }
}

enum Semantics {
    Hidden,
    Deferred,
    Transparent,
    Unknown,
    Known(Cow<'static, str>),
}

/// [Template contents](https://html.spec.whatwg.org/multipage/scripting.html#the-template-element)
/// are a separate fragment. Keep them and [hidden subtrees](https://www.w3.org/TR/wai-aria-1.2/#tree_exclusion)
/// out of both the ownership index and the live relationship walk.
fn inactive(el: &Element) -> bool {
    let tag = el.name.as_markup_str();
    ["template", "script", "style", "noscript", "head"]
        .iter()
        .any(|name| tag.eq_ignore_ascii_case(name))
        || (tag.eq_ignore_ascii_case("input")
            && attr(el, "type")
                .and_then(literal)
                .is_some_and(|v| v.eq_ignore_ascii_case("hidden")))
        || ["hidden", "inert"].iter().any(|key| {
            matches!(
                attr(el, key),
                Some(Attribute::Bool { .. } | Attribute::Static { .. })
            )
        })
        || attr(el, "aria-hidden")
            .and_then(literal)
            .is_some_and(|v| v.eq_ignore_ascii_case("true"))
}

/// Native [HTML semantics](https://www.w3.org/TR/html-aria/#docconformance)
/// can supply either half of a relationship. Only infer the cases needed
/// here. A native `li` [needs a list parent](https://www.w3.org/TR/html-aria/#el-li).
fn semantics(el: &Element, parent: Option<&str>) -> Semantics {
    use Semantics::*;
    let tag = el.name.as_markup_str();
    let lower;
    let tag = if tag.bytes().any(|c| c.is_ascii_uppercase()) {
        lower = tag.to_ascii_lowercase();
        lower.as_str()
    } else {
        tag
    };
    if inactive(el) {
        return Hidden;
    }
    if attr(el, "aria-busy").is_some_and(|a| {
        matches!(a, Attribute::Dynamic { .. })
            || literal(a).is_some_and(|v| v.eq_ignore_ascii_case("true"))
    }) {
        return Deferred;
    }
    if ["aria-hidden", "hidden", "inert"]
        .iter()
        .any(|key| matches!(attr(el, key), Some(Attribute::Dynamic { .. })))
    {
        return Unknown;
    }
    if tag.contains('-') || matches!(tag, "slot" | "svg" | "math") {
        return Deferred;
    }
    if let Some(style) = attr(el, "style") {
        let Some(css) = literal(style) else {
            return Unknown;
        };
        if InlineVisibility::Visible.resolve(el) != InlineVisibility::Visible {
            return Deferred;
        }
        for declaration in css.split(';') {
            let Some((property, value)) = declaration.split_once(':') else {
                continue;
            };
            // A CSS variable can still change which roles are exposed.
            let property = property.trim();
            if value.contains('(')
                && (property.eq_ignore_ascii_case("display")
                    || property.eq_ignore_ascii_case("visibility"))
            {
                return Unknown;
            }
        }
    }
    if let Some(a) = attr(el, "role") {
        let Some(role) = literal(a) else {
            return Unknown;
        };
        // Leave fallback selection to the browser and the role validator.
        let mut tokens = role.split_ascii_whitespace();
        let Some(token) = tokens.next() else {
            return Unknown;
        };
        if tokens.next().is_some() {
            return Unknown;
        }
        let role = token.to_ascii_lowercase();
        if matches!(role.as_str(), "none" | "presentation" | "generic") {
            // [Inherited presentation](https://www.w3.org/TR/wai-aria-1.2/#presentation)
            // can also strip the inner list's native items of their roles.
            // Do not infer them from an unrelated outer list.
            if parent == Some("list") && matches!(tag, "ul" | "ol" | "menu") {
                return Unknown;
            }
            // Focusability and global ARIA can restore native semantics.
            return if el.attrs.iter().any(|a| {
                let name = attr_name(a).as_markup_str();
                name.get(..5)
                    .is_some_and(|prefix| prefix.eq_ignore_ascii_case("aria-"))
                    || ["tabindex", "href", "contenteditable"]
                        .iter()
                        .any(|key| name.eq_ignore_ascii_case(key))
            }) {
                Unknown
            } else {
                Transparent
            };
        }
        // Only model roles with a known relationship or a familiar
        // intervening boundary. An unknown role may have its own diagnostic.
        let name = role.as_str();
        if parents(name).is_empty()
            && !REQUIRED_ITEMS
                .iter()
                .any(|(owners, items)| owners.contains(&name) || items.contains(&name))
            && !matches!(
                name,
                "button"
                    | "directory"
                    | "figure"
                    | "group"
                    | "link"
                    | "main"
                    | "navigation"
                    | "region"
                    | "tabpanel"
                    | "toolbar"
            )
        {
            return Unknown;
        }
        return Known(Cow::Owned(role));
    }
    let role = match tag {
        "ul" | "ol" | "menu" => "list",
        "li" if parent == Some("list") => "listitem",
        "fieldset" | "optgroup" | "details" => "group",
        "article" => "article",
        "table" => "table",
        // Presentational tables can lose the semantics of their parts.
        // See [WAI-ARIA](https://www.w3.org/TR/wai-aria-1.2/#presentation)
        // and the [HTML cell mapping](https://www.w3.org/TR/html-aria/#el-td).
        "thead" | "tbody" | "tfoot" if matches!(parent, Some("table" | "grid" | "treegrid")) => {
            "rowgroup"
        }
        "tr" if matches!(parent, Some("table" | "grid" | "treegrid" | "rowgroup")) => "row",
        "td" | "th" if parent == Some("row") => "cell",
        "thead" | "tbody" | "tfoot" | "tr" | "td" | "th" => return Transparent,
        "figure" => "figure",
        "select" => "listbox",
        "option" => "option",
        "input" => match attr(el, "type").and_then(literal) {
            Some(v) if v.eq_ignore_ascii_case("radio") => "radio",
            _ if matches!(attr(el, "type"), Some(Attribute::Dynamic { .. })) => return Unknown,
            _ => "input",
        },
        "a" if attr(el, "href").is_none() => return Transparent,
        "a" => "link",
        "button" => "button",
        "main" | "nav" | "body" | "html" | "dialog" | "img" => "other",
        "div" | "span" if attr(el, "aria-live").is_some() => {
            match attr(el, "aria-live").and_then(literal) {
                Some(value) if value.eq_ignore_ascii_case("off") => return Transparent,
                Some(value)
                    if value.eq_ignore_ascii_case("polite")
                        || value.eq_ignore_ascii_case("assertive") =>
                {
                    "live region"
                }
                _ => return Unknown,
            }
        }
        "div" | "span" | "li" => return Transparent,
        _ => return Unknown,
    };
    Known(Cow::Borrowed(role))
}

/// Index [aria-owns](https://www.w3.org/TR/wai-aria-1.2/#aria-owns)
/// in both source orders. Resolve one edge only, never walk an ID graph.
/// An unknown or ambiguous target could be supplied by a component.
#[derive(Default)]
struct Ownership<'a> {
    targets: HashMap<String, Option<&'a Element>>,
    claims: HashMap<String, bool>,
    dynamic: bool,
}

impl<'a> Ownership<'a> {
    fn collect(&mut self, nodes: &'a [Node]) {
        for node in nodes {
            match node {
                Node::Fragment(children) => self.collect(children),
                Node::Element(el) => {
                    if inactive(el) {
                        continue;
                    }
                    if let Some(id) = attr(el, "id").and_then(literal) {
                        self.targets
                            .entry(id)
                            .and_modify(|entry| *entry = None)
                            .or_insert(Some(el));
                    }
                    if let Some(a) = attr(el, "aria-owns") {
                        if let Some(ids) = literal(a) {
                            for id in ids.split_ascii_whitespace() {
                                self.claims
                                    .entry(id.to_owned())
                                    .and_modify(|unique| *unique = false)
                                    .or_insert(true);
                            }
                        } else {
                            self.dynamic = true;
                        }
                    }
                    self.collect(&el.children);
                }
                _ => {}
            }
        }
    }

    fn reparented(&self, el: &Element) -> bool {
        attr(el, "id").is_some_and(|a| {
            self.dynamic
                || (!self.claims.is_empty()
                    && literal(a).is_none_or(|id| self.claims.contains_key(&id)))
        })
    }

    fn include_owned(&self, el: &Element, owner: &str, seen: &mut Seen) {
        let Some(a) = attr(el, "aria-owns") else {
            return;
        };
        let Some(ids) = literal(a) else {
            seen.uncertain = true;
            return;
        };
        for id in ids.split_ascii_whitespace() {
            if let Some(Some(target)) = self.targets.get(id) {
                if self.claims.get(id) == Some(&true) && !std::ptr::eq(*target, el) {
                    if let Semantics::Known(role) = semantics(target, None) {
                        // A remote group can contain its own items. Do not
                        // recursively follow it, even if the ownership cycles.
                        seen.uncertain |= (role == "group" && accepts_group(owner))
                            || role == "rowgroup"
                            || target.children.iter().any(|n| !matches!(n, Node::Text(_)));
                        seen.consider(owner, &role, attr(target, "role").is_some());
                        continue;
                    }
                }
            }
            seen.uncertain = true;
        }
    }
}

/// Track the nine possible requirements, rather than storing every child
/// or repeatedly searching a subtree for each ancestor. A radio nested in
/// a list still belongs to its radiogroup. A tab behind a navigation landmark
/// can merit a parent hint without also calling the tablist empty.
#[derive(Default)]
struct Seen {
    contains: [bool; REQUIRED_ITEMS.len()],
    content: bool,
    uncertain: bool,
    direct_list_item: bool,
    mixed_list: bool,
}

fn accepts_group(owner: &str) -> bool {
    matches!(owner, "menu" | "menubar" | "listbox" | "tree" | "list")
}

impl Seen {
    fn consider(&mut self, owner: &str, role: &str, explicit: bool) {
        self.content = true;
        for (found, (_, roles)) in self.contains.iter_mut().zip(REQUIRED_ITEMS) {
            *found |= roles.contains(&role);
        }
        if owner == "list" {
            self.direct_list_item |= role == "listitem";
            self.mixed_list |= explicit && !matches!(role, "listitem" | "group");
        }
    }

    fn include_descendants(&mut self, children: &Seen) {
        for (found, nested) in self.contains.iter_mut().zip(children.contains) {
            *found |= nested;
        }
        self.uncertain |= children.uncertain;
    }

    fn check(&self, el: &Element, span: Span, owner: &str, grouped: bool, report: &mut Report<'_>) {
        // Empty popups can be populated on input. Only question content
        // that the author has actually supplied.
        if self.uncertain || !self.content {
            return;
        }
        let Some((found, (_, required))) = self
            .contains
            .iter()
            .zip(REQUIRED_ITEMS)
            .find(|(_, (containers, _))| containers.contains(&owner))
        else {
            return;
        };
        if !found {
            let expected = required.join("` or `");
            let message = if grouped {
                format!("no `{expected}` item found in this group inside `{owner}`")
            } else {
                format!("`{owner}` requires an item with role `{expected}`. Check its children")
            };
            let help = if owner == "tablist" {
                "Use links inside <nav> for separate pages. For tabs, check that each tab belongs to the list and switches a panel (WAI-ARIA 1.2 §5.2.6)."
            } else {
                "Check the rendered items and any aria-owns references. Prefer native HTML when possible (WAI-ARIA 1.2 §5.2.6)."
            };
            report(span, "a11y/role-children", &message, help);
        } else if self.direct_list_item && self.mixed_list && attr(el, "aria-owns").is_none() {
            report(span, "a11y/role-children",
                "expected only list items here. Check the other child roles",
                "Put other content inside a list item. Prefer <ul> with <li> for an unordered list (WCAG 1.3.1).");
        }
    }
}

type Report<'a> = dyn FnMut(Span, &'static str, &str, &str) + 'a;

/// The proposed ACT checks for [parents](https://www.w3.org/WAI/standards-guidelines/act/rules/ff89c9/proposed/)
/// and [owned items](https://www.w3.org/WAI/standards-guidelines/act/rules/bc4a75/proposed/)
/// consider accessible children more strictly than ARIA 1.2. Report review
/// hints for likely intervening roles, not a categorical WCAG failure.
fn walk(
    nodes: &[Node],
    parent: Option<&str>,
    owner: &str,
    index: &Ownership<'_>,
    seen: &mut Seen,
    report: &mut Report<'_>,
) {
    for node in nodes {
        let el = match node {
            Node::Element(el) => el,
            Node::Fragment(children) => {
                walk(children, parent, owner, index, seen, report);
                continue;
            }
            Node::Text(text) => {
                seen.content |= !text.value().trim().is_empty();
                continue;
            }
            Node::Block(_) => {
                seen.uncertain = true;
                continue;
            }
            _ => continue,
        };
        let moved = index.reparented(el);
        let role = match semantics(el, parent) {
            Semantics::Hidden => continue,
            Semantics::Deferred => {
                seen.uncertain = true;
                continue;
            }
            Semantics::Transparent if !moved => {
                seen.uncertain |= attr(el, "aria-owns").is_some();
                walk(&el.children, parent, owner, index, seen, report);
                continue;
            }
            Semantics::Transparent | Semantics::Unknown => {
                // A dynamic wrapper makes this relationship uncertain,
                // but a separate widget inside it remains checkable.
                seen.uncertain = true;
                walk(&el.children, None, "", index, &mut Seen::default(), report);
                continue;
            }
            Semantics::Known(role) => role,
        };
        let explicit = attr(el, "role");
        let suppressed = attr(el, "-a11y-ok").is_some();
        let span = match explicit {
            Some(Attribute::Static { value, .. }) if !suppressed => Some(value.span()),
            _ => None,
        };
        if moved || suppressed {
            seen.uncertain = true;
        } else {
            seen.consider(owner, &role, explicit.is_some());
            if let (Some(span), Some(parent)) = (span, parent) {
                let required = parents(&role);
                if !required.is_empty()
                    && !required.contains(&parent)
                    && !(role == "listitem" && parent == "group")
                {
                    let expected = if role == "listitem" {
                        "list".to_owned()
                    } else {
                        required.join("` or `")
                    };
                    report(span, "a11y/role-parent",
                        &format!("check the ARIA parent of `{role}`. Expected `{expected}`"),
                        "Look for an early closing tag, an intervening wrapper or an aria-owns reference. Verify the rendered tree (WAI-ARIA 1.2 §5.2.7).");
                }
            }
        }
        let grouped = role == "group" && accepts_group(owner) && !moved;
        let required_by = if grouped { owner } else { &role };
        let mut children = Seen::default();
        walk(
            &el.children,
            Some(&role),
            required_by,
            index,
            &mut children,
            report,
        );
        index.include_owned(el, required_by, &mut children);
        // A [button](https://www.w3.org/TR/wai-aria-1.2/#button) flattens
        // its contents. A dynamic caption cannot turn the button into a tab.
        if role != "button" {
            // A [link](https://html.spec.whatwg.org/multipage/text-level-semantics.html#the-a-element)
            // can contain an icon or a dynamic label, but an interactive
            // tab cannot be its child. Keep any explicit nested tab so
            // only its bad parent is reported.
            if role == "link" && owner == "tablist" {
                children.uncertain = false;
            }
            seen.include_descendants(&children);
        }
        if let Some(span) = span {
            children.check(el, span, required_by, grouped, report);
            // This group reports its own missing items. Avoid blaming
            // the containing widget again for the same omission.
            if grouped || (role == "rowgroup" && matches!(owner, "table" | "grid" | "treegrid")) {
                seen.uncertain = true;
            }
        }
    }
}

pub(super) fn check(nodes: &[Node], mut report: impl FnMut(Span, &'static str, &str, &str)) {
    // Native-only templates have no explicit roles to report.
    fn has_roles(nodes: &[Node]) -> bool {
        nodes.iter().any(|node| match node {
            Node::Fragment(children) => has_roles(children),
            Node::Element(el) => attr(el, "role").is_some() || has_roles(&el.children),
            _ => false,
        })
    }
    if !has_roles(nodes) {
        return;
    }
    let mut index = Ownership::default();
    index.collect(nodes);
    walk(nodes, None, "", &index, &mut Seen::default(), &mut report);
}

#[cfg(test)]
mod tests;
