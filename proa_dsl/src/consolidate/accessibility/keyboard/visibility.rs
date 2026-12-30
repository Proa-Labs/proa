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

/// [CSS Syntax §4.3.2](https://www.w3.org/TR/css-syntax-3/#consume-comments)
/// consumes comments between tokens. Preserve a boundary so `dis/**/play`
/// cannot become `display`. Keep quoted strings intact. Replace [unquoted
/// URL tokens](https://www.w3.org/TR/css-syntax-3/#consume-a-url-token) with
/// `url()` so brackets, semicolons and comment markers inside the URL cannot
/// change where the next declaration starts.
fn prepare_declarations(css: &str) -> String {
    let mut out = String::with_capacity(css.len());
    let mut chars = css.chars().peekable();
    let mut quote = None;
    while let Some(ch) = chars.next() {
        match ch {
            '\\' => {
                out.push(ch);
                out.extend(chars.next());
                continue;
            }
            _ if quote == Some(ch) => quote = None,
            _ if quote.is_some() => {}
            '\'' | '"' => quote = Some(ch),
            '(' if url_function(&out) => {
                let first = chars.clone().find(|c| !c.is_ascii_whitespace());
                if !matches!(first, Some('\'' | '"')) {
                    out.push('(');
                    while let Some(c) = chars.next() {
                        match c {
                            '\\' => {
                                chars.next();
                            }
                            ')' => {
                                out.push(')');
                                break;
                            }
                            _ => {}
                        }
                    }
                    continue;
                }
            }
            '/' if chars.next_if_eq(&'*').is_some() => {
                out.push(' ');
                while let Some(c) = chars.next() {
                    if c == '*' && chars.next_if_eq(&'/').is_some() {
                        break;
                    }
                }
                continue;
            }
            _ => {}
        }
        out.push(ch);
    }
    out
}

/// A [URL token](https://www.w3.org/TR/css-syntax-3/#consume-an-ident-like-token)
/// requires the whole identifier `url`. An ordinary function such as
/// `myurl` follows the usual comment and delimiter rules.
fn url_function(before: &str) -> bool {
    before.strip_suffix("url").is_some_and(|prefix| {
        !prefix.ends_with(|ch: char| {
            ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_') || !ch.is_ascii()
        })
    })
}

/// Substitutions are [resolved after the cascade](https://www.w3.org/TR/css-variables-1/#invalid-variables).
/// Do not assume an earlier hiding declaration still wins in that case.
fn substitution(value: &str) -> bool {
    value.split_ascii_whitespace().any(|token| {
        token.starts_with("var(") || token.starts_with("env(") || token.starts_with("attr(")
    })
}

/// A [declared value](https://www.w3.org/TR/css-cascade-5/#declared) has
/// to match the property's grammar. `display:none;display:bogus` still
/// hides the subtree, even if the invalid value has higher priority.
/// Follow [CSS Display §2](https://www.w3.org/TR/css-display-3/#the-display-properties)
/// for unordered keywords. Also allow [MathML §4.1](https://www.w3.org/TR/mathml-core/#x4-1-the-display-block-math-and-display-inline-math-value)
/// and [grid lanes](https://drafts.csswg.org/css-grid-3/#valdef-display-grid-lanes)
/// in engines that implement them.
fn display_value(value: &str) -> bool {
    if substitution(value) {
        return true;
    }
    match value {
        "none"
        | "contents"
        | "initial"
        | "inherit"
        | "unset"
        | "revert"
        | "revert-layer"
        | "revert-rule"
        | "inline-block"
        | "inline-table"
        | "inline-flex"
        | "inline-grid"
        | "inline-grid-lanes"
        | "table-row-group"
        | "table-header-group"
        | "table-footer-group"
        | "table-row"
        | "table-cell"
        | "table-column-group"
        | "table-column"
        | "table-caption"
        | "ruby-base"
        | "ruby-text"
        | "ruby-base-container"
        | "ruby-text-container"
        | "-webkit-box"
        | "-webkit-inline-box"
        | "-webkit-flex"
        | "-webkit-inline-flex" => {
            return true;
        }
        "" => return false,
        _ => {}
    }
    let (mut outside, mut inside, mut list_item) = (false, None, false);
    for token in value.split_ascii_whitespace() {
        match token {
            "block" | "inline" | "run-in" if !outside => outside = true,
            "flow" | "flow-root" | "table" | "flex" | "grid" | "ruby" | "math" | "grid-lanes"
                if inside.is_none() =>
            {
                inside = Some(token)
            }
            "list-item" if !list_item => list_item = true,
            _ => return false,
        }
    }
    !list_item || matches!(inside, None | Some("flow" | "flow-root"))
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
        css.make_ascii_lowercase();
        if css.contains("/*") || css.contains("url(") {
            css = prepare_declarations(&css);
        }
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
            let slot = match (property.trim_ascii(), keyword) {
                ("display", keyword) if display_value(keyword) => &mut display,
                ("visibility", keyword) if substitution(keyword) => &mut visibility,
                (
                    "visibility",
                    "hidden" | "collapse" | "visible" | "inherit" | "unset" | "initial" | "revert"
                    | "revert-layer" | "revert-rule",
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
            Some((keyword, _)) if substitution(keyword) => Self::Visible,
            _ => self,
        }
    }
}
