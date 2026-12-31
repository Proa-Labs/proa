// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

use super::super::{lint_file, Diagnostic, Path, Severity};

const PARENT: &str = "a11y/role-parent";
const CHILDREN: &str = "a11y/role-children";

fn findings(source: &str) -> Vec<Diagnostic> {
    lint_file(Path::new("sample.rs"), source)
        .into_iter()
        .filter(|d| matches!(d.code, PARENT | CHILDREN))
        .collect()
}

fn codes(markup: &str) -> Vec<&'static str> {
    let source = format!("fn example() {{ html_sync! {{ {markup} }}; }}");
    findings(&source).into_iter().map(|d| d.code).collect()
}

#[test]
fn only_literal_html_roles_get_info_hints_at_their_values() {
    for name in ["html", "html_sync", "xml", "xml_sync"] {
        let source = format!(
            r#"fn render() {{
    {name}! {{
        <div role="tablist"><button>"Map"</button></div>
        <main><div role="listitem">"Fares"</div></main>
    }};
}}"#
        );
        let hints = findings(&source);
        if name.starts_with("xml") {
            assert!(hints.is_empty(), "{source}");
            continue;
        }
        assert_eq!(
            hints
                .iter()
                .map(|d| (d.code, d.line, d.column, d.severity))
                .collect::<Vec<_>>(),
            [
                (CHILDREN, 3, 19, Severity::Info),
                (PARENT, 4, 25, Severity::Info)
            ],
            "{source}"
        );
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("example.rs");
        std::fs::write(&file, &source).unwrap();
        let report = super::super::lint_files_with_source(&[file], Default::default()).unwrap();
        for (hint, value) in hints.iter().zip(["tablist", "listitem"]) {
            let (_, rendered) = report.iter().find(|(d, _)| d.code == hint.code).unwrap();
            assert!(hint.message.contains(value), "{hint:?}");
            let caret = format!(
                "| {}{}\n",
                " ".repeat(hint.column - 1),
                "^".repeat(value.len() + 2)
            );
            assert!(rendered.to_string().contains(&caret), "{rendered}");
        }
    }
}

