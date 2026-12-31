// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

//! Accessibility hints shared by HTML expansion and source tooling.
//!
//! Look for missing *sources* of a name within one template. The browser
//! computes the actual name after composition, CSS, and script execution.
//! See [Accessible Name and Description Computation §4.3.2](https://www.w3.org/TR/accname-1.2/#computation-steps).
//!
//! [WCAG 4.1.2 Name, Role, Value](https://www.w3.org/TR/WCAG22/#name-role-value)
//! calls for programmatically determinable names. The checks below look for
//! likely omissions. Test the final name and
//! [keyboard operation (SC 2.1.1)](https://www.w3.org/TR/WCAG22/#keyboard)
//! in the composed document.

mod document;

use super::{is_heading, Attribute, Element, HtmlRoot, Node, Warning};
use proc_macro2::Span;
use std::{
    borrow::Cow,
    cell::{Cell, OnceCell},
    collections::HashSet,
    ops::ControlFlow,
};

mod aria;

/// One advisory, with the same code and remediation in both consumers.
pub struct Finding {
    pub span: Span,
    pub code: &'static str,
    pub message: &'static str,
    pub help: &'static str,
}

impl Finding {
    pub fn warning(self) -> Warning {
        super::emit_warning(
            self.span,
            self.code,
            &format!("{}: {}\nhelp: {}", self.code, self.message, self.help),
        )
    }
}

mod page;
pub use page::language;

fn attr<'a>(el: &'a Element, key: &str) -> Option<&'a Attribute> {
    el.attrs.iter().find(|a| {
        let (Attribute::Static { name, .. }
        | Attribute::Dynamic { name, .. }
        | Attribute::Bool { name }) = a;
        name.as_markup_str().eq_ignore_ascii_case(key)
    })
}

/// Resolve a literal HTML role list in author order, following
/// [WAI-ARIA 1.2 §4.1](https://www.w3.org/TR/wai-aria-1.2/#introroles)
/// and [ACT 674b10](https://www.w3.org/WAI/standards-guidelines/act/rules/674b10/).
/// [ARIA in HTML](https://www.w3.org/TR/html-aria/#el-img) uses `image`
/// as a synonym of `img`. Return the ARIA 1.2 spelling for both.
/// The actual accessible role can still
/// depend on the host element and browser support for extensions.
pub fn first_recognized_role(value: &str) -> Option<&'static str> {
    value.split_ascii_whitespace().find_map(|token| {
        if token.eq_ignore_ascii_case("image") {
            return Some("img");
        }
        super::VALID_ARIA_ROLES
            .iter()
            .chain(super::EXTENDED_ARIA_ROLES)
            .copied()
            .find(|name| name.eq_ignore_ascii_case(token))
    })
}

/// A present, dynamic source can provide text at render time.
fn has_text(el: &Element, name: &str) -> bool {
    match attr(el, name) {
        Some(Attribute::Static { value, .. }) => !value.value().trim().is_empty(),
        Some(Attribute::Dynamic { .. }) => true,
        _ => false,
    }
}

fn value(el: &Element, name: &str) -> Option<String> {
    match attr(el, name)? {
        Attribute::Static { value, .. } => Some(value.value()),
        _ => None,
    }
}

/// [HTML §13.1.2](https://html.spec.whatwg.org/multipage/syntax.html#syntax-tag-name)
/// treats ASCII case as insignificant in tag names. Keep IDs case-sensitive.
fn html_tag(tag: &str) -> Cow<'_, str> {
    if tag.bytes().any(|c| c.is_ascii_uppercase()) {
        Cow::Owned(tag.to_ascii_lowercase())
    } else {
        Cow::Borrowed(tag)
    }
}

fn named(el: &Element) -> bool {
    ((has_text(el, "aria-label") || has_text(el, "aria-labelledby")) && !prohibits_name(el))
        || has_text(el, "title")
}

/// [ARIA in HTML §4.1](https://www.w3.org/TR/html-aria/#docconformance-naming)
/// forbids aria-label and aria-labelledby on roles whose
/// [name from](https://www.w3.org/TR/wai-aria-1.2/#namefromprohibited) is prohibited.
/// Limit implicit roles to unambiguous HTML elements. Header, footer,
/// editable content and custom elements can have context-dependent roles.
///
/// - The [HTML `time` element](https://www.w3.org/TR/html-aria/#el-time)
///   prohibits naming even though the standalone [ARIA 1.2 `time` role](https://www.w3.org/TR/wai-aria-1.2/#time)
///   permits author names. Repeating the native role preserves the HTML rule.
/// - [HTML-AAM §3.6.108](https://www.w3.org/TR/html-aam-1.0/#att-popover)
///   maps an implicit generic role to a nameable group on a popover.
fn prohibits_name(el: &Element) -> bool {
    if let Some(role) = attr(el, "role") {
        let Attribute::Static { value, .. } = role else {
            return false;
        };
        let value = value.value();
        let first = first_recognized_role(&value);
        return (first == Some("time") && el.name.as_markup_str().eq_ignore_ascii_case("time"))
            || matches!(
                first,
                Some(
                    "caption"
                        | "code"
                        | "deletion"
                        | "emphasis"
                        | "generic"
                        | "insertion"
                        | "none"
                        | "paragraph"
                        | "presentation"
                        | "strong"
                        | "subscript"
                        | "superscript"
                )
            );
    }
    if attr(el, "contenteditable").is_some() {
        return false;
    }
    const GENERIC: &[&str] = &[
        "b", "bdi", "bdo", "body", "data", "div", "i", "pre", "q", "samp", "small", "span", "u",
    ];
    const UNNAMED: &[&str] = &[
        "abbr",
        "caption",
        "cite",
        "code",
        "del",
        "em",
        "figcaption",
        "ins",
        "kbd",
        "label",
        "legend",
        "mark",
        "p",
        "rp",
        "rt",
        "s",
        "strong",
        "sub",
        "sup",
        "time",
        "var",
    ];
    let tag = html_tag(el.name.as_markup_str());
    UNNAMED.contains(&tag.as_ref())
        || (GENERIC.contains(&tag.as_ref()) && attr(el, "popover").is_none())
}

fn prohibited_name(el: &Element) -> Option<Finding> {
    let attr = attr(el, "aria-label").or_else(|| attr(el, "aria-labelledby"))?;
    if !prohibits_name(el) {
        return None;
    }
    let (Attribute::Static { name, .. }
    | Attribute::Dynamic { name, .. }
    | Attribute::Bool { name }) = attr;
    Some(Finding {
        span: name.span(),
        code: "a11y/prohibited-name",
        message: "this role does not allow an ARIA name",
        help: "Label the actual control, use an appropriate semantic element, or remove the redundant name (ARIA in HTML §4.1).",
    })
}

