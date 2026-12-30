// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

//! Preserve table relationships under [WCAG 1.3.1](https://www.w3.org/TR/WCAG22/#info-and-relationships).
//! A template can prove a broken reference in a closed table, but it
//! cannot establish what a screen reader will announce in the final grid.

use super::{aria_hidden, attr, content, hidden, named, value, Attribute, Element, Finding, Node};
use std::collections::{HashMap, HashSet};
use std::ops::ControlFlow;

#[derive(Default)]
struct Table<'a> {
    rows: Vec<Vec<&'a Element>>,
    opaque: bool,
    complex: bool,
    has_colgroup: bool,
}

impl<'a> Table<'a> {
    /// Walk only the structural layers of the [table model](https://html.spec.whatwg.org/multipage/tables.html#table-model).
    /// A component at row level can supply a header. A component inside
    /// a cell can supply its contents, but not a sibling header. Headers in
    /// nested tables cannot supply a target in their containing table.
    fn collect(&mut self, nodes: &'a [Node], row: Option<usize>) {
        for node in nodes {
            match node {
                Node::Fragment(children) => self.collect(children, row),
                Node::Element(el) => {
                    let tag = el.name.as_markup_str();
                    let lower;
                    let tag = if tag.bytes().any(|b| b.is_ascii_uppercase()) {
                        lower = tag.to_ascii_lowercase();
                        lower.as_str()
                    } else {
                        tag
                    };
                    // A hidden caption or inert template cannot supply a header.
                    if matches!(tag, "caption" | "template" | "script" | "style") {
                        continue;
                    }
                    if hidden(el) || aria_hidden(el) {
                        self.opaque = true;
                        continue;
                    }
                    self.complex |= [
                        "role",
                        "style",
                        "colspan",
                        "rowspan",
                        "hidden",
                        "inert",
                        "aria-hidden",
                    ]
                    .iter()
                    .any(|key| attr(el, key).is_some());
                    match (tag, row) {
                        ("thead" | "tbody" | "tfoot", None) => self.collect(&el.children, None),
                        ("tr", None) => {
                            let index = self.rows.len();
                            self.rows.push(Vec::new());
                            self.collect(&el.children, Some(index));
                        }
                        ("th" | "td", Some(i)) => self.rows[i].push(el),
                        ("colgroup", None) => self.has_colgroup = true,
                        _ => self.opaque = true,
                    }
                }
                Node::Text(s) if s.value().trim().is_empty() => {}
                _ => self.opaque = true,
            }
        }
    }

    /// [ACT d0f69e](https://www.w3.org/WAI/standards-guidelines/act/rules/d0f69e/)
    /// checks that each header has an associated cell. Limit inference to a
    /// single header row followed solely by data cells. An explicit
    /// [headers list overrides position](https://html.spec.whatwg.org/multipage/tables.html#algorithm-for-assigning-header-cells).
    fn columns(&self, report: &mut impl FnMut(Finding) -> ControlFlow<()>) -> ControlFlow<()> {
        let Some((head, rows)) = self.rows.split_first() else {
            return ControlFlow::Continue(());
        };
        if self.opaque
            || self.complex
            || head.is_empty()
            || rows.iter().all(Vec::is_empty)
            || head.iter().any(|el| {
                !el.name.as_markup_str().eq_ignore_ascii_case("th")
                    || attr(el, "headers").is_some()
                    || value(el, "scope").is_some_and(|s| !s.eq_ignore_ascii_case("col"))
                    || matches!(attr(el, "scope"), Some(Attribute::Dynamic { .. }))
            })
            || rows
                .iter()
                .flatten()
                .any(|el| !el.name.as_markup_str().eq_ignore_ascii_case("td"))
        {
            return ControlFlow::Continue(());
        }

        let mut assigned = vec![false; head.len()];
        let mut explicit = HashSet::new();
        for row in rows {
            for (column, cell) in row.iter().enumerate() {
                match attr(cell, "headers") {
                    // Don't turn an opted-out reference into a warning on
                    // a different cell that happens to head its column.
                    Some(_) if attr(cell, "-a11y-ok").is_some() => return ControlFlow::Continue(()),
                    Some(Attribute::Static { value, .. }) => {
                        explicit.extend(value.value().split_ascii_whitespace().map(str::to_owned));
                    }
                    Some(_) => return ControlFlow::Continue(()),
                    None if column < assigned.len() => assigned[column] = true,
                    None => {}
                }
            }
        }
        for (header, used) in head.iter().zip(assigned) {
            if !used
                && attr(header, "-a11y-ok").is_none()
                && (content(&header.children) || named(header))
                && !value(header, "id").is_some_and(|id| explicit.contains(&id))
            {
                report(Finding {
                    span: header.name.span(),
                    code: "a11y/table-column",
                    message: "this column header has no apparent data cell",
                    help: "Check the number of cells in each row and any explicit headers lists. Remove unused column headings (WCAG 1.3.1).",
                })?;
            }
        }
        ControlFlow::Continue(())
    }
}

