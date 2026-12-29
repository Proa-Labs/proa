// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

//! Accessibility hints shared by HTML expansion and source tooling.
//!
//! Look for missing *sources* of a name within one template. The browser
//! computes the actual name after composition, CSS, and script execution.
//! See [Accessible Name and Description Computation §4.3](https://www.w3.org/TR/accname-1.2/#computation-steps).

use super::{is_heading, Attribute, Element, HtmlRoot, Node, Warning};
use proc_macro2::Span;
use std::{
    cell::{Cell, OnceCell},
    collections::HashSet,
    ops::ControlFlow,
};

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
            &format!("{}: {}. {}", self.code, self.message, self.help),
        )
    }
}

fn attr<'a>(el: &'a Element, key: &str) -> Option<&'a Attribute> {
    el.attrs.iter().find(|a| {
        let (Attribute::Static { name, .. }
        | Attribute::Dynamic { name, .. }
        | Attribute::Bool { name }) = a;
        name.as_markup_str().eq_ignore_ascii_case(key)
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

fn named(el: &Element) -> bool {
    ((has_text(el, "aria-label") || has_text(el, "aria-labelledby")) && !prohibits_name(el))
        || has_text(el, "title")
}

/// [ARIA in HTML §4.1](https://www.w3.org/TR/html-aria/#docconformance-naming)
/// forbids aria-label and aria-labelledby on roles whose
/// [name from](https://www.w3.org/TR/wai-aria-1.2/#namefromprohibited) is prohibited.
/// Limit implicit roles to unambiguous HTML elements. Header, footer,
/// editable content and custom elements can have context-dependent roles.
fn prohibits_name(el: &Element) -> bool {
    if let Some(role) = attr(el, "role") {
        let Attribute::Static { value, .. } = role else {
            return false;
        };
        let value = value.value();
        let first = value.split_ascii_whitespace().next();
        // The HTML <time> row prohibits naming even though ARIA 1.2
        // allows author names for the standalone role. Repeating its
        // native role does not change the element's semantics.
        // https://www.w3.org/TR/html-aria/#el-time
        return (first == Some("time") && el.name.as_markup_str() == "time")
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
    // A popover changes an implicit generic role to a nameable group.
    // It leaves explicit roles and other native semantics unchanged.
    // https://www.w3.org/TR/html-aam-1.0/#att-popover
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
    let tag = el.name.as_markup_str();
    UNNAMED.contains(&tag) || (GENERIC.contains(&tag) && attr(el, "popover").is_none())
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

/// [SC 2.5.3](https://www.w3.org/WAI/WCAG22/Understanding/label-in-name.html).
/// A literal aria-label replaces the text a speech-input user sees.
/// Restrict this comparison to plain labels. Punctuation, case, single
/// letters used as icons, and other symbolic text are unreliable evidence.
/// aria-labelledby takes precedence and may refer outside the template.
fn label_in_name(el: &Element, tag: &str) -> Option<Finding> {
    if !(matches!(tag, "button" | "summary") || (tag == "a" && attr(el, "href").is_some())) {
        return None;
    }
    let Attribute::Static { name, value } = attr(el, "aria-label")? else {
        return None;
    };
    let [Node::Text(label)] = el.children.as_slice() else {
        return None;
    };
    let label = label.value();
    let accessible = value.value();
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
/// [SC 1.3.5, F107](https://www.w3.org/WAI/WCAG22/Techniques/failures/F107).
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

fn hidden(el: &Element) -> bool {
    // Dynamic hidden/inert can flip at runtime. A toggle whose two labels
    // alternate visibility still has a possible name.
    ["hidden", "inert"].iter().any(|key| {
        matches!(
            attr(el, key),
            Some(Attribute::Bool { .. } | Attribute::Static { .. })
        )
    })
}

fn aria_hidden(el: &Element) -> bool {
    value(el, "aria-hidden").is_some_and(|s| s.eq_ignore_ascii_case("true"))
}

// Treat opaque Rust slots and custom elements conservatively. A label around
// a select must supply its own text, independently of the selected option.
fn content(nodes: &[Node]) -> bool {
    nodes.iter().any(|node| match node {
        Node::Text(s) => !s.value().trim().is_empty(),
        Node::Block(_) => true,
        Node::Fragment(children) => content(children),
        Node::Element(el) if !hidden(el) && !aria_hidden(el) => match el.name.as_markup_str() {
            "style" | "script" | "template" | "input" | "textarea" | "select" => false,
            "img" => has_text(el, "alt") || named(el),
            tag => tag.contains('-') || named(el) || content(&el.children),
        },
        _ => false,
    })
}

/// [SVG-AAM §7.1](https://www.w3.org/TR/svg-aam-1.0/#mapping_additional_nd)
/// uses a direct title child. A title on a nested group names that group.
/// A Rust slot may supply a title, just as it may supply a control label.
fn svg_title(nodes: &[Node]) -> bool {
    nodes.iter().any(|node| match node {
        Node::Element(el) => el.name == "title" && content(&el.children),
        Node::Fragment(children) => svg_title(children),
        Node::Block(_) => true,
        _ => false,
    })
}

/// Index explicit [HTML labels](https://html.spec.whatwg.org/multipage/forms.html#the-label-element)
/// once, on demand. A label can follow the control or be in a sibling fragment.
#[derive(Default)]
struct Labels {
    ids: HashSet<String>,
    dynamic: bool,
}

impl Labels {
    fn collect(&mut self, nodes: &[Node]) {
        for node in nodes {
            match node {
                Node::Element(el) if el.name.as_markup_str() != "template" => {
                    if el.name.as_markup_str() == "label" && (content(&el.children) || named(el)) {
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
    labels: OnceCell<Labels>,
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

    /// [WCAG 4.1.2](https://www.w3.org/TR/WCAG22/#name-role-value) requires
    /// programmatic names. A name alone cannot establish that visible labels
    /// or instructions satisfy [3.3.2](https://www.w3.org/TR/WCAG22/#labels-or-instructions).
    fn name_finding(&self, el: &Element, tag: &str, wrapped: bool, svg: bool) -> Option<Finding> {
        let role = value(el, "role");
        let role = role
            .as_deref()
            .and_then(|r| r.split_ascii_whitespace().next());
        if !matches!(
            tag,
            "input"
                | "select"
                | "textarea"
                | "meter"
                | "progress"
                | "iframe"
                | "title"
                | "button"
                | "a"
        ) && !is_heading(tag)
            && !matches!(
                role,
                Some(
                    "button"
                        | "link"
                        | "heading"
                        | "img"
                        | "meter"
                        | "progressbar"
                        | "slider"
                        | "spinbutton"
                )
            )
        {
            return None;
        }
        if named(el) && tag != "title" {
            return None;
        }
        // An image's own text alternative can name it even with an
        // explicit widget role, e.g. an image used as a button.
        // https://www.w3.org/TR/html-aam-1.0/#img-element-accessible-name-computation
        if tag == "img" && has_text(el, "alt") {
            return None;
        }
        let (code, message, help) = match tag {
            // Fallback text inside progress and meter represents the value,
            // not the name. https://www.w3.org/TR/html-aam-1.0/#other-form-elements-accessible-name-computation
            "input" | "select" | "textarea" | "meter" | "progress" => {
                if tag == "input" {
                    if matches!(attr(el, "type"), Some(Attribute::Dynamic { .. })) {
                        return None;
                    }
                    match value(el, "type").unwrap_or_default().to_ascii_lowercase().as_str() {
                        "hidden" | "reset" | "submit" => return None,
                        "image" if has_text(el, "alt") => return None,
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
            _ if role == Some("img") && tag != "img" => ("a11y/image-name", "role=\"img\" has no apparent name",
                "Provide an accessible text alternative with aria-label or aria-labelledby (WCAG 1.1.1)."),
            _ if matches!(role, Some("meter" | "progressbar" | "slider" | "spinbutton")) => (
                "a11y/range-name", "this range has no apparent name",
                "Use aria-labelledby or aria-label to describe what is being measured or adjusted (WCAG 4.1.2)."),
            _ if content(&el.children) => return None,
            "button" if self.labeled(el, wrapped) => return None,
            _ if tag == "button" || role == Some("button") => ("a11y/button-name", "this button has no apparent name",
                "Add visible text or name an icon button with aria-label or aria-labelledby (WCAG 4.1.2)."),
            _ if (tag == "a" && attr(el, "href").is_some()) || role == Some("link") => ("a11y/link-name", "this link has no apparent name",
                "Describe the destination with link text or an image alternative (WCAG 2.4.4, 4.1.2)."),
            _ if (is_heading(tag) && !matches!(role,Some("presentation" | "none"))) || role == Some("heading") =>
                ("a11y/empty-heading", "this heading appears empty",
                 "Give the heading text that describes the section (WCAG 2.4.6)."),
            _ => return None,
        };
        Some(Finding {
            span: el.name.span(),
            code,
            message,
            help,
        })
    }
}

/// RSJS visits children of the original tree (including branches) before
/// HTML expansion. Propagate visibility while the event names are available.
pub fn skips_click_checks(el: &Element) -> bool {
    hidden(el) || aria_hidden(el) || el.name == "template"
}

fn native_control(el: &Element) -> bool {
    match el.name.as_markup_str() {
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
        // A type's constructor or builder may return an interactive
        // component. Keep ordinary free functions (e.g. rsjs::server_only)
        // and text transformations subject to the check.
        syn::Expr::Call(call) => matches!(call.func.as_ref(), syn::Expr::Path(path)
            if path.path.segments.iter().rev().nth(1).is_some_and(|s|
                s.ident.to_string().starts_with(char::is_uppercase))),
        syn::Expr::MethodCall(call) => possible_component(&call.receiver),
        syn::Expr::Paren(expr) => possible_component(&expr.expr),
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

fn keyboard_path(el: &Element) -> bool {
    // Existing handlers can use the legacy keypress event. Its presence
    // is a reason to defer to keyboard testing, not proof that every
    // expected key works. https://www.w3.org/TR/uievents/#event-type-keypress
    let key = [
        "on-keydown",
        "on-keyup",
        "on-keypress",
        "onkeydown",
        "onkeyup",
        "onkeypress",
    ]
    .iter()
    .any(|k| attr(el, k).is_some());
    let focusable = attr(el, "tabindex").is_some()
        || (attr(el, "contenteditable").is_some()
            && !value(el, "contenteditable").is_some_and(|v| v.eq_ignore_ascii_case("false")));
    key && focusable
}

fn contains_control(nodes: &[Node]) -> bool {
    nodes.iter().any(|node| match node {
        Node::Element(el) if !hidden(el) && !aria_hidden(el) => {
            native_control(el) || keyboard_path(el) || contains_control(&el.children)
        }
        Node::Fragment(children) => contains_control(children),
        Node::Block(expr) => possible_component(expr),
        _ => false,
    })
}

// A toolbar can listen for clicks bubbling up from its buttons. Container
// roles and a programmatic focus target do not imply a separate action.
// A widget or a tab stop on the parent itself still needs a keyboard path.
fn delegates_click(el: &Element) -> bool {
    if !contains_control(&el.children) {
        return false;
    }
    if attr(el, "tabindex").is_some()
        && !value(el, "tabindex").is_some_and(|s| s.trim().parse::<i32>().is_ok_and(|i| i < 0))
    {
        return false;
    }
    !value(el, "role").is_some_and(|r| {
        matches!(
            r.split_ascii_whitespace().next(),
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

/// [WCAG 2.1.1 Keyboard](https://www.w3.org/TR/WCAG22/#keyboard).
/// Check the authored event names before RSJS replaces handlers with IDs.
/// Only flag likely controls. A container may delegate clicks to native
/// controls, and the handler body or an external shortcut needs runtime review.
pub fn click_finding(el: &Element) -> Option<Finding> {
    let event = attr(el, "on-click").or_else(|| attr(el, "onclick"))?;
    if skips_click_checks(el)
        || attr(el, "-a11y-ok").is_some()
        || native_control(el)
        || el.name == "dialog"
        || keyboard_path(el)
        || delegates_click(el)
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

/// [ARIA in HTML](https://www.w3.org/TR/html-aria/#att-hidden) prohibits
/// hiding a focusable element from assistive technology.
fn focusable(el: &Element, tag: &str) -> bool {
    if matches!(tag, "input" | "button" | "select" | "textarea") {
        return attr(el, "disabled").is_none()
            && !(tag == "input"
                && value(el, "type").is_some_and(|s| s.eq_ignore_ascii_case("hidden")));
    }
    attr(el, "tabindex").is_some()
        || matches!(tag, "summary" | "iframe")
        || (matches!(tag, "a" | "area") && attr(el, "href").is_some())
}

/// Report source-level hints in document order. Returning `Break` stops
/// traversal immediately, including when a bounded validator spends its budget.
pub fn visit(
    root: &HtmlRoot,
    mut report: impl FnMut(Finding) -> ControlFlow<()>,
) -> ControlFlow<()> {
    fn walk(
        t: &Template<'_>,
        nodes: &[Node],
        wrapping_label_used: Option<&Cell<bool>>,
        concealed: bool,
        in_svg: bool,
        report: &mut impl FnMut(Finding) -> ControlFlow<()>,
    ) -> ControlFlow<()> {
        for node in nodes {
            match node {
                Node::Fragment(children) => {
                    walk(t, children, wrapping_label_used, concealed, in_svg, report)?
                }
                Node::Element(el) if !hidden(el) => {
                    let tag = el.name.as_markup_str();
                    if tag == "template" {
                        continue;
                    }
                    let concealed = concealed || aria_hidden(el);
                    let svg = in_svg || tag == "svg";
                    // HTML §4.10.4 associates a wrapping label with the first
                    // labelable descendant only, even across a fragment.
                    let wrapped = wrapping_label_used.is_some_and(|used| {
                        let labelable = match tag {
                            "button" | "meter" | "output" | "progress" | "select" | "textarea" => {
                                true
                            }
                            "input" => native_control(el),
                            _ => false,
                        };
                        labelable && !used.replace(true)
                    });
                    if attr(el, "-a11y-ok").is_none() {
                        if concealed && focusable(el, tag) {
                            report(Finding {
                                span: el.name.span(), code: "a11y/hidden-focus",
                                message: "a focusable element is inside aria-hidden=\"true\"",
                                help: "Even tabindex=-1 can receive focus. Expose the control or make the hidden subtree inert (ARIA in HTML).",
                            })?;
                        } else if !concealed {
                            if let Some(finding) = prohibited_name(el)
                                .or_else(|| t.name_finding(el, tag, wrapped, svg))
                            {
                                report(finding)?;
                            }
                            if let Some(finding) = label_in_name(el, tag) {
                                report(finding)?;
                            }
                            if let Some(finding) = input_purpose(el, tag) {
                                report(finding)?;
                            }
                            if let Some(finding) = click_finding(el) {
                                report(finding)?;
                            }
                        }
                    }
                    let used = Cell::new(false);
                    let label = if tag == "label" {
                        (attr(el, "for").is_none() && (content(&el.children) || named(el)))
                            .then_some(&used)
                    } else {
                        wrapping_label_used
                    };
                    let child_svg =
                        svg && !matches!(tag, "foreignObject" | "foreignobject" | "desc" | "title");
                    walk(t, &el.children, label, concealed, child_svg, report)?;
                }
                _ => {}
            }
        }
        ControlFlow::Continue(())
    }
    let t = Template {
        root,
        labels: OnceCell::new(),
    };
    walk(&t, &root.nodes, None, false, false, &mut report)
}