/// [WCAG 2.5.3 Label in Name](https://www.w3.org/TR/WCAG22/#label-in-name).
/// A literal aria-label replaces the text a speech-input user sees.
/// Restrict this comparison to plain labels. Punctuation, case, single
/// letters used as icons, and other [symbolic text](https://www.w3.org/WAI/WCAG22/Understanding/label-in-name.html)
/// are unreliable evidence.
/// aria-labelledby takes precedence and may refer outside the template.
fn label_in_name(el: &Element, tag: &str) -> Option<Finding> {
    if !(matches!(tag, "button" | "summary") || (tag == "a" && attr(el, "href").is_some())) {
        return None;
    }
    let Attribute::Static {
        name,
        value: label_attr,
    } = attr(el, "aria-label")?
    else {
        return None;
    };
    // In a [select-only combobox](https://www.w3.org/WAI/ARIA/apg/patterns/combobox/)
    // the text can be a changing value, just as it can on a slider.
    if matches!(attr(el, "role"), Some(Attribute::Dynamic { .. }))
        || matches!(
            value(el, "role").as_deref().and_then(first_recognized_role),
            Some("combobox" | "slider")
        )
    {
        return None;
    }
    let [Node::Text(label)] = el.children.as_slice() else {
        return None;
    };
    let label = label.value();
    let accessible = label_attr.value();
    if attr(el, "aria-labelledby").is_some()
        || label.chars().filter(|c| c.is_alphabetic()).nth(1).is_none()
        || accessible.trim().is_empty()
    {
        return None;
    }
    let normalize = |s: &str| {
        s.chars()
            .filter(|c| c.is_alphanumeric())
            .flat_map(char::to_lowercase)
            .collect::<String>()
    };
    (!normalize(&accessible).contains(&normalize(&label))).then_some(Finding {
        span: name.span(),
        code: "a11y/label-in-name",
        message: "aria-label appears to replace the visible label",
        help: "Keep the visible words in the accessible name so voice commands work, or remove the override (WCAG 2.5.3).",
    })
}

/// [HTML autofill detail tokens](https://html.spec.whatwg.org/multipage/form-control-infrastructure.html#autofill).
/// Check spelling and order only. Whether a field collects the user's own
/// details and the chosen purpose matches them needs context. See
/// [WCAG 1.3.5 Identify Input Purpose](https://www.w3.org/TR/WCAG22/#identify-input-purpose)
/// and [failure F107](https://www.w3.org/WAI/WCAG22/Techniques/failures/F107).
fn valid_autocomplete(tag: &str, value: &str) -> bool {
    const FIELDS: &str = "name honorific-prefix given-name additional-name family-name \
        honorific-suffix nickname username new-password current-password one-time-code \
        organization-title organization street-address address-line1 address-line2 \
        address-line3 address-level4 address-level3 address-level2 address-level1 \
        country country-name postal-code cc-name cc-given-name cc-additional-name \
        cc-family-name cc-number cc-exp cc-exp-month cc-exp-year cc-csc cc-type \
        transaction-currency transaction-amount language bday bday-day bday-month \
        bday-year sex url photo";
    const CONTACT: &str = "tel tel-country-code tel-national tel-area-code tel-local \
        tel-local-prefix tel-local-suffix tel-extension email impp";

    let lower = value.to_ascii_lowercase();
    if matches!(lower.trim_ascii(), "on" | "off") {
        return true;
    }
    let mut tokens = lower.split_ascii_whitespace().peekable();
    tokens.next_if(|token| token.starts_with("section-"));
    tokens.next_if(|token| matches!(*token, "shipping" | "billing"));
    let recipient =
        tokens.next_if(|token| matches!(*token, "home" | "work" | "mobile" | "fax" | "pager"));
    let Some(field) = tokens.next() else {
        return false;
    };
    if tag != "select" {
        tokens.next_if_eq(&"webauthn");
    }
    tokens.next().is_none()
        && (CONTACT.split_ascii_whitespace().any(|token| token == field)
            || (recipient.is_none() && FIELDS.split_ascii_whitespace().any(|token| token == field)))
}

fn input_purpose(el: &Element, tag: &str) -> Option<Finding> {
    if !matches!(tag, "input" | "select" | "textarea") {
        return None;
    }
    let Attribute::Static {
        name,
        value: purpose,
    } = attr(el, "autocomplete")?
    else {
        return None;
    };
    if valid_autocomplete(tag, &purpose.value())
        || (tag == "input" && value(el, "type").is_some_and(|ty| ty.eq_ignore_ascii_case("hidden")))
    {
        return None;
    }
    Some(Finding {
        span: name.span(),
        code: "a11y/autocomplete",
        message: "unrecognized autocomplete purpose or token order",
        help: "Use HTML autofill tokens such as given-name or shipping postal-code. Check they match the data being requested (WCAG 1.3.5).",
    })
}

/// A dynamic attribute can evaluate to `None` and disappear entirely.
/// Only a literal or a bare attribute establishes presence before rendering.
pub(super) fn statically_present(el: &Element, key: &str) -> bool {
    matches!(
        attr(el, key),
        Some(Attribute::Bool { .. } | Attribute::Static { .. })
    )
}

/// A missing input type defaults to text. A dynamic one may resolve to
/// [the hidden state](https://html.spec.whatwg.org/multipage/input.html#hidden-state-(type=hidden)).
pub(super) fn static_input_control(el: &Element) -> bool {
    match attr(el, "type") {
        Some(Attribute::Dynamic { .. }) => false,
        Some(Attribute::Static { value, .. }) => !value.value().eq_ignore_ascii_case("hidden"),
        _ => true,
    }
}

/// [HTML §4.10.5.1.19](https://html.spec.whatwg.org/multipage/input.html#image-button-state-(type=image))
/// requires an image button's own nonempty `alt` even with an ARIA label.
/// [H36](https://www.w3.org/WAI/WCAG22/Techniques/html/H36) describes how
/// action text can meet [WCAG 1.1.1](https://www.w3.org/TR/WCAG22/#non-text-content).
/// A plain image can be decorative. Prefer the empty string over spaces
/// ([H67](https://www.w3.org/WAI/WCAG22/Techniques/html/H67)).
fn alternative(el: &Element, tag: &str) -> Option<Finding> {
    let image = tag.eq_ignore_ascii_case("img");
    if !image && !tag.eq_ignore_ascii_case("input") {
        return None;
    }
    // Missing attributes and bare `alt` already have HTML diagnostics.
    let Attribute::Static { value: alt, .. } = attr(el, "alt")? else {
        return None;
    };
    let text = alt.value();
    if !text.trim().is_empty() {
        return None;
    }
    let span = alt.span();
    if image {
        return (!text.is_empty() && !named(el) && !presentational_image(el)).then_some(Finding {
            span,
            code: "a11y/image-alt",
            message: "the image alternative contains only whitespace",
            help: "Describe the purpose. Use alt=\"\" only for decoration that does not name a control (WCAG 1.1.1, H67).",
        });
    }
    value(el, "type")?
        .eq_ignore_ascii_case("image")
        .then_some(Finding {
            span,
            code: "a11y/image-button-alt",
            message: "an image button needs a nonempty alt label",
            help: "Name the action, for example alt=\"Search\" (HTML §4.10.5.1.19, H36).",
        })
}

/// [Presentational role conflicts](https://www.w3.org/TR/wai-aria-1.2/#conflict_resolution_presentation_none)
/// can restore an image to the accessibility tree. Treat possible focus,
/// global ARIA or role fallbacks as uncertain. Only ignore a clearly
/// presentational image when checking the name of its ancestor.
pub fn presentational_image(el: &Element) -> bool {
    el.name.as_markup_str().eq_ignore_ascii_case("img")
        && value(el, "role").is_some_and(|role| {
            let role = role.trim_ascii();
            role.eq_ignore_ascii_case("presentation") || role.eq_ignore_ascii_case("none")
        })
        && !el.attrs.iter().any(|a| {
            let (Attribute::Static { name, .. }
            | Attribute::Dynamic { name, .. }
            | Attribute::Bool { name }) = a;
            let key = name.as_markup_str();
            key.get(..5)
                .is_some_and(|prefix| prefix.eq_ignore_ascii_case("aria-"))
                || ["tabindex", "contenteditable", "usemap"]
                    .iter()
                    .any(|k| key.eq_ignore_ascii_case(k))
        })
}