/// The [HTML scope keywords](https://html.spec.whatwg.org/multipage/tables.html#attr-th-scope)
/// belong on header cells. See also [technique H63](https://www.w3.org/WAI/WCAG22/Techniques/html/H63).
fn invalid_scope(el: &Element, group_possible: bool) -> Option<Finding> {
    let span = match attr(el, "scope")? {
        Attribute::Dynamic { .. } => return None,
        Attribute::Bool { name } => name.span(),
        Attribute::Static { value, .. } => {
            let scope = value.value();
            if el.name.as_markup_str().eq_ignore_ascii_case("th")
                && scope.eq_ignore_ascii_case("colgroup")
                && !group_possible
            {
                return Some(Finding {
                    span: value.span(), code: "a11y/table-scope",
                    message: "scope=\"colgroup\" has no column group in this table",
                    help: "Add a <colgroup> for the columns this header covers or use scope=\"col\" for one column (HTML §4.9.10).",
                });
            }
            if el.name.as_markup_str().eq_ignore_ascii_case("th")
                && ["row", "col", "rowgroup", "colgroup"]
                    .iter()
                    .any(|s| scope.eq_ignore_ascii_case(s))
            {
                return None;
            }
            value.span()
        }
    };
    Some(Finding {
        span, code: "a11y/table-scope",
        message: "invalid table header scope",
        help: "Use scope on a <th> with row, col, rowgroup or colgroup. Omit scope on data cells (HTML §4.9.10, WCAG 1.3.1).",
    })
}

/// Respect [WAI-ARIA 1.2 §4.1 role fallbacks](https://www.w3.org/TR/wai-aria-1.2/#introroles).
/// No recognized token leaves the native semantics in place. A browser
/// supporting [DPUB](https://www.w3.org/TR/dpub-aria-1.1/) or
/// [graphics](https://www.w3.org/TR/graphics-aria-1.0/) can ignore a later
/// table role. On cells, allow a header fallback for browsers without
/// that extension. In both cases, avoid a warning if support is uncertain.
fn role_matches(el: &Element, native: &str, expected: &[&str]) -> bool {
    let roles = value(el, "role").unwrap_or_default();
    let role = roles
        .split_ascii_whitespace()
        .find(|token| {
            super::super::VALID_ARIA_ROLES
                .iter()
                .any(|r| r.eq_ignore_ascii_case(token))
                || (native == "table"
                    && (token.eq_ignore_ascii_case("image")
                        || ["doc-", "graphics-"].iter().any(|prefix| {
                            token
                                .get(..prefix.len())
                                .is_some_and(|s| s.eq_ignore_ascii_case(prefix))
                        })))
        })
        .unwrap_or(native);
    expected.iter().any(|r| r.eq_ignore_ascii_case(role))
}

/// Use a native `th` for [HTML header IDs](https://html.spec.whatwg.org/multipage/tables.html#attr-tdth-headers).
/// For accessibility advice, also allow a data cell that may expose an
/// explicit header role, as in [ACT a25f45](https://www.w3.org/WAI/standards-guidelines/act/rules/a25f45/).
fn possible_header(el: &Element) -> bool {
    el.name.as_markup_str().eq_ignore_ascii_case("th")
        || matches!(attr(el, "role"), Some(Attribute::Dynamic { .. }))
        || role_matches(el, "cell", &["columnheader", "rowheader"])
}

struct Link {
    id: String,
    targets: String,
    span: proc_macro2::Span,
}

/// A header may not target itself, even through other headers
/// ([HTML §4.9.11](https://html.spec.whatwg.org/multipage/tables.html#attr-tdth-headers)).
/// Follow each edge once, without Rust recursion on long, flat tables.
/// A reference to a header on the active path closes a cycle. A reference
/// to an already completed branch is simply a shared header.
fn cycles(links: &[Link], report: &mut impl FnMut(Finding) -> ControlFlow<()>) -> ControlFlow<()> {
    if links.len() < 2 {
        return ControlFlow::Continue(());
    }
    let index: HashMap<_, _> = links
        .iter()
        .enumerate()
        .map(|(i, link)| (link.id.as_str(), i))
        .collect();
    #[derive(Clone, Copy, PartialEq)]
    enum State {
        New,
        Active,
        Done,
    }
    let mut states = vec![State::New; links.len()];
    let mut stack = Vec::new();
    for (start, link) in links.iter().enumerate() {
        if states[start] != State::New {
            continue;
        }
        stack.push((start, link.targets.split_ascii_whitespace(), false));
        states[start] = State::Active;
        while let Some((source, tokens, reported)) = stack.last_mut() {
            let Some(token) = tokens.next() else {
                states[*source] = State::Done;
                stack.pop();
                continue;
            };
            let Some(&target) = index.get(token) else {
                continue;
            };
            match states[target] {
                State::New => {
                    states[target] = State::Active;
                    stack.push((
                        target,
                        links[target].targets.split_ascii_whitespace(),
                        false,
                    ));
                }
                State::Active if !*reported => {
                    *reported = true;
                    report(Finding {
                    span: links[*source].span, code: "a11y/table-headers",
                    message: "these headers reference one another in a cycle",
                    help: "Remove the reference that leads back to this header through other headers (HTML §4.9.11, WCAG 1.3.1).",
                    })?;
                }
                State::Active | State::Done => {}
            }
        }
    }
    ControlFlow::Continue(())
}

