// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

//! Check literal [HTML `lang` values](https://html.spec.whatwg.org/multipage/dom.html#attr-lang)
//! without a network request or language detection. An empty string means
//! "unknown", which can't establish a default language for a document.

use super::{attr, Attribute, Element, Finding};

mod subtags;

enum Invalid {
    Syntax,
    Unregistered,
    Subtag(&'static str),
    Duplicate,
}

/// [RFC 5646 §2.2.1](https://www.rfc-editor.org/rfc/rfc5646.html#section-2.2.1)
/// reserves four-letter codes and permits longer ones for future use.
/// Check the primary language against the bundled
/// [IANA registry](https://www.iana.org/assignments/language-subtag-registry/language-subtag-registry).
/// Deprecated entries remain valid. Call only with lowercase ASCII letters.
fn registered(language: &str) -> bool {
    let letter = |b: &u8| usize::from(*b - b'a');
    let (row, column, bit) = match language.as_bytes() {
        [a, b] => (0, letter(a), letter(b)),
        [a, b, c] => (1 + letter(a), letter(b), letter(c)),
        _ => return false,
    };
    subtags::ENDINGS[row][column] & (1 << bit) != 0
}

/// Check [BCP 47 subtag order and shape (RFC 5646 §2.1)](https://www.rfc-editor.org/rfc/rfc5646.html#section-2.1).
/// [RFC 5646 §2.2.9](https://www.rfc-editor.org/rfc/rfc5646.html#section-2.2.9)
/// also requires registered subtags and forbids duplicate variants and
/// extension singletons. We do not check recommended variant prefixes
/// or extension-specific rules. The ACT checks for [pages](https://www.w3.org/WAI/standards-guidelines/act/rules/bf051a/)
/// and [passages](https://www.w3.org/WAI/standards-guidelines/act/rules/de46e4/)
/// focus on the primary language. A tag like `en-US-GB` has a known primary
/// but two regions, so the separate syntax check still reports it.
/// Conversely, a grandfathered tag such as `i-lux` or a private-use tag
/// such as `x-company` can be valid without identifying a primary language
/// that assistive technology can use to choose a voice.
fn validate(mut value: String) -> Result<(), Invalid> {
    value.make_ascii_lowercase();
    let tag = value.as_str();
    if subtags::GRANDFATHERED.binary_search(&tag).is_ok() {
        return Ok(());
    }
    let parts = tag.split('-');
    if !parts
        .clone()
        .all(|s| (1..=8).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_alphanumeric()))
    {
        return Err(Invalid::Syntax);
    }
    let alpha = |s: &str| s.bytes().all(|b| b.is_ascii_alphabetic());
    let digits = |s: &str| s.bytes().all(|b| b.is_ascii_digit());
    let mut parts = parts.peekable();
    let lang = parts.next().ok_or(Invalid::Syntax)?;
    if lang == "x" {
        return parts.next().map(|_| ()).ok_or(Invalid::Syntax);
    }
    if lang.len() < 2 || !alpha(lang) {
        return Err(Invalid::Syntax);
    }
    if !registered(lang) {
        return Err(Invalid::Unregistered);
    }
    // An extended language has one required prefix, e.g. zh-cmn.
    // RFC 5646 §2.2.2 reserves the second and third positions permanently.
    // https://www.rfc-editor.org/rfc/rfc5646.html#section-2.2.2
    if let Some(ext) = parts.next_if(|s| s.len() == 3 && alpha(s)) {
        let pair = &tag[..lang.len() + 1 + ext.len()];
        known(
            subtags::EXTLANG,
            pair,
            "unrecognized language and extended language pair in `lang`",
        )?;
    }
    if let Some(script) = parts.next_if(|s| s.len() == 4 && alpha(s)) {
        known(
            subtags::SCRIPT,
            script,
            "unrecognized script code in `lang`",
        )?;
    }
    if let Some(region) =
        parts.next_if(|s| (s.len() == 2 && alpha(s)) || (s.len() == 3 && digits(s)))
    {
        known(
            subtags::REGION,
            region,
            "unrecognized region code in `lang`",
        )?;
    }
    let mut variants = std::collections::HashSet::new();
    while let Some(variant) =
        parts.next_if(|s| s.len() >= 5 || (s.len() == 4 && s.as_bytes()[0].is_ascii_digit()))
    {
        known(
            subtags::VARIANT,
            variant,
            "unrecognized language variant in `lang`",
        )?;
        if !variants.insert(variant) {
            return Err(Invalid::Duplicate);
        }
    }