fn contains_presentational_image(nodes: &[Node]) -> bool {
    nodes.iter().any(|node| match node {
        Node::Fragment(children) => contains_presentational_image(children),
        Node::Element(el)
            if !hidden(el)
                && !aria_hidden(el)
                && !el.name.as_markup_str().eq_ignore_ascii_case("template") =>
        {
            presentational_image(el) || contains_presentational_image(&el.children)
        }
        _ => false,
    })
}

fn hidden(el: &Element) -> bool {
    // Dynamic hidden/inert can flip at runtime. A toggle whose two labels
    // alternate visibility still has a possible name.
    statically_present(el, "hidden") || statically_present(el, "inert")
}

fn aria_hidden(el: &Element) -> bool {
    value(el, "aria-hidden").is_some_and(|s| s.eq_ignore_ascii_case("true"))
}

fn content(nodes: &[Node]) -> bool {
    has_content(nodes, false)
}

// Count opaque Rust slots and custom elements conservatively. A label must
// contribute text independently of the control's own value. Otherwise even
// an empty label around a combobox would look like a name. HTML permits
// only the labelled control itself as a labelable descendant, even with for.
// https://html.spec.whatwg.org/multipage/forms.html#the-label-element
fn has_content(nodes: &[Node], in_label: bool) -> bool {
    nodes.iter().any(|node| match node {
        Node::Element(el) if presentational_image(el) => false,
        Node::Text(s) => !s.value().trim().is_empty(),
        Node::Block(_) => true,
        Node::Fragment(children) => has_content(children, in_label),
        Node::Element(el) if !hidden(el) && !aria_hidden(el) => {
            match html_tag(el.name.as_markup_str()).as_ref() {
                "style" | "script" | "template" | "input" | "textarea" | "select" => false,
                "button" | "meter" | "output" | "progress" if in_label => false,
                "img" => has_text(el, "alt") || named(el),
                tag => tag.contains('-') || named(el) || has_content(&el.children, in_label),
            }
        }
        _ => false,
    })
}

/// [SVG-AAM §7.1](https://www.w3.org/TR/svg-aam-1.0/#mapping_additional_nd)
/// uses a direct title child. A title on a nested group names that group.
/// A Rust slot may supply a title, just as it may supply a control label.
fn svg_title(nodes: &[Node]) -> bool {
    nodes.iter().any(|node| match node {
        Node::Element(el) => {
            el.name.as_markup_str().eq_ignore_ascii_case("title") && content(&el.children)
        }
        Node::Fragment(children) => svg_title(children),
        Node::Block(_) => true,
        _ => false,
    })
}

/// [Template contents](https://html.spec.whatwg.org/multipage/scripting.html#template-contents)
/// belong to a separate tree. In a scripting-enabled HTML document,
/// [text-only elements](https://html.spec.whatwg.org/multipage/parsing.html#parsing-main-inbody)
/// cannot contribute controls or IDs through apparent child markup.
fn separate_content(el: &Element) -> bool {
    [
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
    .any(|tag| el.name.as_markup_str().eq_ignore_ascii_case(tag))
}

/// The [labelable elements](https://html.spec.whatwg.org/multipage/forms.html#category-label)
/// we can identify statically. A dynamic input type may resolve to
/// `hidden`, so it cannot rule out a later control as the target.
pub fn static_labelable(el: &Element) -> bool {
    let tag = el.name.as_markup_str();
    [
        "button", "meter", "output", "progress", "select", "textarea",
    ]
    .iter()
    .any(|name| tag.eq_ignore_ascii_case(name))
        || (tag.eq_ignore_ascii_case("input") && static_input_control(el))
}

/// A [label without `for`](https://html.spec.whatwg.org/multipage/forms.html#the-label-element)
/// belongs to its first labelable descendant in tree order. Determine that
/// target before skipping hidden or inert subtrees. An `input hidden` still
/// takes the label, while [`type="hidden"`](https://html.spec.whatwg.org/multipage/input.html#hidden-state-(type=hidden))
/// cannot. Template contents and text-only markup supply no controls.
pub fn first_labelable(nodes: &[Node]) -> Option<&Element> {
    WrappingLabel::find(nodes).ordinary
}

/// [noscript](https://html.spec.whatwg.org/multipage/scripting.html#the-noscript-element)
/// can introduce an earlier control only when scripting is disabled. In
/// one tree walk, keep the first such fallback and the first ordinary
/// control. Accept a control named in at least one mode. When both render,
/// the ordinary control may still need its own explicit label.
#[derive(Clone, Copy, Default)]
struct WrappingLabel<'a> {
    ordinary: Option<&'a Element>,
    fallback: Option<&'a Element>,
}

impl<'a> WrappingLabel<'a> {
    fn find(nodes: &'a [Node]) -> Self {
        let mut label = Self::default();
        label.ordinary = label.search(nodes);
        label
    }

    fn search(&mut self, nodes: &'a [Node]) -> Option<&'a Element> {
        nodes.iter().find_map(|node| match node {
            Node::Fragment(children) => self.search(children),
            Node::Element(el) if static_labelable(el) => Some(el),
            Node::Element(el) => {
                let tag = el.name.as_markup_str();
                if self.fallback.is_none() && tag.eq_ignore_ascii_case("noscript") {
                    self.fallback = first_labelable(&el.children);
                }
                if tag.eq_ignore_ascii_case("label") || separate_content(el) {
                    return None;
                }
                self.search(&el.children)
            }
            _ => None,
        })
    }

    fn names(self, el: &Element) -> bool {
        self.ordinary.is_some_and(|target| std::ptr::eq(el, target))
            || self.fallback.is_some_and(|target| std::ptr::eq(el, target))
    }
}

/// [HTML §4.10.4](https://html.spec.whatwg.org/multipage/forms.html#the-label-element)
/// associates a wrapping label with its first labelable descendant. Explicit
/// labels can follow the control or appear in sibling fragments, so index
/// them once on demand. See [WCAG 1.3.1 Info and Relationships](https://www.w3.org/TR/WCAG22/#info-and-relationships).
#[derive(Default)]
struct Labels {
    ids: HashSet<String>,
    dynamic: bool,
}

impl Labels {
    fn collect(&mut self, nodes: &[Node]) {
        for node in nodes {
            match node {
                Node::Element(el) if !el.name.as_markup_str().eq_ignore_ascii_case("template") => {
                    if el.name.as_markup_str().eq_ignore_ascii_case("label")
                        && (has_content(&el.children, true) || named(el))
                    {
                        match attr(el, "for") {
                            Some(Attribute::Static { value, .. }) => {
                                self.ids.insert(value.value());
                            }
                            Some(Attribute::Dynamic { .. }) => self.dynamic = true,
                            _ => {}
                        }
                    }
                    self.collect(&el.children);
                }
                Node::Fragment(children) => self.collect(children),
                _ => {}
            }
        }
    }
}

struct Template<'a> {
    root: &'a HtmlRoot,
    table_duplicate_ids: OnceCell<HashSet<String>>,
    labels: OnceCell<Labels>,
    controlled: OnceCell<HashSet<String>>,
    refresh: document::Refresh,
}

