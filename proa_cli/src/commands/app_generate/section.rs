// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

//! Each `.layout()` call has a distinct identity. Reuse a single generated
//! section without moving a route across a mount point or middleware.

use anyhow::{bail, Context, Result};
use syn::{visit::Visit, Expr, ExprMethodCall};

use super::{insert_before_marker, marker_line, APP_ROUTER};

const START: &str = "// proa:pages:start";
const END: &str = "// proa:pages:end";

// Parse the owned method chain as an expression, without requiring a specific
// variable name or rewriting the surrounding router.
const PREFIX: &str = "Router::new()\n";

pub(super) fn insert(source: &mut String, constructor: &str, page: &str) -> Result<()> {
    let start = marker_line(source, START)?.end;
    let end = marker_line(source, END)?.start;
    let pages = source
        .get(start..end)
        .context("the page markers are out of order")?;
    let chain: Expr = syn::parse_str(&format!("{PREFIX}{pages}"))
        .with_context(|| format!("parse the generated page registrations in {APP_ROUTER}"))?;
    let mut sections = Sections {
        constructor,
        offsets: Vec::new(),
    };
    sections.visit_expr(&chain);
    let dot = match sections.offsets.as_slice() {
        [] => {
            let section = format!(
                ".merge(\n    Router::new()\n        {page}\n        .layout({constructor}),\n)"
            );
            return insert_before_marker(source, END, &section);
        }
        [dot] if direct_section(&chain, *dot) => *dot,
        _ => bail!(
            "cannot safely extend `.layout({constructor})` in {APP_ROUTER}. \
             Group the pages before a single `.layout(...)` in `.merge(Router::new()...)`, \
             or generate without `--layout` and move the page into the intended section manually"
        ),
    };

    // Insert just before the dot. Preserve comments, compact chains and CRLF.
    let offset = start + dot - PREFIX.len();
    let indent = source[..offset].rsplit('\n').next().unwrap_or_default();
    if indent.trim().is_empty() {
        let newline = if pages.contains("\r\n") { "\r\n" } else { "\n" };
        let mut line = offset - indent.len();
        // A preceding line comment can describe the layout or suppress a lint.
        for comment in source[start..line].split_inclusive('\n').rev() {
            if !comment.trim_start().starts_with("//") || comment.contains("*/") {
                break;
            }
            line -= comment.len();
        }
        source.insert_str(line, &format!("{indent}{page}{newline}"));
    } else {
        source.insert_str(offset, page);
    }
    Ok(())
}

fn path_is(expr: &Expr, expected: &str) -> bool {
    let Expr::Path(path) = expr else { return false };
    let mut parts = path.path.segments.iter().peekable();
    if parts.peek().is_some_and(|part| part.ident == "self") {
        parts.next();
    }
    path.qself.is_none()
        && path.path.leading_colon.is_none()
        && parts.clone().all(|part| part.arguments.is_empty())
        && parts
            .map(|part| part.ident.to_string())
            .eq(expected.split("::"))
}

// Count matching registrations even inside custom groups. Picking a simple
// one when there is also a nested or protected one would be ambiguous.
struct Sections<'a> {
    constructor: &'a str,
    offsets: Vec<usize>,
}

impl Visit<'_> for Sections<'_> {
    fn visit_expr_method_call(&mut self, call: &ExprMethodCall) {
        if call.method == "layout"
            && call
                .args
                .first()
                .is_some_and(|arg| path_is(arg, self.constructor))
        {
            self.offsets.push(call.dot_token.span.byte_range().start);
        }
        syn::visit::visit_expr_method_call(self, call);
    }
}

