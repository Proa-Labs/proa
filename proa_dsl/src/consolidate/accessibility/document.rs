// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

//! Page-wide effects of metadata and media, including markup outside the accessibility tree.

use super::{attr, statically_present, value, Attribute, Cell, ControlFlow, Element, Finding};

/// Inactive [hidden](https://html.spec.whatwg.org/multipage/interaction.html#the-hidden-attribute)
/// subtrees can still play sound. [Inert](https://html.spec.whatwg.org/multipage/interaction.html#the-inert-attribute)
/// subtrees can also display motion, but their controls cannot be operated.
#[derive(Clone, Copy, Default)]
pub(super) struct Context {
    hidden: bool,
    inert: bool,
    noscript: bool,
}

#[derive(Default)]
pub(super) struct Refresh {
    ordinary: Cell<bool>,
    fallback: Cell<bool>,
}

impl Context {
    pub(super) fn enter(self, el: &Element, tag: &str) -> Self {
        Self {
            hidden: self.hidden || statically_present(el, "hidden"),
            inert: self.inert || statically_present(el, "inert"),
            noscript: self.noscript || tag == "noscript",
        }
    }

    pub(super) fn inactive(self) -> bool {
        self.hidden || self.inert
    }

    pub(super) fn check(
        self,
        el: &Element,
        tag: &str,
        refresh: &Refresh,
        report: &mut impl FnMut(Finding) -> ControlFlow<()>,
    ) -> ControlFlow<()> {
        match tag {
            "meta" => {
                // A refresh in [noscript] only takes effect without scripting.
                // https://html.spec.whatwg.org/multipage/scripting.html#the-noscript-element
                let seen = if self.noscript && !refresh.ordinary.get() {
                    &refresh.fallback
                } else {
                    &refresh.ordinary
                };
                if let Some(finding) = metadata(el, seen).filter(|_| attr(el, "-a11y-ok").is_none())
                {
                    report(finding)?;
                }
            }
            "audio" | "video" | "marquee" if attr(el, "-a11y-ok").is_none() => {
                playback(self, el, tag, report)?;
            }
            _ => {}
        }
        ControlFlow::Continue(())
    }
}

/// The [viewport property parser](https://www.w3.org/TR/2016/WD-css-device-adapt-1-20160329/#parsing-algorithm)
/// accepts numeric prefixes, e.g. `maximum-scale=2x`. For both zoom
/// checks, unknown keywords have the same effect as `no`. Restrict the
/// numeric parser to decimal forms, including a complete exponent.
fn viewport_scale(raw: &str) -> f64 {
    if raw.eq_ignore_ascii_case("yes") {
        return 1.0;
    }
    if raw.eq_ignore_ascii_case("device-width") || raw.eq_ignore_ascii_case("device-height") {
        return 10.0;
    }
    let digits = |c: char| c.is_ascii_digit();
    let mut tail = raw
        .strip_prefix(['+', '-'])
        .unwrap_or(raw)
        .trim_start_matches(digits);
    if let Some(fraction) = tail.strip_prefix('.') {
        tail = fraction.trim_start_matches(digits);
    }
    if let Some(power) = tail.strip_prefix(['e', 'E']) {
        let exponent = power.strip_prefix(['+', '-']).unwrap_or(power);
        let rest = exponent.trim_start_matches(digits);
        if exponent.len() > rest.len() {
            tail = rest;
        }
    }
    raw[..raw.len() - tail.len()].parse().unwrap_or(0.0)
}

/// [WCAG 1.4.4 Resize Text](https://www.w3.org/TR/WCAG22/#resize-text) calls
/// for resizing up to 200%. Follow [ACT b4f0c3](https://www.w3.org/WAI/standards-guidelines/act/rules/b4f0c3/)
/// for literal limits. The [viewport translation rules](https://www.w3.org/TR/2016/WD-css-device-adapt-1-20160329/#meta-properties)
/// explain why `maximum-scale=yes` means 1 and negative scales are dropped.
/// Some browsers override author restrictions. Test real zoom and clipping.
fn limits_zoom(content: &str) -> bool {
    let mut fixed = false;
    let mut capped = false;
    // Commas are standard. Some engines also accept semicolons. A value
    // ends at whitespace, even without a comma before the next property.
    let boundary = |c: char| c.is_ascii_whitespace() || c == '=';
    for mut group in content.split([',', ';']) {
        while let Some((key, rest)) = group.trim_start_matches(boundary).split_once('=') {
            let Some(key) = key.split_ascii_whitespace().next() else {
                break;
            };
            let rest = rest.trim_start_matches(boundary);
            if rest.is_empty() {
                break;
            }
            let (raw, next) = rest.split_once(boundary).unwrap_or((rest, ""));
            group = next;
            // Last declaration of each setting wins.
            if key.eq_ignore_ascii_case("user-scalable") {
                fixed = viewport_scale(raw).abs() < 1.0;
            } else if key.eq_ignore_ascii_case("maximum-scale") {
                capped = (0.0..2.0).contains(&viewport_scale(raw));
            }
        }
    }
    fixed || capped
}