impl Template<'_> {
    fn labeled(&self, el: &Element, wrapped: bool) -> bool {
        if wrapped {
            return true;
        }
        match attr(el, "id") {
            Some(Attribute::Static { value, .. }) => {
                let labels = self.labels.get_or_init(|| {
                    let mut labels = Labels::default();
                    labels.collect(&self.root.nodes);
                    labels
                });
                labels.dynamic || labels.ids.contains(&value.value())
            }
            Some(Attribute::Dynamic { .. }) => true,
            _ => false,
        }
    }

    /// Check for a name source under [WCAG 4.1.2](https://www.w3.org/TR/WCAG22/#name-role-value).
    /// A name alone cannot establish that visible labels or instructions
    /// satisfy [SC 3.3.2](https://www.w3.org/TR/WCAG22/#labels-or-instructions).
    ///
    /// - [HTML-AAM §4.1.10](https://www.w3.org/TR/html-aam-1.0/#img-element-accessible-name-computation)
    ///   uses an image's `alt` even when the image acts as a button.
    ///   See [SC 1.1.1 Non-text Content](https://www.w3.org/TR/WCAG22/#non-text-content).
    /// - [HTML-AAM §4.1.7](https://www.w3.org/TR/html-aam-1.0/#other-form-elements-accessible-name-computation)
    ///   distinguishes a meter or progress indicator's label from its value.
    /// - A [textbox](https://www.w3.org/TR/wai-aria-1.2/#textbox) takes its
    ///   name from the author. Its text is the current value, and an HTML
    ///   [label](https://html.spec.whatwg.org/multipage/forms.html#the-label-element)
    ///   cannot label a plain div. A [graphics symbol](https://www.w3.org/TR/graphics-aria-1.0/#graphics-symbol)
    ///   also requires a name even if it contains drawing instructions.
    /// - The WAI-ARIA 1.2 Recommendation requires names for explicit
    ///   [form](https://www.w3.org/TR/wai-aria-1.2/#form) and
    ///   [table](https://www.w3.org/TR/wai-aria-1.2/#table) roles.
    ///   The 1.3 draft recommends names for both
    ///   [forms](https://www.w3.org/TR/2026/WD-wai-aria-1.3-20260604/#form) and
    ///   [tables](https://www.w3.org/TR/2026/WD-wai-aria-1.3-20260604/#table).
    ///   Keep this advisory scoped to explicit roles. A native HTML
    ///   table can also take its name from a caption.
    /// - [Technique H64](https://www.w3.org/WAI/WCAG22/Techniques/html/H64)
    ///   describes using `title` to identify an iframe.
    /// - Empty content warrants review under [SC 2.4.2 Page Titled](https://www.w3.org/TR/WCAG22/#page-titled),
    ///   [SC 2.4.4 Link Purpose](https://www.w3.org/TR/WCAG22/#link-purpose-in-context)
    ///   and [SC 2.4.6 Headings and Labels](https://www.w3.org/TR/WCAG22/#headings-and-labels).
    fn name_finding(&self, el: &Element, tag: &str, wrapped: bool, svg: bool) -> Option<Finding> {
        let role = value(el, "role");
        let role = role.as_deref().and_then(first_recognized_role);
        // Only examine descendants for elements whose name can come from
        // their contents. A group or status can contain an entire subtree.
        let widget = matches!(
            role,
            Some(
                "checkbox"
                    | "radio"
                    | "switch"
                    | "option"
                    | "treeitem"
                    | "menuitem"
                    | "menuitemcheckbox"
                    | "menuitemradio"
                    | "tab"
            )
        );
        let name_from_content = widget
            || matches!(tag, "button" | "a")
            || is_heading(tag)
            || matches!(role, Some("button" | "link" | "heading"));
        if !name_from_content
            && !matches!(
                tag,
                "input" | "select" | "textarea" | "meter" | "progress" | "iframe" | "title"
            )
            && role.is_none()
        {
            return None;
        }
        if named(el) && tag != "title" {
            return None;
        }
        if tag == "img" && has_text(el, "alt") {
            return None;
        }
        let (code, message, help) = match tag {
            "input" | "select" | "textarea" | "meter" | "progress" => {
                if tag == "input" {
                    if matches!(attr(el, "type"), Some(Attribute::Dynamic { .. })) {
                        return None;
                    }
                    match value(el, "type").unwrap_or_default().to_ascii_lowercase().as_str() {
                        "hidden" | "reset" | "submit" | "image" => return None,
                        "button" if has_text(el, "value") => return None,
                        _ => {}
                    }
                }
                if self.labeled(el, wrapped) {
                    return None;
                }
                ("a11y/form-label", "no label found for this control in this template",
                 "Associate a visible <label> by nesting or matching for and id. A placeholder disappears on input (WCAG 1.3.1, 3.3.2, 4.1.2).")
            }
            "iframe" => ("a11y/frame-title", "this frame has no apparent name",
                "Describe its purpose with title or an ARIA label (WCAG 4.1.2, technique H64)."),
            "title" if !content(&el.children) => ("a11y/empty-title", "empty title",
                "Describe the page or graphic in the title (WCAG 2.4.2 for pages)."),
            _ if svg && svg_title(&el.children) => return None,
            // A button remains labelable when it serves as a select-only
            // combobox. Its text may be the chosen value, not the label.
            "button" if self.labeled(el, wrapped) => return None,
            _ if matches!(role, Some("graphics-document" | "graphics-symbol")) =>
                ("a11y/image-name", "this graphic has no apparent name",
                 "Provide a descriptive SVG title, aria-label or aria-labelledby (WCAG 1.1.1)."),
            _ if matches!(role, Some("textbox" | "searchbox" | "combobox")) && !tag.contains('-') =>
                ("a11y/form-label", "this field has no apparent label. Its value is separate from its name",
                 "Use a native field with a visible <label>, or reference the visible label with aria-labelledby (WCAG 3.3.2, 4.1.2)."),
            _ if matches!(role, Some("application" | "listbox" | "radiogroup" | "region" | "tabpanel" | "dialog" | "alertdialog" | "tree" | "treegrid" | "grid" | "table" | "form"))
                && matches!(tag, "div" | "span" | "ol" | "ul" | "section" | "nav" | "aside" | "form" | "dialog") =>
                ("a11y/widget-name", "this explicit role has no apparent accessible name",
                 if matches!(role, Some("form" | "table")) {
                     "Use aria-labelledby or aria-label. WAI-ARIA 1.2 §5.4 requires a name for this role. The 1.3 draft recommends one."
                 } else {
                     "Point aria-labelledby at a visible heading, tab or label, or provide an aria-label (WAI-ARIA 1.2 §5.4)."
                 }),
            _ if role == Some("img") && tag != "img" => ("a11y/image-name", "role=\"img\" has no apparent name",
                "Provide an accessible text alternative with aria-label or aria-labelledby (WCAG 1.1.1)."),
            _ if matches!(role, Some("meter" | "progressbar" | "slider" | "spinbutton")) => (
                "a11y/range-name", "this range has no apparent name",
                "Use aria-labelledby or aria-label to describe what is being measured or adjusted (WCAG 4.1.2)."),
            _ if !name_from_content || content(&el.children) => return None,
            _ if tag == "button" || role == Some("button") => ("a11y/button-name", "this button has no apparent name",
                "Add visible text or name an icon button with aria-label or aria-labelledby (WCAG 4.1.2)."),
            _ if (tag == "a" && attr(el, "href").is_some()) || role == Some("link") => ("a11y/link-name", "this link has no apparent name",
                "Describe the destination with link text or an image alternative (WCAG 2.4.4, 4.1.2)."),
            _ if widget && !tag.contains('-') && !(tag == "option" && has_text(el, "label")) =>
                ("a11y/widget-name", "this element has no apparent name",
                 "Add a visible label or reference one with aria-labelledby (WCAG 4.1.2)."),
            _ if (is_heading(tag) && !matches!(role,Some("presentation" | "none"))) || role == Some("heading") =>
                ("a11y/empty-heading", "this heading appears empty",
                 "Give the heading text that describes the section (WCAG 2.4.6)."),
            _ => return None,
        };
        let help = if matches!(
            code,
            "a11y/link-name" | "a11y/button-name" | "a11y/empty-heading"
        ) && contains_presentational_image(&el.children)
        {
            "An image with role=none or presentation cannot supply the name here. Add text or remove the presentational role and supply meaningful alt text (WCAG 1.1.1)."
        } else {
            help
        };
        Some(Finding {
            span: el.name.span(),
            code,
            message,
            help,
        })
    }
}

