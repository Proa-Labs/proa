// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

use super::{value, Element};

/// Inline styles that remove potential keyboard targets. Only inspect
/// literal declarations. Stylesheets, scripts and computed values still
/// need testing in a browser.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum InlineVisibility {
    /// No static evidence of hiding.
    #[default]
    Visible,
    /// [Visibility](https://www.w3.org/TR/css-display-3/#visibility) is
    /// inherited. A descendant can set `visibility: visible` again.
    Hidden,
    /// [Display none](https://www.w3.org/TR/css-display-3/#valdef-display-none)
    /// prevents the entire subtree from generating boxes.
    DisplayNone,
}

/// Only top-level semicolons end [CSS declarations](https://www.w3.org/TR/css-syntax-3/#consume-a-declaration).
/// A variable or quoted font in another property must not mask a literal
/// `display: none`, or inject a fake declaration from inside a string.
fn declarations(css: &str) -> impl Iterator<Item = &str> {
    let mut quote = None;
    let mut depth = 0_usize;
    let mut escaped = false;
    css.split(move |ch| {
        if std::mem::take(&mut escaped) {
            return false;
        }
        match ch {
            '\\' => escaped = true,
            _ if quote == Some(ch) => quote = None,
            _ if quote.is_some() => {}
            '\'' | '"' => quote = Some(ch),
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth = depth.saturating_sub(1),
            ';' if depth == 0 => return true,
            _ => {}
        }
        false
    })
}

impl InlineVisibility {
    /// Apply simple declarations to the parent state in source order,
    /// respecting [!important](https://www.w3.org/TR/css-cascade-5/#important).
    pub fn resolve(self, el: &Element) -> Self {
        if self == Self::DisplayNone {
            return self;
        }
        let Some(mut css) = value(el, "style") else {
            return self;
        };
        // A comment can split a property name or hide a whole declaration.
        // Leave commented style attributes to a browser.
        if css.contains("/*") {
            return self;
        }
        css.make_ascii_lowercase();
        let (mut display, mut visibility) = (None, None);
        for part in declarations(&css) {
            let Some((property, raw)) = part.split_once(':') else {
                continue;
            };
            let (keyword, important) = match raw.split_once('!') {
                None => (raw, false),
                Some((s, priority)) if priority.trim_ascii() == "important" => (s, true),
                _ => continue,
            };
            let keyword = keyword.trim_ascii();
            // Do not erase a valid earlier declaration when the two
            // properties' hiding keywords have been swapped by mistake.
            let slot = match (property.trim_ascii(), keyword) {
                ("display", "" | "hidden" | "collapse" | "visible") => continue,
                ("display", _) => &mut display,
                (
                    "visibility",
                    "hidden" | "collapse" | "visible" | "inherit" | "unset" | "initial" | "revert"
                    | "revert-layer",
                ) => &mut visibility,
                _ => continue,
            };
            if important || !matches!(slot, Some((_, true))) {
                *slot = Some((keyword, important));
            }
        }
        if matches!(display, Some(("none", _))) {
            return Self::DisplayNone;
        }
        match visibility {
            Some(("hidden" | "collapse", _)) => Self::Hidden,
            Some(("visible" | "initial", _)) => Self::Visible,
            _ => self,
        }
    }
}