/// Read the delay as in the [HTML shared declarative refresh steps](https://html.spec.whatwg.org/multipage/semantics.html#shared-declarative-refresh-steps).
/// Fractions are discarded. An invalid delay does not consume the first
/// refresh. This source check cannot resolve a destination against the
/// document URL or determine whether the browser will follow it.
fn delay(content: &str) -> Option<u64> {
    let input = content.trim_ascii_start();
    let rest = input.trim_start_matches(|c: char| c.is_ascii_digit());
    let digits = &input[..input.len() - rest.len()];
    if digits.is_empty() && !rest.starts_with('.') {
        return None;
    }
    let tail = rest.trim_start_matches(|c: char| c.is_ascii_digit() || c == '.');
    if !tail.is_empty()
        && !tail.starts_with([';', ','])
        && !tail.starts_with(|c: char| c.is_ascii_whitespace())
    {
        return None;
    }
    // A delay that overflows u64 already exceeds the twenty-hour exception.
    Some(if digits.is_empty() {
        0
    } else {
        digits.parse().unwrap_or(u64::MAX)
    })
}

/// [SC 2.2.1 Timing Adjustable](https://www.w3.org/TR/WCAG22/#timing-adjustable)
/// exempts time limits *longer* than 20 hours. An immediate redirect also
/// leaves no reading deadline. See [F40](https://www.w3.org/WAI/WCAG22/Techniques/failures/F40)
/// for redirects and [F41](https://www.w3.org/WAI/WCAG22/Techniques/failures/F41)
/// for reloads. Account for the first refresh even if its advisory is suppressed.
fn metadata(el: &Element, refresh_seen: &Cell<bool>) -> Option<Finding> {
    let content = attr(el, "content")?;
    if value(el, "name").is_some_and(|name| name.eq_ignore_ascii_case("viewport")) {
        let Attribute::Static { value: content, .. } = content else {
            return None;
        };
        return limits_zoom(&content.value()).then_some(Finding {
            span: content.span(),
            code: "a11y/viewport-zoom",
            message: "this viewport can prevent users from zooming to 200%",
            help: "Remove user-scalable and maximum-scale restrictions. Check that text still works at 200% zoom (WCAG 1.4.4).",
        });
    }
    if refresh_seen.get() {
        return None;
    }
    let certain = match attr(el, "http-equiv")? {
        Attribute::Static { value, .. } if value.value().eq_ignore_ascii_case("refresh") => true,
        Attribute::Dynamic { .. } => false,
        _ => return None,
    };
    let Attribute::Static { value: content, .. } = content else {
        // Bare content is empty and cannot schedule anything. A dynamic
        // delay could take precedence over any later directive.
        refresh_seen.set(matches!(content, Attribute::Dynamic { .. }));
        return None;
    };
    let seconds = delay(&content.value())?;
    refresh_seen.set(true);
    if !certain || !(1..=72_000).contains(&seconds) {
        return None;
    }
    Some(Finding {
        span: content.span(),
        code: "a11y/timed-refresh",
        message: "a refresh delay can reload or redirect the page while someone is reading",
        help: "Offer a link or a refresh button. If a time limit is necessary, check the controls and exceptions in WCAG 2.2.1.",
    })
}

/// [SC 1.4.2 Audio Control](https://www.w3.org/TR/WCAG22/#audio-control)
/// applies if audible autoplay lasts more than three seconds. Check for
/// [native playback controls](https://html.spec.whatwg.org/multipage/media.html#attr-media-controls)
/// before asking the author to verify duration, audio and custom controls.
/// Muting addresses sound only. Looping motion may still need a pause
/// mechanism under [SC 2.2.2](https://www.w3.org/TR/WCAG22/#pause-stop-hide).
/// See also [F16](https://www.w3.org/WAI/WCAG22/Techniques/failures/F16).
fn playback(
    page: Context,
    el: &Element,
    tag: &str,
    report: &mut impl FnMut(Finding) -> ControlFlow<()>,
) -> ControlFlow<()> {
    if tag == "marquee" && !page.hidden && !el.children.is_empty() {
        report(Finding {
            span: el.name.span(),
            code: "a11y/auto-motion",
            message: "a marquee scrolls automatically",
            help: "Use static content or let readers pause, stop or hide moving information (WCAG 2.2.2).",
        })?;
    }
    if !matches!(tag, "audio" | "video") || (!page.inactive() && attr(el, "controls").is_some()) {
        return ControlFlow::Continue(());
    }
    let Some(Attribute::Static { name, .. } | Attribute::Bool { name }) = attr(el, "autoplay")
    else {
        return ControlFlow::Continue(());
    };
    if attr(el, "muted").is_none() {
        report(Finding {
            span: name.span(),
            code: "a11y/audio-autoplay",
            message: "autoplay may start sound without usable native controls",
            help: "Let visitors start playback. Sound that starts automatically and lasts over three seconds needs pause, stop or independent volume control (WCAG 1.4.2).",
        })?;
    }
    if tag == "video" && !page.hidden && statically_present(el, "loop") {
        report(Finding {
            span: name.span(),
            code: "a11y/auto-motion",
            message: "this video loops automatically without usable native controls",
            help: "Expose controls or let visitors start playback. Check moving information lasting over five seconds alongside other content (WCAG 2.2.2).",
        })?;
    }
    ControlFlow::Continue(())
}
