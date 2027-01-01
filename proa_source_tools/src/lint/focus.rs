// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

//! Hints about event handlers and focus in authored HTML. These cannot
//! establish that two handlers do the same thing, or that a keyboard
//! user can perform every action on the rendered page.

use super::{
    attr_name, push_expr_diag_with_severity, Attribute, Diagnostic, Element, HtmlRoot,
    MacroDialect, MacroInvocation, Node, Path, Severity, SpanOrigin, SuppressionComments,
};
use proa_dsl::consolidate::accessibility::{
    editable, href_can_focus, keyboard_targets, parse_tabindex, ClickScope, CompositeKeys,
    Fieldset, InlineVisibility,
};
use proc_macro2::Span;
use std::cell::OnceCell;

pub(super) fn check(
    path: &Path,
    inv: &MacroInvocation,
    root: &HtmlRoot,
    suppressions: &SuppressionComments,
    diagnostics: &mut Vec<Diagnostic>,
) {
    if inv.dialect != MacroDialect::Html {
        return;
    }
    let targets = OnceCell::new();
    walk(
        &root.nodes,
        &|id| {
            targets
                .get_or_init(|| keyboard_targets(root, ClickScope::default()))
                .contains(id)
        },
        // A component can supply the first summary to a parent details.
        &mut FocusScope {
            first_summary: true,
            ..FocusScope::default()
        },
        &mut |span, code, message, help| {
            push_expr_diag_with_severity(
                path,
                SpanOrigin::Macro(inv),
                diagnostics,
                suppressions,
                span,
                Severity::Info,
                code,
                message,
                help,
            );
        },
    );
}

type Report<'a> = dyn FnMut(Span, &'static str, &str, &str) + 'a;

#[derive(Clone, Copy, Default)]
struct FocusHandlers {
    focus: bool,
    blur: bool,
    key: bool,
}

/// [focusin](https://www.w3.org/TR/uievents/#event-type-focusin),
/// [focusout](https://www.w3.org/TR/uievents/#event-type-focusout)
/// and key events bubble from a focused descendant. Direct focus and
/// blur handlers can only be reached on their own focus target.
#[derive(Clone, Copy, Default)]
struct FocusScope {
    target: FocusHandlers,
    delegated: FocusHandlers,
    form: Fieldset,
    first_summary: bool,
    editable: bool,
    visibility: InlineVisibility,
    keys: CompositeKeys,
}

fn walk(
    nodes: &[Node],
    controlled: &impl Fn(&str) -> bool,
    ancestor: &mut FocusScope,
    report: &mut Report<'_>,
) {
    for node in nodes {
        match node {
            Node::Fragment(children) => walk(children, controlled, ancestor, report),
            Node::Element(el) => {
                let tag = el.name.as_markup_str();
                if [
                    "template", "noscript", "script", "style", "head", "meter", "progress",
                    "datalist",
                ]
                .iter()
                .any(|name| tag.eq_ignore_ascii_case(name))
                {
                    continue;
                }
                let mut events = Events::default();
                events.scope.delegated = ancestor.delegated;
                events.scope.editable = editable(el, ancestor.editable);
                let mut skip = false;
                let mut disabled = false;
                for a in &el.attrs {
                    let name = attr_name(a);
                    let key = name.as_markup_str();
                    let lower;
                    let key = if key.bytes().any(|c| c.is_ascii_uppercase()) {
                        lower = key.to_ascii_lowercase();
                        lower.as_str()
                    } else {
                        key
                    };
                    match key {
                        "hidden" | "inert" if !matches!(a, Attribute::Dynamic { .. }) => {
                            events.hidden = true;
                            break;
                        }
                        "aria-hidden" if matches!(a, Attribute::Static { value, .. } if value.value().eq_ignore_ascii_case("true")) =>
                        {
                            events.hidden = true;
                            break;
                        }
                        "-a11y-ok" => skip = true,
                        "disabled" => disabled = true,
                        "type"
                            if tag.eq_ignore_ascii_case("input")
                                && matches!(a, Attribute::Static { value, .. } if value.value().eq_ignore_ascii_case("hidden")) =>
                        {
                            skip = true
                        }
                        // Native [media controls](https://html.spec.whatwg.org/multipage/media.html#attr-media-controls)
                        // can receive focus. A dynamic boolean might be
                        // omitted, so require another focus path in that case.
                        "controls"
                            if !matches!(a, Attribute::Dynamic { .. })
                                && (tag.eq_ignore_ascii_case("audio")
                                    || tag.eq_ignore_ascii_case("video")) =>
                        {
                            events.focusable = true
                        }
                        "href" if href_can_focus(tag, events.scope.editable) => {
                            events.focusable = true
                        }
                        "tabindex" => {
                            events.focusable |= match a {
                                Attribute::Static { value, .. } => {
                                    parse_tabindex(&value.value()).is_some()
                                }
                                Attribute::Dynamic { .. } => true,
                                _ => false,
                            };
                        }
                        // A dynamic expression may create a focusable editor.
                        "contenteditable" if matches!(a, Attribute::Dynamic { .. }) => {
                            events.focusable = true
                        }
                        _ => {
                            if let Some(event) = key.strip_prefix("on") {
                                events
                                    .record(event.strip_prefix('-').unwrap_or(event), name.span());
                            }
                        }
                    }
                }
                // Hidden children still consume the first legend and
                // [first summary](https://html.spec.whatwg.org/multipage/interactive-elements.html#the-summary-element)
                // slots. Fragments share both slots with their siblings.
                events.scope.form = ancestor
                    .form
                    .enter(tag, disabled && tag.eq_ignore_ascii_case("fieldset"));
                events.scope.first_summary = tag.eq_ignore_ascii_case("details");
                let disclosure = tag.eq_ignore_ascii_case("summary")
                    && std::mem::take(&mut ancestor.first_summary);
                events.scope.visibility = ancestor.visibility.resolve(el);
                if events.hidden || events.scope.visibility == InlineVisibility::DisplayNone {
                    continue;
                }
                let visible = events.scope.visibility == InlineVisibility::Visible;
                // Within editable content the editing host receives the keys.
                // A nested editor inside a non-editable region can be a new host.
                events.focusable |= events.scope.editable && !ancestor.editable;
                let control = ["button", "input", "textarea", "select"]
                    .iter()
                    .any(|t| tag.eq_ignore_ascii_case(t));
                if control && (disabled || events.scope.form.controls_disabled()) {
                    continue;
                }
                events.focusable |= control || disclosure;
                // A button can handle focus while a span inside it handles
                // hover. A separate focus target needs its own keyboard path.
                if visible && events.focusable {
                    events.scope.target.focus |= events.scope.delegated.focus;
                    events.scope.target.blur |= events.scope.delegated.blur;
                    events.scope.target.key = events.scope.delegated.key;
                } else {
                    events.scope.target = ancestor.target;
                }
                if visible
                    && !skip
                    && (events.key.is_some() || events.enter.is_some() || events.leave.is_some())
                {
                    events.review(el, &tag.to_ascii_lowercase(), ancestor.keys, report);
                }
                // The player can take focus, but [media fallback](https://html.spec.whatwg.org/multipage/media.html#the-video-element)
                // is not displayed. Check handlers on the player itself only.
                if !el.children.is_empty()
                    && !tag.eq_ignore_ascii_case("video")
                    && !tag.eq_ignore_ascii_case("audio")
                {
                    // A sibling combobox can still handle keys for a
                    // visible option inside a visibility:hidden listbox.
                    events.scope.keys =
                        ancestor
                            .keys
                            .children(el, events.scope.visibility, controlled);
                    walk(&el.children, controlled, &mut events.scope, report);
                }
            }
            _ => {}
        }
    }
}

