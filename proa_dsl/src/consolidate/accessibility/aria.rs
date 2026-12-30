// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

//! Selected role-specific properties. A legal value alone is insufficient.
//! For example, a link has no pressed state, even when the value is `true`.
//! See [WCAG 4.1.2](https://www.w3.org/TR/WCAG22/#name-role-value) and
//! [ARIA in HTML §4](https://www.w3.org/TR/html-aria/#docconformance).

use super::{
    attr, first_recognized_role, focus_target, native_control, statically_present, Attribute,
    ControlFlow, Element, Finding,
};

/// [WAI-ARIA 1.2 §5.4](https://www.w3.org/TR/wai-aria-1.2/#role_definitions)
/// lists each role's required, supported **and inherited** states and
/// properties. This table covers non-global properties. Leave global
/// attributes, extension semantics and context-dependent cases alone.
///
/// In particular, [aria-checked](https://www.w3.org/TR/wai-aria-1.2/#aria-checked)
/// applies to a tree item or option as well as a checkbox. Only a toggle
/// button uses [aria-pressed](https://www.w3.org/TR/wai-aria-1.2/#aria-pressed).
fn mismatch(property: &str, role: &str) -> Option<&'static str> {
    // Keep the property in the message even on toolchains where the
    // underline of a dashed attribute ends at its first token.
    macro_rules! supported {
        ($($name:literal => $roles:pat),+ $(,)?) => {
            match property {
                $($name if !matches!(role, $roles) =>
                    Some(concat!($name, " is not supported by this role")),)+
                _ => None,
            }
        };
    }

    supported! {
        "aria-activedescendant" => "application" | "combobox" | "grid" | "group" | "listbox"
            | "menu" | "menubar" | "radiogroup" | "row" | "searchbox" | "spinbutton" | "tablist"
            | "textbox" | "toolbar" | "tree" | "treegrid",
        "aria-autocomplete" => "combobox" | "searchbox" | "textbox",
        "aria-checked" => "checkbox" | "menuitemcheckbox" | "menuitemradio" | "option" | "radio"
            | "switch" | "treeitem",
        "aria-colcount" => "grid" | "table" | "treegrid",
        "aria-colindex" => "cell" | "columnheader" | "gridcell" | "row" | "rowheader",
        "aria-colspan" => "cell" | "columnheader" | "gridcell" | "rowheader",
        "aria-expanded" => "application" | "button" | "checkbox" | "columnheader" | "combobox"
            | "gridcell" | "link" | "listbox" | "menuitem" | "menuitemcheckbox" | "menuitemradio"
            | "row" | "rowheader" | "switch" | "tab" | "treeitem",
        "aria-level" => "heading" | "listitem" | "row" | "treeitem",
        "aria-modal" => "alertdialog" | "dialog",
        "aria-multiline" => "searchbox" | "textbox",
        "aria-multiselectable" => "grid" | "listbox" | "tablist" | "tree" | "treegrid",
        "aria-orientation" => "listbox" | "menu" | "menubar" | "radiogroup" | "scrollbar"
            | "separator" | "slider" | "tablist" | "toolbar" | "tree" | "treegrid",
        "aria-placeholder" => "searchbox" | "textbox",
        "aria-posinset" => "article" | "listitem" | "menuitem" | "menuitemcheckbox" | "menuitemradio"
            | "option" | "radio" | "row" | "tab" | "treeitem",
        "aria-pressed" => "button",
        "aria-readonly" => "checkbox" | "columnheader" | "combobox" | "grid" | "gridcell" | "listbox"
            | "radiogroup" | "rowheader" | "searchbox" | "slider" | "spinbutton" | "switch" | "textbox" | "treegrid",
        "aria-required" => "checkbox" | "columnheader" | "combobox" | "gridcell" | "listbox"
            | "radiogroup" | "rowheader" | "searchbox" | "spinbutton" | "switch" | "textbox" | "tree" | "treegrid",
        "aria-rowcount" => "grid" | "table" | "treegrid",
        "aria-rowindex" => "cell" | "columnheader" | "gridcell" | "row" | "rowheader",
        "aria-rowspan" => "cell" | "columnheader" | "gridcell" | "rowheader",
        "aria-selected" => "columnheader" | "gridcell" | "option" | "row" | "rowheader" | "tab" | "treeitem",
        "aria-setsize" => "article" | "listitem" | "menuitem" | "menuitemcheckbox" | "menuitemradio"
            | "option" | "radio" | "row" | "tab" | "treeitem",
        "aria-sort" => "columnheader" | "rowheader",
        "aria-valuemax" => "meter" | "progressbar" | "scrollbar" | "separator" | "slider" | "spinbutton",
        "aria-valuemin" => "meter" | "progressbar" | "scrollbar" | "separator" | "slider" | "spinbutton",
        "aria-valuenow" => "meter" | "progressbar" | "scrollbar" | "separator" | "slider" | "spinbutton",
        "aria-valuetext" => "meter" | "progressbar" | "scrollbar" | "separator" | "slider" | "spinbutton",
    }
}