/// A supported [audio](https://html.spec.whatwg.org/multipage/media.html#the-audio-element)
/// or [video](https://html.spec.whatwg.org/multipage/media.html#the-video-element)
/// player does not display its fallback markup. Do not rely on those
/// descendants to provide a keyboard path. The player can supply one itself.
/// [Canvas descendants](https://html.spec.whatwg.org/multipage/canvas.html#the-canvas-element)
/// can receive keyboard input even while the bitmap is displayed.
fn media_fallback(el: &Element) -> bool {
    let tag = el.name.as_markup_str();
    tag.eq_ignore_ascii_case("audio") || tag.eq_ignore_ascii_case("video")
}

fn native_control(el: &Element) -> bool {
    match html_tag(el.name.as_markup_str()).as_ref() {
        "button" | "select" | "textarea" | "label" | "summary" | "option" => true,
        "input" => !value(el, "type").is_some_and(|ty| ty.eq_ignore_ascii_case("hidden")),
        "a" | "area" => attr(el, "href").is_some(),
        "audio" | "video" => attr(el, "controls").is_some(),
        // A custom element can provide its own activation behavior.
        tag if tag.contains('-') => true,
        _ => false,
    }
}

// A delegated click may come from a child component, including a template
// in a conditional. Keep checking ordinary text slots such as {label}.
fn possible_component(expr: &syn::Expr) -> bool {
    // Unit and tuple structs use the same expression syntax as variables
    // and free functions. Preserve checks on ordinary text and LABEL constants.
    fn type_name(ident: &syn::Ident) -> bool {
        let name = ident.to_string();
        name.starts_with(char::is_uppercase)
            && name.contains(char::is_lowercase)
            && !matches!(
                name.as_str(),
                "Some" | "None" | "Ok" | "Err" | "Option" | "Result" | "String" | "SafeText"
            )
    }
    fn html(mac: &syn::Macro) -> bool {
        mac.path
            .segments
            .last()
            .is_some_and(|s| s.ident == "html" || s.ident == "html_sync" || s.ident == "html_send")
    }
    fn tail(block: &syn::Block) -> bool {
        match block.stmts.last() {
            Some(syn::Stmt::Expr(expr, None)) => possible_component(expr),
            Some(syn::Stmt::Macro(m)) if m.semi_token.is_none() => html(&m.mac),
            _ => false,
        }
    }
    match expr {
        syn::Expr::Struct(_) | syn::Expr::ForLoop(_) => true,
        syn::Expr::Path(path) => {
            // ui::SaveButton may render a control. Plan::Pro in Plan::Pro.label()
            // looks like an enum variant and isn't evidence of a child control.
            let mut parts = path.path.segments.iter().rev();
            parts.next().is_some_and(|s| type_name(&s.ident))
                && !parts.next().is_some_and(|s| type_name(&s.ident))
        }
        // Follow both constructors and wrappers such as to_async(SaveButton).
        // A plain server_only(label) is still just a text slot.
        syn::Expr::Call(call) => {
            matches!(call.func.as_ref(), syn::Expr::Path(path)
                if path.path.segments.iter().rev().nth(1).is_some_and(|s| type_name(&s.ident)))
                || possible_component(&call.func)
                || call.args.iter().any(possible_component)
        }
        // Conditional children often use show.then_some(Button) or show.then(|| Button).
        syn::Expr::MethodCall(call) => {
            possible_component(&call.receiver) || call.args.iter().any(possible_component)
        }
        syn::Expr::Closure(closure) => possible_component(&closure.body),
        syn::Expr::Paren(expr) => possible_component(&expr.expr),
        syn::Expr::Tuple(tuple) => tuple.elems.iter().any(possible_component),
        syn::Expr::Macro(m) => html(&m.mac),
        syn::Expr::If(branch) => {
            tail(&branch.then_branch)
                || branch
                    .else_branch
                    .as_ref()
                    .is_some_and(|(_, expr)| possible_component(expr))
        }
        syn::Expr::Block(block) => tail(&block.block),
        syn::Expr::Match(m) => m.arms.iter().any(|arm| possible_component(&arm.body)),
        _ => false,
    }
}

/// An [HTML editing host](https://html.spec.whatwg.org/multipage/interaction.html#editing-host)
/// can receive focus without a tabindex. Missing and invalid
/// [contenteditable values](https://html.spec.whatwg.org/multipage/interaction.html#attr-contenteditable)
/// inherit editability. An opaque expression alone cannot establish an editor.
pub fn editable(el: &Element, inherited: bool) -> bool {
    match attr(el, "contenteditable") {
        Some(Attribute::Bool { .. }) => true,
        Some(Attribute::Static { value, .. }) => {
            let v = value.value();
            v.is_empty()
                || v.eq_ignore_ascii_case("true")
                || v.eq_ignore_ascii_case("plaintext-only")
                || (inherited && !v.eq_ignore_ascii_case("false"))
        }
        _ => inherited,
    }
}

/// Existing handlers can use the [legacy keypress event](https://www.w3.org/TR/uievents/#event-type-keypress).
/// Verify actual key handling in a browser.
fn key_handler(el: &Element) -> bool {
    [
        "on-keydown",
        "on-keyup",
        "on-keypress",
        "onkeydown",
        "onkeyup",
        "onkeypress",
    ]
    .iter()
    .any(|k| attr(el, k).is_some())
}

fn focus_target(el: &Element) -> bool {
    attr(el, "tabindex").is_some()
        || editable(el, false)
        || matches!(attr(el, "contenteditable"), Some(Attribute::Dynamic { .. }))
}

fn keyboard_path(el: &Element) -> bool {
    key_handler(el) && focus_target(el)
}

