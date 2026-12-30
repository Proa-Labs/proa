// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

//! [WAI-ARIA 1.2 §5.2.9](https://www.w3.org/TR/wai-aria-1.2/#childrenArePresentational)
//! allows a widget to present its descendants as a single control.
//! [Graphics-ARIA `graphics-symbol`](https://www.w3.org/TR/graphics-aria-1.0/#graphics-symbol)
//! and [DPUB-ARIA `doc-pagebreak`](https://www.w3.org/TR/dpub-aria-1.1/#doc-pagebreak)
//! also mark their children as presentational.
//! [ACT 307n5z](https://www.w3.org/WAI/standards-guidelines/act/rules/307n5z/)
//! checks for descendants in sequential focus navigation. Browsers vary,
//! so warn about the risk instead of predicting a particular announcement.

use super::{attr, focusable, value, Attribute, Element, Finding, Focus, Node};
use std::borrow::Cow;

mod visibility;
pub use visibility::InlineVisibility;

/// A [listbox](https://www.w3.org/WAI/ARIA/apg/patterns/listbox/)
/// can receive bubbled key events while focus moves between its options.
/// With [roving tabindex](https://www.w3.org/WAI/ARIA/apg/practices/keyboard-interface/#kbd_roving_tabindex),
/// look for a possible Tab stop in this listbox, including grouped options.
/// Check the options as if the listbox were open. A popup may start
/// hidden, so hiding the listbox itself should not trigger a hint about
/// its keyboard support. A hidden option inside it still cannot take focus.
/// Test the open popup in a browser to establish that the handler moves focus.
pub fn has_roving_option(listbox: &Element) -> bool {
    fn find(
        nodes: &[Node],
        parent: InlineVisibility,
        form: &mut super::Fieldset,
        editable: bool,
    ) -> bool {
        nodes.iter().any(|node| match node {
            Node::Fragment(children) => find(children, parent, form, editable),
            // A loop or component can supply the option at render time.
            // Ordinary text slots are not evidence of a Tab stop.
            Node::Block(expr) => super::possible_component(expr),
            Node::Element(el) => {
                let Some(mut form) = form.keyboard_child(el) else {
                    return false;
                };
                let editable = super::editable(el, editable);
                let visibility = parent.resolve(el);
                if visibility == InlineVisibility::DisplayNone
                    || el.name.as_markup_str().eq_ignore_ascii_case("template")
                {
                    return false;
                }
                match value(el, "role")
                    .as_deref()
                    .and_then(super::first_recognized_role)
                {
                    Some("option") if visibility == InlineVisibility::Visible => {
                        // An [invalid tabindex](https://html.spec.whatwg.org/multipage/interaction.html#attr-tabindex)
                        // falls back to the native button or link behavior.
                        let tag = el.name.as_markup_str();
                        let native = tag.eq_ignore_ascii_case("button")
                            || (super::href_can_focus(tag, editable) && attr(el, "href").is_some());
                        match attr(el, "tabindex") {
                            Some(Attribute::Dynamic { .. }) => true,
                            Some(Attribute::Static { value, .. }) => {
                                super::parse_tabindex(&value.value())
                                    .map_or(native, |index| index >= 0)
                            }
                            _ => native,
                        }
                    }
                    None | Some("group" | "presentation" | "none") => {
                        find(&el.children, visibility, &mut form, editable)
                    }
                    _ => false,
                }
            }
            _ => false,
        })
    }
    super::key_handler(listbox)
        && find(
            &listbox.children,
            InlineVisibility::Visible,
            &mut super::Fieldset::default(),
            super::editable(listbox, false),
        )
}

pub(super) fn html_tag(tag: &str) -> Cow<'_, str> {
    if tag.bytes().any(|c| c.is_ascii_uppercase()) {
        Cow::Owned(tag.to_ascii_lowercase())
    } else {
        Cow::Borrowed(tag)
    }
}