// A key event can bubble up from a child. A slot or component can add a
// focus target. An initially empty container might also gain one later.
fn plain_text(nodes: &[Node]) -> bool {
    fn has_text(nodes: &[Node]) -> Option<bool> {
        let mut found = false;
        for node in nodes {
            found |= match node {
                Node::Text(text) => !text.value().trim().is_empty(),
                Node::Fragment(children) => has_text(children)?,
                _ => return None,
            };
        }
        Some(found)
    }
    has_text(nodes) == Some(true)
}

#[derive(Default)]
struct Events {
    hidden: bool,
    focusable: bool,
    key: Option<Span>,
    click: bool,
    press: bool,
    enter: Option<Span>,
    leave: Option<Span>,
    scope: FocusScope,
}

impl Events {
    fn record(&mut self, event: &str, span: Span) {
        match event {
            "mouseover" | "mouseenter" | "pointerover" | "pointerenter" => self.enter = Some(span),
            "mouseout" | "mouseleave" | "pointerout" | "pointerleave" => self.leave = Some(span),
            "keydown" | "keyup" | "keypress" => {
                self.key = Some(span);
                self.scope.delegated.key = true;
            }
            "focus" => self.scope.target.focus = true,
            "blur" => self.scope.target.blur = true,
            "focusin" => self.scope.delegated.focus = true,
            "focusout" => self.scope.delegated.blur = true,
            "click" => self.click = true,
            "pointerdown" | "mousedown" => self.press = true,
            _ => {}
        }
    }

    /// A possible key handler on a focusable control can supplement
    /// pointer events. Only a keyboard test can establish equivalence
    /// under [WCAG 2.1.1](https://www.w3.org/TR/WCAG22/#keyboard).
    fn review(&self, el: &Element, tag: &str, keys: CompositeKeys, report: &mut Report<'_>) {
        let plain = matches!(
            tag,
            "div"
                | "a"
                | "table"
                | "span"
                | "summary"
                | "p"
                | "ul"
                | "ol"
                | "li"
                | "section"
                | "h1"
                | "h2"
                | "h3"
                | "h4"
                | "h5"
                | "h6"
        );
        if plain && !self.focusable {
            if let Some(span) = self.key {
                if !self.click && plain_text(&el.children) {
                    report(span, "a11y/key-target",
                        "this key handler is on an element with no apparent focus target",
                        "Use a button for an action, or provide a focusable control that receives the key event. Check keyboard operation (WCAG 2.1.1).");
                }
            }
        }
        // [SCR20](https://www.w3.org/WAI/WCAG22/Techniques/client-side-script/SCR20)
        // pairs mouseover with focus and mouseout with blur. A separate
        // keyboard shortcut may serve the same purpose.
        // A lone exit handler can cancel a press without changing anything on hover.
        if self.key.is_some()
            || self.scope.target.key
            || keys.handles(el, self.scope.visibility)
            || (self.press && self.enter.is_none())
            || !(self.focusable || plain && plain_text(&el.children))
        {
            return;
        }
        if let Some(span) = self
            .enter
            .filter(|_| !self.scope.target.focus)
            .or_else(|| self.leave.filter(|_| !self.scope.target.blur))
        {
            report(span, "a11y/hover-keyboard",
                "check whether this hover behavior also works with a keyboard",
                "Use a focusable control and pair pointer entry with focus and exit with blur, or provide an equivalent keyboard action (WCAG 2.1.1, SCR20).");
        }
    }
}

#[cfg(test)]
mod tests;