/// A [disabled fieldset](https://html.spec.whatwg.org/multipage/form-elements.html#attr-fieldset-disabled)
/// exempts its first legend child. Fragments share that slot with their siblings.
/// A nested fieldset cannot undo an [outer disabled ancestor](https://html.spec.whatwg.org/multipage/form-control-infrastructure.html#concept-fe-disabled).
#[derive(Clone, Copy, Default)]
pub struct Fieldset {
    disabled: bool,
    first_legend: bool,
}

impl Fieldset {
    /// Walk siblings in document order. Set `disabled_here` only when this
    /// element itself is a disabled fieldset. Pass the return value to its
    /// children, sharing the original state across unwrapped fragments.
    pub fn enter(&mut self, tag: &str, disabled_here: bool) -> Self {
        // A hidden legend still occupies the first slot.
        let exempt = tag.eq_ignore_ascii_case("legend") && std::mem::take(&mut self.first_legend);
        let inherited = self.disabled && !exempt;
        Self {
            disabled: inherited || disabled_here,
            first_legend: !inherited && disabled_here,
        }
    }

    /// Is this element in a disabled fieldset, outside the first legend?
    /// Only form controls inherit this state. Links can still receive focus.
    pub fn controls_disabled(self) -> bool {
        self.disabled
    }

    /// A [disabled control](https://html.spec.whatwg.org/multipage/form-control-infrastructure.html#concept-fe-disabled)
    /// cannot supply a keyboard path. An optional disabled attribute can disappear.
    fn keyboard_child(&mut self, el: &Element) -> Option<Self> {
        let normalized = html_tag(el.name.as_markup_str());
        let tag = normalized.as_ref();
        let form = self.enter(tag, tag == "fieldset" && statically_present(el, "disabled"));
        // [Template contents](https://html.spec.whatwg.org/multipage/scripting.html#template-contents)
        // cannot supply a keyboard controller to the surrounding tree.
        if tag == "template"
            || hidden(el)
            || aria_hidden(el)
            || (matches!(tag, "input" | "button" | "select" | "textarea" | "option")
                && (form.disabled || statically_present(el, "disabled")))
        {
            return None;
        }
        Some(form)
    }
}

fn contains_control(
    nodes: &[Node],
    scope: &mut ClickScope,
    controlled: &impl Fn(&str) -> bool,
) -> bool {
    nodes.iter().any(|node| match node {
        Node::Element(el) => {
            let mut children = scope.child_scope(el, controlled);
            if children.hidden {
                return false;
            }
            // A wrapping label needs a usable control of its own.
            (children.visibility == InlineVisibility::Visible
                && ((native_control(el)
                    && (!el.name.as_markup_str().eq_ignore_ascii_case("label")
                        || attr(el, "for").is_some()))
                    || keyboard_path(el)
                    || scope.keys.handles(el, children.visibility)))
                || (!el.children.is_empty()
                    && !media_fallback(el)
                    && contains_control(&el.children, &mut children, controlled))
        }
        Node::Fragment(children) => contains_control(children, scope, controlled),
        Node::Block(expr) => possible_component(expr),
        _ => false,
    })
}

// A toolbar can listen for clicks bubbling up from its buttons. Container
// roles and a programmatic focus target do not imply a separate action.
// A widget or a tab stop on the parent itself still needs a keyboard path.
fn delegates_click(
    el: &Element,
    mut children: ClickScope,
    controlled: &impl Fn(&str) -> bool,
) -> bool {
    if media_fallback(el) || !contains_control(&el.children, &mut children, controlled) {
        return false;
    }
    if attr(el, "tabindex").is_some()
        && !value(el, "tabindex").is_some_and(|s| parse_tabindex(&s).is_some_and(|i| i < 0))
    {
        return false;
    }
    !value(el, "role").is_some_and(|r| {
        matches!(
            first_recognized_role(&r),
            Some(
                "button"
                    | "checkbox"
                    | "combobox"
                    | "link"
                    | "menuitem"
                    | "menuitemcheckbox"
                    | "menuitemradio"
                    | "option"
                    | "radio"
                    | "scrollbar"
                    | "searchbox"
                    | "slider"
                    | "spinbutton"
                    | "switch"
                    | "tab"
                    | "textbox"
                    | "treeitem"
            )
        )
    })
}

/// A [combobox](https://www.w3.org/WAI/ARIA/apg/patterns/combobox/) may keep
/// focus on the input while handling keys for a sibling popup. Only associate
/// static [aria-controls ID references](https://www.w3.org/TR/wai-aria-1.2/#aria-controls)
/// with a plausible keyboard controller. The actual active item can be dynamic.
pub fn keyboard_targets(root: &HtmlRoot, mut scope: ClickScope) -> HashSet<String> {
    fn collect(
        nodes: &[Node],
        ids: &mut HashSet<String>,
        form: &mut Fieldset,
        parent: InlineVisibility,
    ) {
        for node in nodes {
            match node {
                Node::Element(el) => {
                    let Some(mut children) = form.keyboard_child(el) else {
                        continue;
                    };
                    let visibility = parent.resolve(el);
                    if visibility == InlineVisibility::DisplayNone {
                        continue;
                    }
                    if let Some(controls) = value(el, "aria-controls")
                        .filter(|_| visibility == InlineVisibility::Visible)
                    {
                        let focus = match html_tag(el.name.as_markup_str()).as_ref() {
                            "input" => static_input_control(el),
                            "textarea" | "button" => true,
                            _ => focus_target(el),
                        };
                        if focus && has_text(el, "aria-activedescendant") && key_handler(el) {
                            ids.extend(controls.split_ascii_whitespace().map(str::to_owned));
                        }
                    }
                    if !el.children.is_empty() && !media_fallback(el) {
                        collect(&el.children, ids, &mut children, visibility);
                    }
                }
                Node::Fragment(children) => collect(children, ids, form, parent),
                _ => {}
            }
        }
    }
    let mut ids = HashSet::new();
    collect(&root.nodes, &mut ids, &mut scope.form, scope.visibility);
    ids
}

/// The HTML and RSJS walkers must see the same keyboard context, including
/// before RSJS replaces the original event handlers with IDs.
#[derive(Clone, Copy, Default)]
pub struct ClickScope {
    hidden: bool,
    form: Fieldset,
    keys: CompositeKeys,
    visibility: InlineVisibility,
}

impl ClickScope {
    /// Visit siblings in order so a disabled fieldset can recognize its first legend.
    /// Return the scope inherited by descendants and any warning on this element.
    /// A composite can handle both clicks and keystrokes on the container while
    /// a child receives focus. Use the same item rules for either event location.
    pub fn inspect(
        &mut self,
        el: &Element,
        controlled: impl Fn(&str) -> bool,
    ) -> (Self, Option<Finding>) {
        // RSJS consumes the original handler before HTML expansion. Apply
        // the same visibility check here so both paths agree.
        let mut children = self.child_scope(el, &controlled);
        let finding = if children.hidden || children.visibility != InlineVisibility::Visible {
            None
        } else {
            self.finding(el, children, &controlled)
        };
        children.hidden |= !el.children.is_empty() && media_fallback(el);
        (children, finding)
    }