#[test]
fn known_owners_need_an_item_of_one_matching_kind() {
    for (owner, child) in [
        ("list", "listitem"),
        ("feed", "article"),
        ("grid", "row"),
        ("table", "row"),
        ("treegrid", "row"),
        ("rowgroup", "row"),
        ("row", "cell"),
        ("row", "rowheader"),
        ("row", "columnheader"),
        ("row", "gridcell"),
        ("menu", "menuitem"),
        ("menubar", "menuitemradio"),
        ("menu", "menuitemcheckbox"),
        ("listbox", "option"),
        ("radiogroup", "radio"),
        ("tablist", "tab"),
        ("tree", "treeitem"),
    ] {
        let bad = format!(r#"<div role="{owner}"><span>"Label"</span></div>"#);
        assert_eq!(codes(&bad), [CHILDREN], "{owner}");
        let contents = if child == "row" {
            r#"<span role="cell">"Label"</span>"#
        } else {
            r#""Label""#
        };
        let good = format!(
            r#"<div role="{owner}"><><div><span role="{child}">{contents}</span></div></></div>"#
        );
        assert!(codes(&good).is_empty(), "{good}");
    }
}

#[test]
fn role_children_review_respects_css_order_and_priority() {
    for css in [
        "display:none;display:block",
        "visibility:hidden;visibility:visible",
        "display:flex!important;display:none",
        "font-family:'text;display:none;';display:flex",
    ] {
        assert_eq!(
            codes(&format!(
                r#"<div role="list" style="{css}"><button>"Toggle"</button></div>"#
            )),
            [CHILDREN],
            "{css}"
        );
    }
    for css in [
        "display:none!important;display:block",
        "display:var(--mode)",
        "visibility:collapse",
    ] {
        assert!(
            codes(&format!(
                r#"<div role="list" style="{css}"><button>"Toggle"</button></div>"#
            ))
            .is_empty(),
            "{css}"
        );
    }
}

#[test]
fn implicit_semantics_presentation_and_valid_groups_are_respected() {
    for source in [
        r#"<ul><li role="listitem">"Fares"</li></ul>"#,
        r#"<div role="list"><li>"Fares"</li></div>"#,
        r#"<div role="feed"><article>"News"</article></div>"#,
        r#"<div role="radiogroup"><input type="radio" aria-label="Adult" /></div>"#,
        r#"<table role="grid"><tbody><tr role="row"><th>"Zone"</th><td>"A"</td></tr></tbody></table>"#,
        r#"<ul role="tablist"><li role="none"><button role="tab">"Map"</button></li></ul>"#,
        r#"<div role="list"><div role="presentation"><span role="listitem">"One"</span></div></div>"#,
        r#"<div role="menu"><div role="group"><div role="group"><span role="menuitem">"Open"</span></div></div></div>"#,
        r#"<div role="list"><div role="listitem"/><div role="group"><div role="listitem"/></div></div>"#,
        r#"<div role="listbox"><div role="group"><span role="option">"Map"</span></div></div>"#,
        r#"<div role="tree"><div role="treeitem"><div role="group"><div role="treeitem"/></div></div></div>"#,
        r#"<figure><span role="caption">"Notes"</span></figure>"#,
        r#"<article><div role="radio" aria-checked="true" /></article>"#,
        r#"<div role="button"><div role="article" /></div>"#,
        r#"<div ROLE="LIST"><div role="LISTITEM" /></div>"#,
    ] {
        assert!(codes(source).is_empty(), "{source}");
    }
}

#[test]
fn review_incompatible_parents_and_item_groups() {
    for child in [
        "caption",
        "cell",
        "columnheader",
        "gridcell",
        "rowheader",
        "row",
        "rowgroup",
        "listitem",
        "option",
        "menuitem",
        "menuitemcheckbox",
        "menuitemradio",
        "tab",
        "treeitem",
    ] {
        let source = format!(r#"<main><div role="{child}">"Label"</div></main>"#);
        assert!(codes(&source).contains(&PARENT), "{source}");
    }
    for source in [
        r#"<div role="list"><div role="tabpanel"><span role="listitem"/></div></div>"#,
        r#"<div role="list"><div aria-live="polite"><span role="listitem"/></div></div>"#,
    ] {
        assert!(codes(source).contains(&PARENT), "{source}");
    }
    for source in [
        r#"<ol role="tablist"><li role="listitem">"A"</li></ol>"#,
        r#"<div role="list"><li>"A"</li><span role="link">"B"</span></div>"#,
        r#"<div role="grid"><div role="row"><span>"Fare"</span></div></div>"#,
        r#"<div role="menu"><div role="group"><div role="menuitem"/><div role="group"><div role="treeitem"/></div></div></div>"#,
        r#"<div role="list"><div role="group"><span role="tab"/></div></div>"#,
    ] {
        assert!(codes(source).contains(&CHILDREN), "{source}");
    }
}

#[test]
fn uncertain_inputs_and_composed_fragment_parents_are_deferred() {
    for source in [
        r#"<div role="listitem">"From another component"</div>"#,
        r#"<div><span role="tab">"Another component"</span></div>"#,
        r#"<div role="list">{items}</div>"#,
        r#"<div role="tablist"><div><>{tabs}</></div></div>"#,
        r#"<div role="menu"><my-options /></div>"#,
        r#"<div role="tablist"><span role={role} /></div>"#,
        r#"<div role={parent}><div role="tab"/></div>"#,
        r#"<div role="fancy list"><span role="listitem"/></div>"#,
        r#"<div role="tablist"><span role="special tab"/></div>"#,
        r#"<div role="list" aria-busy="true"/>"#,
        r#"<div aria_busy={loading}><div role="grid" /></div>"#,
        r#"<div role="menu" hidden/>"#,
        r#"<div aria-hidden="true"><div role="menu"/></div>"#,
        r#"<div inert><div role="list"/></div>"#,
        r#"<template><div role="list"/></template>"#,
        r#"<div role="menu" _a11y_ok/>"#,
        r#"<main><div role="listitem" _a11y_ok/></main>"#,
        r#"<div role="list"><span role="listitem" hidden={hidden}/></div>"#,
    ] {
        assert!(codes(source).is_empty(), "{source}");
    }
    assert_eq!(
        codes(r#"<div role="list" aria-busy="false">"A"</div>"#),
        [CHILDREN]
    );
    assert_eq!(
        codes(r#"<div role="list">"One"<span role="listitem" hidden/></div>"#),
        [CHILDREN]
    );
}

#[test]
fn inactive_owners_and_targets_do_not_mask_relationships_in_the_live_tree() {
    for before in [
        r#"<template><div aria-owns="times" /></template>"#,
        r#"<TEMPLATE><div aria-owns={ids} /></TEMPLATE>"#,
        r#"<template><><div aria-owns="times" /></></template>"#,
        r#"<div hidden><div aria-owns="times" /></div>"#,
        r#"<div aria-hidden="true" aria-owns="times" />"#,
        r#"<div inert><div aria-owns={ids} /></div>"#,
    ] {
        assert_eq!(
            codes(&format!(
                r#"{before}<main><button id="times" role="tab">"Times"</button></main>"#
            )),
            [PARENT],
            "{before}"
        );
    }
    // A duplicate ID inside template content does not make the live ID ambiguous.
    assert_eq!(
        codes(
            r#"<div role="list" aria-owns="one" /><template><span id="one" role="listitem" /></template><span id="one" role="tab" />"#
        ),
        [CHILDREN]
    );
}

#[test]
fn ownership_is_local_order_independent_and_never_recursive() {
    for source in [
        r#"<div role="list" aria-owns="a b"/><main><div id="a" role="listitem"/><div id="b" role="listitem"/></main>"#,
        r#"<main><span role="tab" id="A"/></main><div role="tablist" aria_owns="A"/>"#,
        r#"<div role="list" aria-owns="one"><nav><div role="listitem" id="one"/></nav></div>"#,
        r#"<div role="list" aria-owns="one"><div role="navigation"><div role="listitem" id="one"/></div></div>"#,
        r#"<div role="list" aria-owns="outside" />"#,
        r#"<div role="list" aria-owns={item_ids} />"#,
        r#"<div role="tablist" aria-owns="a"/><span id="a" role="tab"/><div id="a" role="listitem"/>"#,
        r#"<div role="list" aria-owns="a"/><div role="listbox" aria-owns="a"/><div role="listitem" id="a"/>"#,
        r#"<div role="list" id="a" aria-owns="a"/>"#,
    ] {
        assert!(codes(source).is_empty(), "{source}");
    }
    assert!(
        codes(r#"<div role="list" aria-owns="id2"/><span id="id2" role="tab"/>"#)
            .contains(&CHILDREN)
    );
    // The IDREF graph is input data. Cycles must not recurse.
    let _ =
        codes(r#"<div role="list" id="a" aria-owns="b"/><div role="list" id="b" aria-owns="a"/>"#);
}

#[test]
fn an_uncertain_context_does_not_hide_independent_checks_inside() {
    for source in [
        r#"<section><div role="tablist"><button>"Map"</button></div></section>"#,
        r#"<section hidden={!open}><div role="tablist"><button>"Map"</button></div></section>"#,
        r#"<main style="padding:1rem"><div role="tablist"><button>"Map"</button></div></main>"#,
        r#"<div role={parent}><div role="menu">"A"</div></div>"#,
        r#"<aside><figure><div role="list">"A"</div></figure></aside>"#,
        r#"<div role="group"><div role="grid">"A"</div></div>"#,
    ] {
        assert_eq!(codes(source), [CHILDREN], "{source}");
    }
}

#[test]
fn avoid_guesses_about_presentation_and_visibility() {
    for source in [
        r#"<ul role="tablist"><li role="none" tabindex="0"><span role="tab"/></li></ul>"#,
        r#"<div role="list"><span role="presentation" ARIA-LABEL="Graphic" /></div>"#,
        r#"<div role="list"><div aria-live="off"><div role="listitem"/></div></div>"#,
        r#"<div role="list" style="display:none"/>"#,
        r#"<section aria-busy="TRUE"><div role="tablist"><button>"Map"</button></div></section>"#,
        r#"<div role="list"><div role="listitem" _a11y_ok /></div>"#,
    ] {
        assert!(codes(source).is_empty(), "{source}");
    }
}

#[test]
fn native_table_parts_depend_on_the_table_role() {
    for source in [
        r#"<div role="tablist"><table role="presentation"><tr><td><button role="tab">"Map"</button></td></tr></table></div>"#,
        r#"<table role="listbox"><tbody><tr role="option"><td>"Map"</td></tr></tbody></table>"#,
        r#"<div role="list"><div role="generic"><div role="listitem">"A"</div></div></div>"#,
        r#"<div role="list"><a><div role="listitem">"A"</div></a></div>"#,
        r#"<div role="radiogroup"><ul><li><input type="radio" aria-label="Adult"/></li></ul></div>"#,
        r#"<div role="feed"><div role="region"><article>"News"</article></div></div>"#,
        r#"<div role="group"><span role="listitem">"Adult"</span></div>"#,
    ] {
        assert!(codes(source).is_empty(), "{source}");
    }
}

#[test]
fn a_likely_intervening_wrapper_only_reports_on_the_item() {
    for source in [
        r#"<div role="tablist"><nav><button role="tab">"Map"</button></nav></div>"#,
        r#"<div role="list"><div aria-live="polite"><div role="listitem">"A"</div></div></div>"#,
        r#"<div role="list"><div role="tabpanel"><div role="listitem">"A"</div></div></div>"#,
    ] {
        assert_eq!(codes(source), [PARENT], "{source}");
    }
}

#[test]
fn wait_for_script_insertions_and_external_owners() {
    for source in [
        r#"<input role="combobox" aria-controls="results" aria-expanded="false"/><div id="results" role="listbox" class="popup"></div>"#,
        r#"<div role="list">" "<template><span role="listitem"/></template></div>"#,
        r#"<div role="tablist"><div aria-owns="t"/></div><button role="tab" id="t">"Map"</button>"#,
        r#"<div role="tablist"><div aria-owns={ids}/></div>"#,
        r#"<div role="list" aria-owns="g"/><div id="g" role="group"><span role="listitem">"A"</span></div>"#,
    ] {
        assert!(codes(source).is_empty(), "{source}");
    }
}

#[test]
fn remote_subtrees_do_not_need_recursive_ownership_resolution() {
    for source in [
        r#"<div role="radiogroup" aria-owns="w"/><ul id="w"><li><input type="radio" aria-label="Adult"/></li></ul>"#,
        r#"<div role="tablist" aria-owns="w"/><div id="w" role="group">{items}</div>"#,
        r#"<section hidden={hidden} aria-busy="true"><div role="tablist"><button>"A"</button></div></section>"#,
        r#"<div role="lst"><div role="listitem">"B"</div></div>"#,
        r#"<div role="list"><div role="future-type">"X"</div></div>"#,
    ] {
        assert!(codes(source).is_empty(), "{source}");
    }
}

#[test]
fn native_semantics_and_opaque_content_do_not_invent_relationships() {
    for source in [
        r#"<div role="listbox"><input type="HIDDEN" name="city" /></div>"#,
        r#"<div role="list"><ul role="none"><li><span role="listitem">"A"</span></li></ul></div>"#,
        r#"<div role="list"><ol role="presentation"><li><span role="listitem">"A"</span></li></ol></div>"#,
        r#"<div role="list"><a href="/">{component}</a></div>"#,
        r#"<div role="tablist"><a>{component}</a></div>"#,
    ] {
        assert_eq!(codes(source), Vec::<&str>::new(), "{source}");
    }
    assert_eq!(
        codes(r#"<div role="tablist"><a href="/"><span role="tab">"One"</span></a></div>"#),
        [PARENT]
    );
}

#[test]
fn static_buttons_and_layout_styles_do_not_hide_missing_tabs() {
    for source in [
        r#"<div role="tablist"><button>{label}</button></div>"#,
        r#"<div role="tablist"><a href="/map">{label}</a></div>"#,
        r#"<div role="tablist"><a href="/route"><svg/>"Route"</a></div>"#,
        r#"<div role="tablist"><span role="link">{label}</span></div>"#,
        r#"<div role="tablist"><button><svg/>"Map"</button></div>"#,
        r#"<main style="display:flex"><div role="tablist"><button>"Map"</button></div></main>"#,
        r#"<div role="tablist" style="display:grid"><div role="button">{label}</div></div>"#,
    ] {
        assert_eq!(codes(source), [CHILDREN], "{source}");
    }
}