#[derive(Clone, Copy, Default)]
pub(super) enum Context {
    #[default]
    Ordinary,
    Presentational,
    // The HTML content model already rejects interactive descendants
    // and explicit tabindex inside a native button or anchor.
    Native,
    // An ordinary link has HTML constraints but does not itself flatten
    // its children. A role deeper in the link may still do so.
    InsideLink,
    Uncertain,
}

impl Context {
    pub(super) fn contextualize(self, el: &Element) -> Self {
        if el.name.as_markup_str().eq_ignore_ascii_case("template") {
            return Self::Uncertain;
        }
        if matches!(self, Self::Uncertain) || el.attrs.is_empty() {
            return self;
        }
        // A dynamic theme on a page wrapper cannot exclude a nested
        // widget. Defer when the target itself might disappear independently.
        if matches!(self, Self::Presentational | Self::Native)
            && ["hidden", "inert", "aria-hidden", "style"]
                .iter()
                .any(|key| matches!(attr(el, key), Some(Attribute::Dynamic { .. })))
        {
            return Self::Uncertain;
        }
        self
    }

    pub(super) fn children(self, el: &Element, tag: &str) -> Self {
        // Native [meter](https://html.spec.whatwg.org/multipage/rendering.html#the-meter-element-2)
        // and [progress](https://html.spec.whatwg.org/multipage/rendering.html#the-progress-element-2)
        // widgets do not normally render fallback children. The same does
        // not hold for a div with a meter or progressbar role.
        if matches!(self, Self::Uncertain)
            || matches!(tag, "meter" | "progress" | "datalist")
            || (matches!(self, Self::Native | Self::InsideLink)
                && super::super::is_interactive(tag, el))
        {
            return Self::Uncertain;
        }
        if tag == "button" || matches!(self, Self::Native) {
            return Self::Native;
        }
        let flat = matches!(self, Self::Presentational)
            || match attr(el, "role") {
                Some(Attribute::Static { value, .. }) => {
                    matches!(
                        super::first_recognized_role(&value.value()),
                        Some(
                            "button"
                                | "checkbox"
                                | "doc-pagebreak"
                                | "graphics-symbol"
                                | "img"
                                | "meter"
                                | "menuitemcheckbox"
                                | "menuitemradio"
                                | "option"
                                | "progressbar"
                                | "radio"
                                | "scrollbar"
                                | "separator"
                                | "slider"
                                | "switch"
                                | "tab"
                        )
                    )
                }
                None => tag == "option",
                _ => false,
            };
        match (flat, tag == "a" || matches!(self, Self::InsideLink)) {
            (true, true) => Self::Native,
            (true, false) => Self::Presentational,
            (false, true) => Self::InsideLink,
            (false, false) => Self::Ordinary,
        }
    }

    /// Unlike `aria-hidden`, this check concerns
    /// [sequential focus](https://html.spec.whatwg.org/multipage/interaction.html#sequential-focus-navigation)
    /// only. A negative `tabindex` can still accept programmatic focus.
    pub(super) fn nested(self, el: &Element, tag: &str, focus: Focus) -> Option<Finding> {
        match self {
            Self::Ordinary | Self::InsideLink | Self::Uncertain => return None,
            // An editing host, for example, can receive focus without
            // belonging to the HTML interactive content category.
            Self::Native
                if super::super::is_interactive(tag, el)
                    || matches!(attr(el, "tabindex"), Some(Attribute::Static { .. })) =>
            {
                return None
            }
            _ => {}
        }
        let tabindex = match attr(el, "tabindex") {
            Some(Attribute::Dynamic { .. }) => return None,
            Some(Attribute::Static { value, .. }) => {
                match super::parse_tabindex(&value.value()) {
                    Some(index) if index < 0 => return None,
                    Some(_) => true,
                    // An invalid value does not remove a native Tab stop.
                    None => false,
                }
            }
            _ => false,
        };
        if !focusable(el, tag, focus, tabindex) {
            return None;
        }
        Some(Finding {
            span: el.name.span(),
            code: "a11y/nested-focus",
            message: "Tab can reach a nested control that a screen reader may skip",
            help: "Move this control outside the surrounding widget so assistive technology can identify both controls (WCAG 4.1.2).",
        })
    }
}