    fn child_scope(&mut self, el: &Element, controlled: &impl Fn(&str) -> bool) -> Self {
        let visibility = self.visibility.resolve(el);
        // A hidden first legend still consumes its slot. Keep CSS visibility
        // separate from aria-hidden for the hidden-focus check.
        let Some(form) = self
            .form
            .keyboard_child(el)
            .filter(|_| !self.hidden && visibility != InlineVisibility::DisplayNone)
        else {
            return Self {
                hidden: true,
                visibility,
                ..Self::default()
            };
        };
        let mut keys = if el.children.is_empty() {
            CompositeKeys::default()
        } else {
            self.keys.children(el, visibility, controlled)
        };
        // Two click handlers can represent distinct actions. A separate
        // hover handler on the label can still use the item's key path.
        if keys.item_label && click_handler(el).is_some() {
            keys.item_label = false;
        }
        Self {
            form,
            keys,
            visibility,
            hidden: false,
        }
    }
}

/// A composite widget can handle keys for its own items. Both click and
/// hover checks need this association, including when a sibling input
/// controls the popup instead of handling events that bubble up from it.
#[derive(Clone, Copy, Default)]
pub struct CompositeKeys {
    items: &'static [&'static str],
    container_focus: bool,
    item_label: bool,
}

/// The label of a [listbox option](https://www.w3.org/WAI/ARIA/apg/patterns/listbox/)
/// can contain markup. Follow a single text wrapper unless it has a role,
/// an ARIA label or a focus target of its own. `ClickScope` keeps separate
/// click actions distinct. Hover can still share the item's key handler.
fn wraps_item_label(el: &Element) -> bool {
    // Fragments add no DOM node. Count across fragment boundaries so a
    // second label or action in a different group still needs its own check.
    fn visit(nodes: &[Node], seen: &mut bool) -> bool {
        nodes.iter().all(|node| match node {
            Node::Fragment(children) => visit(children, seen),
            Node::Element(child) if !*seen => {
                *seen = true;
                is_label_wrapper(child)
            }
            _ => false,
        })
    }

    let mut seen = false;
    visit(&el.children, &mut seen) && seen
}

fn is_label_wrapper(child: &Element) -> bool {
    ["span", "strong", "em", "b", "i", "small", "div"]
        .iter()
        .any(|tag| child.name.as_markup_str().eq_ignore_ascii_case(tag))
        && !focus_target(child)
        && ["role", "aria-label", "aria-labelledby"]
            .iter()
            .all(|name| attr(child, name).is_none())
}

impl CompositeKeys {
    /// A composite can handle keys for its items while focus stays on the
    /// [container with aria-activedescendant](https://www.w3.org/WAI/ARIA/apg/practices/keyboard-interface/#kbd_focus_activedescendant)
    /// or moves between [items with roving tabindex](https://www.w3.org/WAI/ARIA/apg/practices/keyboard-interface/#kbd_roving_tabindex).
    /// A nested composite needs its own handler, even for the same item role.
    /// A [hidden container](https://www.w3.org/TR/css-display-3/#visibility)
    /// cannot receive focus. A visible item can still bubble keys up to it,
    /// or a visible external controller can handle those keys.
    pub fn children(
        self,
        el: &Element,
        visibility: InlineVisibility,
        controlled: &impl Fn(&str) -> bool,
    ) -> Self {
        let role = value(el, "role");
        let items: &'static [&'static str] = match role.as_deref().and_then(first_recognized_role) {
            Some("listbox") => &["option"],
            Some("tree") => &["treeitem"],
            Some("menu" | "menubar") => &["menuitem", "menuitemcheckbox", "menuitemradio"],
            Some("tablist") => &["tab"],
            Some("radiogroup") => &["radio"],
            Some("grid" | "treegrid") => &["row", "gridcell", "columnheader", "rowheader"],
            _ if el.name.as_markup_str().eq_ignore_ascii_case("table") => return Self::default(),
            _ => {
                return Self {
                    item_label: self.handles(el, visibility) && wraps_item_label(el),
                    ..self
                }
            }
        };
        let external = value(el, "id").is_some_and(|id| controlled(&id));
        if !external && !key_handler(el) {
            return Self::default();
        }
        Self {
            items,
            item_label: false,
            container_focus: external
                || (visibility == InlineVisibility::Visible && focus_target(el)),
        }
    }

    /// In a native table with a grid role, [cells](https://www.w3.org/TR/html-aam-1.0/#el-td-gridcell),
    /// [headers](https://www.w3.org/TR/html-aam-1.0/#el-th-columnheader) and
    /// [rows](https://www.w3.org/TR/html-aam-1.0/#el-tr) have implicit roles.
    pub fn handles(self, el: &Element, visibility: InlineVisibility) -> bool {
        if self.item_label {
            return true;
        }
        if self.items.is_empty()
            || !(self.container_focus
                || (visibility == InlineVisibility::Visible && focus_target(el)))
        {
            return false;
        }
        if attr(el, "role").is_none() {
            return self.items.contains(&"gridcell")
                && matches!(
                    html_tag(el.name.as_markup_str()).as_ref(),
                    "td" | "th" | "tr"
                );
        }
        value(el, "role").is_some_and(|role| {
            first_recognized_role(&role).is_some_and(|item| self.items.contains(&item))
        })
    }
}

fn click_handler(el: &Element) -> Option<&Attribute> {
    attr(el, "on-click").or_else(|| attr(el, "onclick"))
}

impl ClickScope {
    /// [WCAG 2.1.1 Keyboard](https://www.w3.org/TR/WCAG22/#keyboard).
    /// Only flag likely controls. A container may delegate clicks to native
    /// controls, and the handler body or an external shortcut needs runtime review.
    fn finding(
        self,
        el: &Element,
        children: Self,
        controlled: &impl Fn(&str) -> bool,
    ) -> Option<Finding> {
        let event = click_handler(el)?;
        if attr(el, "-a11y-ok").is_some()
            || native_control(el)
            || el.name.as_markup_str().eq_ignore_ascii_case("dialog")
            || keyboard_path(el)
            || self.keys.handles(el, children.visibility)
            || delegates_click(el, children, controlled)
        {
            return None;
        }
        let (Attribute::Static { name, .. }
        | Attribute::Dynamic { name, .. }
        | Attribute::Bool { name }) = event;
        Some(Finding {
            span: name.span(),
            code: "a11y/click-keyboard",
            message: "click handler has no apparent keyboard equivalent on this element",
            help: "Use a native button for actions. For custom controls check focusability and handle the expected keys (WCAG 2.1.1).",
        })
    }
}

mod keyboard;
pub use keyboard::{has_roving_option, InlineVisibility};

/// Parse the leading [HTML integer](https://html.spec.whatwg.org/multipage/common-microsyntaxes.html#rules-for-parsing-integers)
/// of a [tabindex](https://html.spec.whatwg.org/multipage/interaction.html#attr-tabindex).
/// For example, browsers treat `-1px` as negative even though authors
/// should use `-1`. Without an integer they fall back to native behavior.
pub fn parse_tabindex(input: &str) -> Option<i32> {
    let input = input.trim_ascii_start();
    let digits = input.strip_prefix(['+', '-']).unwrap_or(input);
    let suffix = digits.trim_start_matches(|c: char| c.is_ascii_digit());
    input[..input.len() - suffix.len()].parse().ok()
}