/// HTML [requires unique IDs](https://html.spec.whatwg.org/multipage/dom.html#the-id-attribute).
/// The [header algorithm](https://html.spec.whatwg.org/multipage/tables.html#algorithm-for-assigning-header-cells)
/// looks up the first matching element in the document before checking its
/// table. Even a hidden element or one outside the table can take the ID.
/// Build this index once per template, only for literal header references.
fn duplicate_ids(nodes: &[Node]) -> HashSet<String> {
    let mut seen = HashSet::new();
    let mut duplicates = HashSet::new();
    let mut pending = vec![nodes];
    while let Some(nodes) = pending.pop() {
        for node in nodes {
            match node {
                Node::Fragment(children) => pending.push(children),
                Node::Element(el) => {
                    if let Some(previous) = value(el, "id").and_then(|id| seen.replace(id)) {
                        duplicates.insert(previous);
                    }
                    // Count the element itself but skip [template contents](https://html.spec.whatwg.org/multipage/scripting.html#template-contents)
                    // and text-only content in a scripting-enabled document.
                    if !el.children.is_empty()
                        && ![
                            "template",
                            "script",
                            "style",
                            "title",
                            "textarea",
                            "iframe",
                            "noscript",
                            "noembed",
                            "noframes",
                            "xmp",
                            "plaintext",
                        ]
                        .iter()
                        .any(|name| el.name.as_markup_str().eq_ignore_ascii_case(name))
                    {
                        pending.push(&el.children);
                    }
                }
                _ => {}
            }
        }
    }
    duplicates
}

/// Check explicit links independently of column inference. [Technique H43](https://www.w3.org/WAI/WCAG22/Techniques/html/H43)
/// uses a space-separated list of header IDs. IDs are case-sensitive.
pub(super) fn check(
    template: &super::Template<'_>,
    el: &Element,
    report: &mut impl FnMut(Finding) -> ControlFlow<()>,
) -> ControlFlow<()> {
    if matches!(attr(el, "role"), Some(Attribute::Dynamic { .. }))
        || !role_matches(el, "table", &["table", "grid", "treegrid"])
    {
        return ControlFlow::Continue(());
    }
    let mut table = Table::default();
    table.collect(&el.children, None);
    let duplicate = |token: &str| {
        template
            .table_duplicate_ids
            .get_or_init(|| duplicate_ids(&template.root.nodes))
            .contains(token)
    };
    let mut ids = HashSet::new();
    for cell in table.rows.iter().flatten() {
        if possible_header(cell) {
            match attr(cell, "id") {
                Some(Attribute::Dynamic { .. }) => table.opaque = true,
                Some(Attribute::Static { value, .. }) => {
                    ids.insert(value.value());
                }
                _ => {}
            }
        }
    }

    let mut infer_columns = true;
    let mut links = Vec::new();
    for cell in table.rows.iter().flatten() {
        if attr(cell, "-a11y-ok").is_some() {
            continue;
        }
        if let Some(finding) = invalid_scope(cell, table.has_colgroup || table.opaque) {
            report(finding)?;
        }
        let Some(Attribute::Static { value: headers, .. }) = attr(cell, "headers") else {
            continue;
        };
        let id = value(cell, "id");
        let list = headers.value();
        let mut valid_list = true;
        let mut seen = HashSet::new();
        for token in list.split_ascii_whitespace() {
            let (message, help) = if id.as_deref() == Some(token) {
                ("headers refers to the cell itself",
                 "Remove this cell's own id from headers. Reference another header in this table (WCAG 1.3.1).")
            } else if !seen.insert(token) {
                (
                    "headers lists the same header more than once",
                    "List each header id only once in headers (HTML §4.9.11).",
                )
            } else if duplicate(token) {
                ("headers refers to an ID used by more than one element",
                 "Give the header a unique id across the page and update headers to match (HTML §3.2.6, WCAG 1.3.1).")
            } else if !table.opaque && !ids.contains(token) {
                ("an ID in headers does not match a header in this table",
                 "Match each id to one <th> in this table. Check spelling and case, or omit headers for a simple table (WCAG 1.3.1, H43).")
            } else {
                continue;
            };
            valid_list = false;
            infer_columns = false;
            report(Finding {
                span: headers.span(),
                code: "a11y/table-headers",
                message,
                help,
            })?;
            break;
        }
        // Only discard the list that already earned a warning. Scope typos
        // and unrelated cells cannot break a known cycle between headers.
        if valid_list && cell.name.as_markup_str().eq_ignore_ascii_case("th") {
            if let Some(id) = id {
                links.push(Link {
                    id,
                    targets: list,
                    span: headers.span(),
                });
            }
        }
    }
    cycles(&links, report)?;
    if infer_columns {
        table.columns(report)?;
    }
    ControlFlow::Continue(())
}
