// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

//! [WAI-ARIA 1.2 §5.2.9](https://www.w3.org/TR/wai-aria-1.2/#childrenArePresentational)
//! allows a widget to present its descendants as a single control.
//! [ACT 307n5z](https://www.w3.org/WAI/standards-guidelines/act/rules/307n5z/)
//! checks for descendants in sequential focus navigation. Browsers vary,
//! so warn about the risk instead of predicting a particular announcement.

use super::{attr, focusable, value, Attribute, Element, Finding};
use std::borrow::Cow;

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
    pub(super) fn visible(self, el: &Element) -> Self {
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
        if let Some(css) = value(el, "style") {
            for declaration in css.to_ascii_lowercase().split(';') {
                if let Some((property, value)) = declaration.split_once(':') {
                    if matches!(property.trim(), "display" | "visibility")
                        && ["none", "hidden", "collapse"]
                            .iter()
                            .any(|s| value.trim_start().starts_with(s))
                    {
                        return Self::Uncertain;
                    }
                }
            }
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
                    let role = value.value();
                    role.split_ascii_whitespace().next().is_some_and(|first| {
                        [
                            "button",
                            "checkbox",
                            "img",
                            "meter",
                            "menuitemcheckbox",
                            "menuitemradio",
                            "option",
                            "progressbar",
                            "radio",
                            "scrollbar",
                            "separator",
                            "slider",
                            "switch",
                            "tab",
                        ]
                        .iter()
                        .any(|r| first.eq_ignore_ascii_case(r))
                    })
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
    pub(super) fn nested(
        self,
        el: &Element,
        tag: &str,
        disabled: bool,
        focus_host: bool,
    ) -> Option<Finding> {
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
        if !focusable(el, tag, disabled, focus_host, tabindex) {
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