    // Each singleton can introduce only one extension, ignoring case
    // (https://www.rfc-editor.org/rfc/rfc5646.html#section-2.2.6).
    // Private use consumes the rest of the tag.
    let mut seen = 0u64;
    while let Some(key) = parts.next() {
        if key.len() != 1 || parts.peek().is_none() {
            return Err(Invalid::Syntax);
        }
        if key == "x" {
            break;
        }
        // The singleton is one ASCII digit or letter, so its case-insensitive
        // base-36 index always fits in the mask.
        let index = char::from(key.as_bytes()[0])
            .to_digit(36)
            .ok_or(Invalid::Syntax)?;
        let bit = 1u64 << index;
        if seen & bit != 0 {
            return Err(Invalid::Duplicate);
        }
        if parts.peek().is_some_and(|s| s.len() == 1) {
            return Err(Invalid::Syntax);
        }
        seen |= bit;
        while parts.next_if(|s| s.len() >= 2).is_some() {}
    }
    Ok(())
}

fn known(list: &[&str], subtag: &str, message: &'static str) -> Result<(), Invalid> {
    list.binary_search(&subtag)
        .map(|_| ())
        .map_err(|_| Invalid::Subtag(message))
}

/// [WCAG 3.1.1 Language of Page](https://www.w3.org/TR/WCAG22/#language-of-page)
/// and [3.1.2 Language of Parts](https://www.w3.org/TR/WCAG22/#language-of-parts)
/// require the actual language to be determinable. A valid tag alone cannot
/// establish that it matches the text or a speech engine supports it.
///
/// Run in the per-element HTML pass, including templates and hidden
/// panels. A page can reveal them later without changing their language.
pub fn language(el: &Element) -> Option<Finding> {
    let page = el.name.as_markup_str().eq_ignore_ascii_case("html");
    if attr(el, "-a11y-ok").is_some() {
        return None;
    }
    let (span, issue) = match attr(el, "lang") {
        Some(Attribute::Dynamic { .. }) => return None,
        Some(Attribute::Static { value, .. }) => {
            let lang = value.value();
            if !page && lang.is_empty() {
                return None;
            }
            (value.span(), validate(lang).err()?)
        }
        _ if !page => return None,
        Some(Attribute::Bool { name }) => (name.span(), Invalid::Syntax),
        None => (el.name.span(), Invalid::Syntax),
    };
    let code = if page {
        "a11y/page-language"
    } else {
        "a11y/passage-language"
    };
    let (message, help) = match (page, issue) {
        (_, Invalid::Subtag(message)) => (
            message,
            "Check the IANA registry. For example, use lang=\"en-GB\" for British English (RFC 5646 §2.2.9)."
        ),
        (true, Invalid::Syntax) => (
            "<html> needs a valid language tag in `lang`",
            "Set lang=\"en\" for English or choose the BCP 47 tag for this page's language (WCAG 3.1.1, RFC 5646 §2.1).",
        ),
        (true, Invalid::Unregistered) => (
            "<html> needs a valid language tag. Proa doesn't recognize this code",
            "Use lang=\"en\" for English or check the subtags in the IANA registry (WCAG 3.1.1, RFC 5646 §2.2.9).",
        ),
        (true, Invalid::Duplicate) => (
            "the page language repeats a variant or extension",
            "Remove the repeated variant or extension key in `lang` (WCAG 3.1.1, RFC 5646 §2.2.9).",
        ),
        (false, Invalid::Duplicate) => (
            "this passage's language tag repeats a variant or extension",
            "Remove the repeated variant or extension key in `lang` (WCAG 3.1.2, RFC 5646 §2.2.9).",
        ),
        (false, Invalid::Syntax) => (
            "malformed `lang` on this passage",
            "Use a BCP 47 language tag such as lang=\"pt-BR\" (WCAG 3.1.2, RFC 5646 §2.1).",
        ),
        (false, Invalid::Unregistered) => (
            "Proa doesn't recognize this passage's language tag",
            "Use a BCP 47 language tag such as lang=\"nl\" for Dutch or check the IANA registry (WCAG 3.1.2, RFC 5646 §2.2.9).",
        ),
    };
    Some(Finding {
        span,
        code,
        message,
        help,
    })
}