fn direct_section(mut chain: &Expr, dot: usize) -> bool {
    while let Expr::MethodCall(call) = chain {
        if call.method == "merge" && call.args.len() == 1 {
            if let Expr::MethodCall(layout) = &call.args[0] {
                if layout.dot_token.span.byte_range().start == dot {
                    return layout.args.len() == 1 && only_pages(&layout.receiver);
                }
            }
        } else if !["page", "page_html", "route", "nest"]
            .iter()
            .any(|name| call.method == *name)
        {
            return false;
        }
        chain = &call.receiver;
    }
    false
}

fn only_pages(mut chain: &Expr) -> bool {
    let mut found = false;
    while let Expr::MethodCall(route) = chain {
        if !(route.method == "page" || route.method == "page_html") || route.args.len() != 2 {
            return false;
        }
        found = true;
        chain = &route.receiver;
    }
    found
        && matches!(chain, Expr::Call(root)
        if root.args.is_empty() && path_is(&root.func, "Router::new"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const LAYOUT: &str = "org::docs_layout::DocsLayout";
    const PAGE: &str = r#".page_html("/new", new::NewPage)"#;

    #[test]
    fn only_edits_the_call_in_the_generated_section() {
        for newline in ["\n", "\r\n"] {
            for indent in ["", "\n            "] {
                let before = format!(
                    r#"// 🛶 an unrelated router uses .layout({LAYOUT})
Router::new()
    {START}
    .merge(Router::new().page("/é", first::FirstPage){indent}.layout(org::docs_layout::DocsLayout),)
    // .layout({LAYOUT})
    {END}
    .layout({LAYOUT})"#
                )
                .replace('\n', newline);
                let mut actual = before.clone();
                insert(&mut actual, LAYOUT, PAGE).unwrap();
                let expected = before.replace(
                    &format!(".layout({LAYOUT}),"),
                    &format!("{PAGE}{}.layout({LAYOUT}),", indent.replace('\n', newline)),
                );
                assert_eq!(actual, expected);
            }
        }
    }

    #[test]
    fn preserves_layout_comments_and_unrelated_sibling_routes() {
        let mut router = format!(
            r#"Router::new()
    {START}
    .merge(Router::new()
        .page("/first", first::FirstPage)
        // Keep the user's settings visible.
        .layout(self::{LAYOUT}))
    .nest("/blog", blog::router())
    .route("/live", get(live))
    {END}
"#
        );
        insert(&mut router, LAYOUT, PAGE).unwrap();
        assert!(router.contains(&format!(
            "{PAGE}\n        // Keep the user's settings visible.\n        .layout(self::{LAYOUT})"
        )));
    }

    #[test]
    fn inserts_after_a_block_comment_ending_in_a_commented_out_page() {
        let mut router = format!(
            r#"Router::new()
    {START}
    .merge(Router::new()
        .page("/first", first::FirstPage)
        /* Old page
        // .page("/old", Old) */
        .layout({LAYOUT}))
    {END}
"#
        );
        insert(&mut router, LAYOUT, PAGE).unwrap();
        assert!(router.contains(&format!("*/\n        {PAGE}\n        .layout({LAYOUT})")));
    }

    #[test]
    fn leaves_ambiguous_or_custom_scopes_untouched() {
        let group = format!(r#"Router::new().page("/a", A).layout({LAYOUT})"#);
        for chain in [
            format!(".merge({group}).merge({group})"),
            format!(r#".nest("/private", {group})"#),
            format!(".merge({group}.layer(auth))"),
            format!(".merge({group}).layer(auth)"),
            format!(
                ".merge({})",
                group.replace(".layout", ".route_layer(auth).layout")
            ),
            format!(".merge({group}).merge({group}.route_layer(auth))"),
            format!(".merge(existing.layout({LAYOUT}))"),
        ] {
            let before = format!("Router::new()\n{START}\n{chain}\n{END}\n");
            let mut actual = before.clone();
            let error = insert(&mut actual, LAYOUT, PAGE).unwrap_err();
            assert!(error.to_string().contains("without `--layout`"), "{error}");
            assert_eq!(actual, before);
        }
    }
}
