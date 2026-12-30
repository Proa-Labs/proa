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

mod visibility;
pub use visibility::InlineVisibility;

/// A [checkbox](https://www.w3.org/TR/html-aria/#el-input-checkbox)
/// can be an option. An enabled input may take focus unless its type is
/// [hidden](https://html.spec.whatwg.org/multipage/input.html#hidden-state-(type=hidden)),
/// which even an explicit tabindex cannot override. A dynamic type might
/// render as a visible control. The caller already checked disabled state.
fn option_can_tab(el: &Element, inherited_editable: bool) -> bool {
    let tag = el.name.as_markup_str();
    let input = tag.eq_ignore_ascii_case("input");
    if input && value(el, "type").is_some_and(|kind| kind.eq_ignore_ascii_case("hidden")) {
        return false;
    }
    // An [invalid tabindex](https://html.spec.whatwg.org/multipage/interaction.html#attr-tabindex)
    // falls back to the native behavior.
    match attr(el, "tabindex") {
        Some(Attribute::Dynamic { .. }) => return true,
        Some(Attribute::Static { value, .. }) => {
            if let Some(index) = super::parse_tabindex(&value.value()) {
                return index >= 0;
            }
        }
        _ => {}
    }
    // An [editing host](https://html.spec.whatwg.org/multipage/interaction.html#editing-host)
    // is a focus target. Its editable descendants normally are not.
    let editable = super::editable(el, inherited_editable);
    input
        || tag.eq_ignore_ascii_case("button")
        || (editable && !inherited_editable)
        || matches!(attr(el, "contenteditable"), Some(Attribute::Dynamic { .. }))
        || (super::href_can_focus(tag, editable) && attr(el, "href").is_some())
}

/// A [listbox](https://www.w3.org/WAI/ARIA/apg/patterns/listbox/)
/// can receive bubbled key events while focus moves between its options.
/// With [roving tabindex](https://www.w3.org/WAI/ARIA/apg/practices/keyboard-interface/#kbd_roving_tabindex),
/// look for a possible Tab stop in this listbox, including grouped options.
/// Check the options as if the listbox were open. A popup may start
/// hidden, so hiding the listbox itself should not trigger a hint about
/// its keyboard support. A hidden option inside it still cannot take focus.
/// Pass the [fieldset state](super::Fieldset) and [editability](super::editable)
/// inherited by the listbox's children.
/// Test the open popup in a browser to establish that the handler moves focus.
pub fn has_roving_option(listbox: &Element, mut form: super::Fieldset, editable: bool) -> bool {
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
                let visibility = parent.resolve(el);
                let tag = el.name.as_markup_str();
                if visibility == InlineVisibility::DisplayNone {
                    return false;
                }
                let can_tab =
                    || visibility == InlineVisibility::Visible && option_can_tab(el, editable);
                match attr(el, "role") {
                    Some(Attribute::Static { value, .. }) => {
                        match super::first_recognized_role(&value.value()) {
                            Some("option") => return can_tab(),
                            None | Some("group" | "presentation" | "none") => {}
                            _ => return false,
                        }
                    }
                    // A dynamic role could be an option or a wrapper around options.
                    Some(Attribute::Dynamic { .. }) if can_tab() => return true,
                    _ => {}
                }
                // Text and fallback markup do not supply live controls.
                !el.children.is_empty()
                    && !super::separate_content(el)
                    && !matches!(
                        super::html_tag(tag).as_ref(),
                        "datalist" | "meter" | "progress" | "audio" | "video"
                    )
                    && find(
                        &el.children,
                        visibility,
                        &mut form,
                        super::editable(el, editable),
                    )
            }
            _ => false,
        })
    }
    super::key_handler(listbox)
        && find(
            &listbox.children,
            InlineVisibility::Visible,
            &mut form,
            editable,
        )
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

    pub(super) fn children(self, el: &Element, tag: &str, visible: bool) -> Self {
        // Native [meter](https://html.spec.whatwg.org/multipage/rendering.html#the-meter-element-2)
        // and [progress](https://html.spec.whatwg.org/multipage/rendering.html#the-progress-element-2)
        // widgets do not normally render fallback children. The same does
        // not hold for a div with a meter or progressbar role.
        // [Media fallback](super::media_fallback) cannot normally be tabbed to.
        // WebKit can still activate an invisible link with Tab and Enter
        // inside a video without controls. Keep that nested-focus warning.
        if matches!(self, Self::Uncertain)
            || matches!(tag, "meter" | "progress" | "datalist" | "audio")
            || (tag == "video" && attr(el, "controls").is_some())
        {
            return Self::Uncertain;
        }
        if !visible {
            return self;
        }
        if matches!(self, Self::Native | Self::InsideLink) && super::super::is_interactive(tag, el)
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