/// An [editable link](https://html.spec.whatwg.org/multipage/interaction.html#attr-contenteditable)
/// inside an editor normally behaves as text. A separate `tabindex` or
/// [editing host](https://html.spec.whatwg.org/multipage/interaction.html#editing-host)
/// can still receive focus. Image map [areas](https://html.spec.whatwg.org/multipage/interaction.html#focusable-area)
/// can have their own focus targets even inside an editor.
pub fn href_can_focus(tag: &str, editable: bool) -> bool {
    tag.eq_ignore_ascii_case("area") || (!editable && tag.eq_ignore_ascii_case("a"))
}

#[derive(Clone, Copy)]
struct Focus {
    controls_disabled: bool,
    host: bool,
    editable: bool,
}

/// [ARIA in HTML](https://www.w3.org/TR/html-aria/#att-hidden) prohibits hiding
/// [focusable areas](https://html.spec.whatwg.org/multipage/interaction.html#focusable-area)
/// from assistive technology, including targets of programmatic focus.
fn focusable(el: &Element, tag: &str, focus: Focus, tabindex: bool) -> bool {
    if matches!(tag, "input" | "button" | "select" | "textarea") {
        return !focus.controls_disabled
            && attr(el, "disabled").is_none()
            && (tag != "input" || static_input_control(el));
    }
    focus.host
        || tabindex
        || (matches!(tag, "audio" | "video") && statically_present(el, "controls"))
        || tag == "iframe"
        || (href_can_focus(tag, focus.editable) && statically_present(el, "href"))
}

mod table;

/// Fragments share the parent's context because they emit no wrapping element.
#[derive(Clone, Copy, Default)]
struct Scope<'a> {
    clicks: ClickScope,
    label: WrappingLabel<'a>,
    concealed: bool,
    audio_fallback: bool,
    page: document::Context,
    in_svg: bool,
    editable: bool,
    form: Fieldset,
    keyboard: keyboard::Context,
    first_summary: bool,
}

/// Report hints in document order, grouping table relationships at the
/// table start. Returning `Break` stops traversal immediately, including
/// when a bounded validator spends its budget.
pub fn visit(
    root: &HtmlRoot,
    mut report: impl FnMut(Finding) -> ControlFlow<()>,
) -> ControlFlow<()> {
    fn walk<'a>(
        t: &Template<'_>,
        nodes: &'a [Node],
        scope: &mut Scope<'a>,
        report: &mut impl FnMut(Finding) -> ControlFlow<()>,
    ) -> ControlFlow<()> {
        for node in nodes {
            match node {
                Node::Fragment(children) => walk(t, children, scope, report)?,
                Node::Element(el) => {
                    // Use the same case-insensitive HTML name for every check.
                    // Keep the original spelling and spans for diagnostics.
                    let normalized = html_tag(el.name.as_markup_str());
                    let tag = normalized.as_ref();
                    // For a hidden-focus warning, require a definitely enabled control.
                    // For delegated events, a possibly enabled one can provide the path.
                    let form = scope
                        .form
                        .enter(tag, tag == "fieldset" && attr(el, "disabled").is_some());
                    // Only the [first summary child](https://html.spec.whatwg.org/multipage/interactive-elements.html#the-summary-element)
                    // toggles its parent details. A hidden summary still counts.
                    let disclosure = tag == "summary" && std::mem::take(&mut scope.first_summary);
                    let (clicks, click) = scope.clicks.inspect(el, |id| {
                        t.controlled
                            .get_or_init(|| keyboard_targets(t.root, ClickScope::default()))
                            .contains(id)
                    });
                    if tag == "template" {
                        continue;
                    }
                    let svg = scope.in_svg || tag == "svg";
                    let child_svg = svg && !matches!(tag, "foreignobject" | "desc" | "title");
                    let page = scope.page.enter(el, tag);
                    if !scope.in_svg {
                        page.check(el, tag, &t.refresh, report)?;
                    }
                    if page.inactive() {
                        // Hidden or inert descendants still affect the page.
                        // Leave them out of name, keyboard and focus checks.
                        let mut children = Scope {
                            page,
                            clicks,
                            in_svg: child_svg,
                            ..Scope::default()
                        };
                        walk(t, &el.children, &mut children, report)?;
                        continue;
                    }
                    let editable = editable(el, scope.editable);
                    let focus = Focus {
                        controls_disabled: form.disabled,
                        host: disclosure || (editable && !scope.editable),
                        editable,
                    };
                    let visible = clicks.visibility == InlineVisibility::Visible;
                    let keyboard = scope.keyboard.contextualize(el);
                    let concealed = scope.concealed || aria_hidden(el);
                    let wrapped = scope.label.names(el);
                    // Table findings belong to cells. Suppressing a table
                    // must not suppress every cell inside it.
                    if tag == "table" && !concealed && !svg {
                        table::check(t, el, report)?;
                    }
                    if attr(el, "-a11y-ok").is_none() {
                        if concealed
                            && visible
                            && !scope.audio_fallback
                            && focusable(el, tag, focus, statically_present(el, "tabindex"))
                        {
                            report(Finding {
                                span: el.name.span(), code: "a11y/hidden-focus",
                                message: "a focusable element is inside aria-hidden=\"true\"",
                                help: "Even tabindex=-1 can receive focus. Expose the control or make the hidden subtree inert (ARIA in HTML).",
                            })?;
                        } else if !concealed {
                            if visible {
                                if let Some(finding) = keyboard.nested(el, tag, focus) {
                                    report(finding)?;
                                }
                            }
                            if let Some(finding) = prohibited_name(el)
                                .or_else(|| t.name_finding(el, tag, wrapped, svg))
                                .or_else(|| alternative(el, tag))
                            {
                                report(finding)?;
                            }
                            if let Some(finding) = label_in_name(el, tag) {
                                report(finding)?;
                            }
                            if let Some(finding) = input_purpose(el, tag) {
                                report(finding)?;
                            }
                            aria::properties(el, tag, editable, report)?;
                            if let Some(finding) = click {
                                report(finding)?;
                            }
                        }
                    }
                    if el.children.is_empty() {
                        continue;
                    }
                    let label = if tag == "label" {
                        if !statically_present(el, "for")
                            && (has_content(&el.children, true) || named(el))
                        {
                            WrappingLabel::find(&el.children)
                        } else {
                            WrappingLabel::default()
                        }
                    } else {
                        scope.label
                    };
                    let mut children = Scope {
                        clicks,
                        label,
                        concealed,
                        // A control-free [audio element](https://html.spec.whatwg.org/multipage/media.html#the-audio-element)
                        // does not render its fallback. Limit this to descendant
                        // focus checks. The player itself can have tabindex.
                        // With controls or video, WebKit can focus fallback links.
                        audio_fallback: scope.audio_fallback
                            || (!scope.in_svg && tag == "audio" && attr(el, "controls").is_none()),
                        page,
                        in_svg: child_svg,
                        editable,
                        form,
                        keyboard: keyboard.children(el, tag, visible),
                        first_summary: tag == "details",
                    };
                    walk(t, &el.children, &mut children, report)?;
                }
                _ => {}
            }
        }
        ControlFlow::Continue(())
    }
    let t = Template {
        root,
        table_duplicate_ids: OnceCell::new(),
        labels: OnceCell::new(),
        controlled: OnceCell::new(),
        refresh: document::Refresh::default(),
    };
    walk(&t, &root.nodes, &mut Scope::default(), &mut report)
}