/// Infer only stable [HTML-AAM mappings](https://www.w3.org/TR/html-aam-1.0/#html-element-role-mappings).
/// Cells can belong to a grid. An input with a list can be a combobox.
/// Media without an explicit role has no corresponding role and can
/// still use global attributes. See [audio](https://www.w3.org/TR/html-aria/#el-audio).
fn property_role(el: &Element, tag: &str) -> Option<&'static str> {
    if let Some(role) = attr(el, "role") {
        let Attribute::Static { value, .. } = role else {
            return None;
        };
        let role = first_recognized_role(&value.value())?;
        return (!matches!(role, "none" | "presentation")
            && !role.starts_with("graphics-")
            && !role.starts_with("doc-"))
        .then_some(role);
    }
    match tag {
        "a" if statically_present(el, "href") => Some("link"),
        "audio" | "video" => Some(""),
        "button" => Some("button"),
        "textarea" => Some("textbox"),
        "progress" => Some("progressbar"),
        "meter" => Some("meter"),
        "dialog" => Some("dialog"),
        "option" => Some("option"),
        "hr" => Some("separator"),
        "input" if attr(el, "list").is_none() => match attr(el, "type") {
            Some(Attribute::Static { value, .. }) => super::super::input_role(Some(&value.value())),
            Some(Attribute::Dynamic { .. }) => None,
            _ => Some("textbox"),
        },
        _ if super::is_heading(tag) => Some("heading"),
        _ => None,
    }
}

/// Only check selected host elements with explicit role allowlists.
/// [Textareas](https://www.w3.org/TR/html-aria/#el-textarea) are textboxes.
/// [Buttons](https://www.w3.org/TR/html-aria/#el-button) admit several other
/// interactive roles. [Headings](https://www.w3.org/TR/html-aria/#el-h1-h6)
/// may be tabs, presentational or subtitles. These are authoring constraints,
/// separate from the role browsers actually expose.
fn role_override(el: &Element, tag: &str) -> Option<Finding> {
    if !matches!(tag, "button" | "textarea") && !super::is_heading(tag) {
        return None;
    }
    let Some(Attribute::Static { value, .. }) = attr(el, "role") else {
        return None;
    };
    let role = first_recognized_role(&value.value())?;
    let (message, help) = match tag {
        "button" if !matches!(role, "button" | "checkbox" | "combobox" | "gridcell" | "link"
            | "menuitem" | "menuitemcheckbox" | "menuitemradio" | "option" | "radio"
            | "separator" | "slider" | "switch" | "tab" | "treeitem") => (
            "this role is not allowed on a button",
            "Keep the native button semantics. If the button belongs in a heading, put it inside the heading (ARIA in HTML §4)."),
        "textarea" if role != "textbox" => (
            "this role is not allowed on a textarea",
            "Remove the role to keep the native text field semantics (ARIA in HTML §4)."),
        tag if super::is_heading(tag) && !matches!(role, "heading" | "none" | "presentation" | "tab" | "doc-subtitle") => (
            "this role is not allowed on a heading",
            "If the heading is interactive, put a button or link inside it (ARIA in HTML §4)."),
        _ => return None,
    };
    Some(Finding {
        span: value.span(),
        code: "a11y/role-override",
        message,
        help,
    })
}

/// [WAI-ARIA 1.2 §6.7](https://www.w3.org/TR/wai-aria-1.2/#aria-activedescendant)
/// keeps DOM focus on the owner. External controllers can focus a sibling
/// popup's items without focusing the popup itself.
pub(super) fn properties(
    el: &Element,
    tag: &str,
    editable: bool,
    report: &mut impl FnMut(Finding) -> ControlFlow<()>,
) -> ControlFlow<()> {
    if let Some(finding) = role_override(el, tag) {
        report(finding)?;
    }
    let mut known = None;
    for attribute in &el.attrs {
        let Attribute::Static { name, value } = attribute else {
            continue;
        };
        let mut key = name.as_markup_str();
        if !key
            .get(..5)
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case("aria-"))
        {
            continue;
        }
        let normalized;
        if key.bytes().any(|c| c.is_ascii_uppercase()) {
            normalized = key.to_ascii_lowercase();
            key = &normalized;
        }
        if mismatch(key, "").is_none() {
            continue;
        }
        let role = *known.get_or_insert_with(|| property_role(el, tag));
        if let Some(message) = role.and_then(|role| mismatch(key, role)) {
            report(Finding {
                span: name.span(), code: "a11y/role-property", message,
                help: match key {
                    "aria-pressed" => "Use a toggle button for an on/off action. Remove aria-pressed from links that only navigate (WAI-ARIA 1.2 §6.7).",
                    "aria-sort" => "Put aria-sort on the sorted column or row header, even if a button inside it changes the order (WAI-ARIA 1.2 §6.7).",
                    "aria-checked" => "Use a checkbox or radio for a choice, or aria-pressed on a toggle button (WAI-ARIA 1.2 §6.7).",
                    _ => "Remove the property or use a control that supports this state (WAI-ARIA 1.2 §5.4).",
                },
            })?;
        } else if key == "aria-activedescendant"
            && role.is_some()
            && !value.value().trim_ascii().is_empty()
            && !editable
            && !native_control(el)
            && !focus_target(el)
            && !tag.contains('-')
        {
            report(Finding {
                span: name.span(), code: "a11y/active-descendant-focus",
                message: "aria-activedescendant needs an owner that can receive focus",
                help: "Keep DOM focus on the controlling field or give the composite a focus path and keyboard handling (WCAG 2.1.1, WAI-ARIA 1.2).",
            })?;
        }
    }
    ControlFlow::Continue(())
}
