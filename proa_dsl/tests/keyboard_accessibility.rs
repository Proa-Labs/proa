// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

use proa_dsl::consolidate::{validate, validate_bounded};
use proa_dsl::parse_str;

const CODE: &str = "a11y/nested-focus";

fn count(source: &str) -> usize {
    let result = validate(&parse_str(source).unwrap());
    assert!(result.errors.is_empty(), "{source}: {:?}", result.errors);
    result.warnings.iter().filter(|w| w.title == CODE).count()
}

#[test]
fn links_inside_an_editor_are_normally_text() {
    for (attrs, expected) in [
        ("", 0),
        (r#"contenteditable="bogus""#, 0),
        (r#"contenteditable="false""#, 1),
        (r#"tabindex="0""#, 1),
    ] {
        let source = format!(
            r#"<div contenteditable><span role="img" aria-label="Chip"><a href="/x" {attrs}>"X"</a></span></div>"#
        );
        assert_eq!(count(&source), expected, "{source}");
    }
    assert_eq!(
        count(
            r##"<div contenteditable><span role="img" aria-label="Map"><img src="/map.png" alt="Map" usemap="#m" /><map name="m"><area shape="default" href="/x" alt="X" /></map></span></div>"##
        ),
        1
    );
}

#[test]
fn a_checkbox_cannot_reliably_expose_a_separate_link() {
    let source = r#"<p role="checkbox" aria-checked="false" tabindex="0">"Accept "<a href="/terms">"terms"</a></p>"#;
    let result = validate(&parse_str(source).unwrap());
    assert!(result.errors.is_empty(), "{:?}", result.errors);
    let nested: Vec<_> = result.warnings.iter().filter(|w| w.title == CODE).collect();
    assert_eq!(nested.len(), 1);
    assert_eq!(
        nested[0].span.start().column,
        source.find("a href").unwrap()
    );
    assert_eq!(
        count(
            r#"<ul role="menu"><li role="menuitemcheckbox" aria-checked="true"><input type="checkbox" aria-label="Sort" checked />"Sort"</li></ul>"#
        ),
        1
    );
    assert_eq!(
        count(
            r#"<p><label><input type="checkbox" />"Accept terms"</label><a href="/terms">"Read terms"</a></p>"#
        ),
        0
    );
}

#[test]
fn explicit_roles_can_flatten_children_through_fragments_and_wrappers() {
    for role in [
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
    ] {
        let source =
            format!(r#"<div role="{role}"><><span><button>"Details"</button></span></></div>"#);
        let mut found = 0;
        let _ =
            proa_dsl::consolidate::accessibility::visit(&parse_str(&source).unwrap(), |finding| {
                found += usize::from(finding.code == CODE);
                std::ops::ControlFlow::Continue(())
            });
        assert_eq!(found, 1, "{role}");
    }
    for source in [
        r#"<div role="tab" aria-selected="true"><span tabindex="0" role="button">"Delete"</span></div>"#,
        r#"<div role="button"><><input aria-label="Name" /><a href="/more">"More"</a></></div>"#,
        r#"<div role="tab button" aria-selected="true"><textarea aria-label="Name"></textarea></div>"#,
        r#"<div role="button"><fieldset disabled><legend><button>"Help"</button></legend><button>"Apply"</button></fieldset></div>"#,
        r#"<div role="button"><div contenteditable>"Edit"</div></div>"#,
    ] {
        assert_eq!(
            count(source),
            if source.contains("More") { 2 } else { 1 },
            "{source}"
        );
    }
}

#[test]
fn a_dynamic_wrapper_does_not_disable_the_check_for_a_whole_page() {
    for source in [
        r#"<main style={theme_vars}><div role="checkbox" aria-checked="false" tabindex="0">"Accept "<a href="/terms">"terms"</a></div></main>"#,
        r#"<section hidden={away}><div role="button"><a href="/help">"Help"</a></div></section>"#,
        r#"<div role="button"><button tabindex="abc">"Title"</button></div>"#,
        r#"<div role="button"><span tabindex="+0rem">"Title"</span></div>"#,
        r#"<div role="button"><span tabindex="-0rem">"Title"</span></div>"#,
        r#"<div role="button"><A href="/help">"Help"</A></div>"#,
        r#"<button><span contenteditable>"Edit"</span></button>"#,
    ] {
        assert_eq!(count(source), 1, "{source}");
    }
    for source in [
        r#"<div role="button"><section style={visibility}><a href="/help">"Help"</a></section></div>"#,
        r#"<div role="button"><span tabindex="abc">"Edit"</span></div>"#,
        r#"<div role="button"><button tabindex=" -1px">"Edit"</button></div>"#,
        r#"<div style="visibility: hidden"><div role="button"><button>"Title"</button></div></div>"#,
        r#"<div role="button"><a hidden={hidden} href="/help">"Help"</a></div>"#,
    ] {
        assert_eq!(count(source), 0, "{source}");
    }
}

#[test]
fn invalid_display_values_do_not_replace_a_valid_declaration() {
    for (style, expected) in [
        ("display:none; display:bogus", 0),
        ("display:none; display:broken!important", 0),
        ("display:bogus!important; display:none", 0),
        ("display:none; display:flex bogus", 0),
        ("display:none; display:badvar(--layout)", 0),
        ("display:none; display:flow inline block", 0),
        ("display:none; display:grid list-item", 0),
        ("display:none; display: inline flex", 1),
        ("display:none; display:flow-root inline", 1),
        ("display:none; display:block flow list-item", 1),
        ("display:none; display: list-item block", 1),
        ("display:none; display:revert", 1),
        ("display:none; display:revert-rule", 1),
        ("display:none; display:var(--layout, block)", 1),
        ("display:inline-grid!important;display:none", 1),
        ("display:none!important; display:grid", 0),
        ("display:none; display:contents", 1),
    ] {
        let source = format!(
            r#"<div role="checkbox" aria-checked="false" aria-label="A"><span style="{style}"><a href="/x">"B"</a></span></div>"#
        );
        assert_eq!(count(&source), expected, "{style}");
    }
}

#[test]
fn comments_and_substitutions_preserve_the_winning_inline_declaration() {
    for (style, expected) in [
        ("display:none; /* until open */", 0),
        ("/* show */ display:/* first */none; /*display:block*/", 0),
        ("display:none; display:b/**/lock", 0),
        ("display:none; display:block/**/!/**/important", 1),
        ("display:none; /* ; display:block; */", 0),
        ("display:none; /* unfinished", 0),
        ("dis/**/play:none", 1),
        ("font-family:'/*'; display:none", 0),
        ("font-family:'/*'; display:block; /* */ display:none", 0),
        ("display:none; font-family:'/*'; display:block; /* */", 1),
        ("visibility:hidden; visibility:var(--v,visible)", 1),
        (
            "visibility:hidden!important; visibility:var(--v,visible)",
            0,
        ),
        (
            "visibility:var(--v,visible)!important; visibility:hidden",
            1,
        ),
        ("visibility:hidden; visibility:badvar(--v)", 0),
    ] {
        let source = format!(
            r#"<div role="checkbox" aria-checked="false" aria-label="A"><span style="{style}"><a href="/x">"B"</a></span></div>"#
        );
        assert_eq!(count(&source), expected, "{style}");
    }
}

#[test]
fn css_url_contents_do_not_split_declarations() {
    for (style, expected) in [
        ("background:url(a[1.png);display:none", 0),
        ("display:none;background:url(a[1.png);display:block", 1),
        ("background:url(a{1.png);display:none", 0),
        ("background:url(a[1].png); display:none", 0),
        ("background:url(a];display:none;);display:block", 1),
        ("background:url(a'b.png); display:none", 0),
        ("background:url(/img/*.png); display:none", 0),
        ("background:URL(  /img/*icon); visibility:hidden", 0),
        ("background:url('/img/)/*'); display:none", 0),
        ("background:url(/a\\)/*b); display:none", 0),
        ("background:url(/a/*b); /* display:block */ display:none", 0),
        ("display:none; background:url(/a/*b); display:block", 1),
        ("--x:myurl(/* ) ; display:none; */); display:block", 1),
    ] {
        let source = format!(
            r#"<div role="checkbox" aria-checked="false" aria-label="A"><span style={style:?}><a href="/x">"B"</a></span></div>"#
        );
        assert_eq!(count(&source), expected, "{style}");
    }
}

#[test]
fn inline_visibility_can_be_restored_but_display_none_cannot() {
    for (source, expected) in [
        (
            r#"<div role="button"><div style="display:none"><button style="display:block">"Pay"</button></div></div>"#,
            0,
        ),
        (
            r#"<div role="button"><div style="visibility:hidden"><button style="visibility:visible">"Pay"</button></div></div>"#,
            1,
        ),
        (
            r#"<div role="button"><button style="visibility:hidden;visibility:visible !important">"Pay"</button></div>"#,
            1,
        ),
        (
            r#"<div role="button"><button style="display:none!important; display:inline-block">"Pay"</button></div>"#,
            0,
        ),
        (
            r#"<div role="button"><button style="display: none; display: block">"Pay"</button></div>"#,
            1,
        ),
        (
            r#"<div role="button"><button style="display: none-ish">"Pay"</button></div>"#,
            1,
        ),
    ] {
        assert_eq!(count(source), expected, "{source}");
    }
}

#[test]
fn aria_hidden_needs_an_actual_focus_target_in_this_template() {
    for (source, expected) in [
        (
            r#"<div aria-hidden="true" style="display:none"><button>"Pay"</button></div>"#,
            0,
        ),
        (
            r#"<div aria-hidden="true" style="visibility:hidden"><button style="visibility:visible">"Pay"</button></div>"#,
            1,
        ),
        // A standalone summary may or may not be inserted as the first
        // summary of a details element. The parent is unknown here.
        (r#"<summary aria-hidden="true">"More"</summary>"#, 0),
        (
            r#"<details><summary aria-hidden="true">"More"</summary></details>"#,
            1,
        ),
    ] {
        let result = validate(&parse_str(source).unwrap());
        assert!(result.errors.is_empty(), "{source}: {:?}", result.errors);
        assert_eq!(
            result
                .warnings
                .iter()
                .filter(|w| w.title == "a11y/hidden-focus")
                .count(),
            expected,
            "{source}"
        );
    }
}

#[test]
fn use_the_first_recognized_role_including_the_image_alias() {
    use proa_dsl::consolidate::accessibility::visit;
    use std::ops::ControlFlow;

    // Exercise the advisory independently of the validator's diagnostics
    // for unknown or unsupported role tokens.
    for (role, expected) in [
        ("img", 1),
        ("image", 1),
        ("future-role checkbox", 1),
        ("future-role ImAgE", 1),
        ("group img", 0),
        ("graphics-object img", 0),
        ("graphics-symbol img", 1),
        ("doc-pagebreak separator", 1),
        ("future-role", 0),
    ] {
        let source = format!(
            r#"<div role="{role}" aria-label="Station map"><a href="/map">"Map"</a></div>"#
        );
        let mut found = 0;
        let _ = visit(&parse_str(&source).unwrap(), |finding| {
            found += usize::from(finding.code == CODE);
            ControlFlow::Continue(())
        });
        assert_eq!(found, expected, "{role}");
    }
}

#[test]
fn only_the_first_summary_in_details_is_a_native_tab_stop() {
    for (source, expected) in [
        (
            r#"<div role="button"><summary>"Outside"</summary></div>"#,
            0,
        ),
        (
            r#"<div role="button"><details><summary>"Show"</summary></details></div>"#,
            1,
        ),
        (
            r#"<div role="button"><details><><summary hidden>"First"</summary></><summary>"Next"</summary></details></div>"#,
            0,
        ),
        (
            r#"<div role="button"><summary tabindex="0">"Outside"</summary></div>"#,
            1,
        ),
    ] {
        // Invalid nesting still has separate HTML diagnostics.
        let result = validate(&parse_str(source).unwrap());
        let count = result.warnings.iter().filter(|w| w.title == CODE).count();
        assert_eq!(count, expected, "{source}");
    }
}

#[test]
fn count_the_player_once_and_preserve_real_fallback_tab_stops() {
    for (tag, attrs, expected) in [
        ("audio", "", 0),
        ("AUDIO", "controls", 1),
        ("video", "controls", 1),
        ("VIDEO", r#"CONTROLS="false" tabindex="-1""#, 0),
        ("video", r#"controls style="visibility:hidden""#, 0),
        // WebKit can still activate this invisible link using Tab and Enter.
        ("video", "", 1),
        ("canvas", "", 1),
    ] {
        let source = format!(
            r#"<div role="img" aria-label="Train"><{tag} {attrs}>
                <a style="visibility:visible" href="/clip">"Download"</a>
            </{tag}></div>"#
        );
        assert_eq!(count(&source), expected, "{source}");
    }
}

#[test]
fn skip_unavailable_and_nonsequential_targets() {
    for source in [
        r#"<div role="button"><a href="/terms" tabindex="-1">"Terms"</a></div>"#,
        r#"<div role="button"><a href={maybe}>"Terms"</a></div>"#,
        r#"<div role="button"><input type="hidden" /></div>"#,
        r#"<progress value="3" max="10" aria-label="Upload"><a href="/status">"Status"</a></progress>"#,
        r#"<meter aria-label="Storage" value="0.8"><a href="/disk">"More"</a></meter>"#,
        r#"<div role="button"><meter value="0.3"><a href="/disk">"More"</a></meter></div>"#,
        r#"<div role="button"><button disabled>"Cancel"</button></div>"#,
        r#"<div role="button"><input disabled={maybe} /></div>"#,
        r#"<div role="button"><button tabindex={index}>"Cancel"</button></div>"#,
        r#"<div role="button"><button _a11y_ok>"Cancel"</button></div>"#,
        r#"<div role="button"><span tabindex="-1">"Details"</span></div>"#,
        r#"<div role="button"><span hidden><button>"Cancel"</button></span></div>"#,
        r#"<div role="button"><div inert><button>"Cancel"</button></div></div>"#,
        r#"<div role="button"><div style="display:none"><button>"Cancel"</button></div></div>"#,
        r#"<div role="button"><button style="display:none; color:var(--ink)">"Cancel"</button></div>"#,
        r#"<div role="button"><fieldset disabled><button>"Cancel"</button></fieldset></div>"#,
        r#"<div role="button"><template><button>"Cancel"</button></template></div>"#,
        r#"<div role="button"><TEMPLATE><button>"Cancel"</button></TEMPLATE></div>"#,
        r#"<div role="button"><FIELDSET DISABLED><BUTTON>"Cancel"</BUTTON></FIELDSET></div>"#,
        r#"<div role="button"><button aria-hidden="true">"Cancel"</button></div>"#,
        r#"<div role="button">{items}</div><button>"Cancel"</button>"#,
        r#"<div role={kind}><button>"Cancel"</button></div>"#,
        r#"<div role="group"><button>"Cancel"</button></div>"#,
        r#"<div role="listbox"><div role="option" aria-selected="false" tabindex="0">"Train"</div></div>"#,
    ] {
        assert_eq!(count(source), 0, "{source}");
    }
}

#[test]
fn invalid_native_nesting_keeps_its_error_and_advisories_respect_the_budget() {
    let native = validate(&parse_str(r#"<button><a href="/">"Home"</a></button>"#).unwrap());
    assert!(!native.errors.is_empty());
    assert!(!native.warnings.iter().any(|w| w.title == CODE));
    let tab =
        validate(&parse_str(r#"<button><span tabindex="0">"Details"</span></button>"#).unwrap());
    assert!(!tab.errors.is_empty());
    assert!(!tab.warnings.iter().any(|w| w.title == CODE));
    for invalid in [
        r#"<BUTTON><A href="/">"Home"</A></BUTTON>"#,
        r#"<a href="/"><span role="img" aria-label="Logo"><button>"X"</button></span></a>"#,
        r#"<button><details><summary>"Help"</summary></details></button>"#,
    ] {
        let result = validate(&parse_str(invalid).unwrap());
        assert!(!result.errors.is_empty(), "{invalid}");
        assert!(
            !result.warnings.iter().any(|w| w.title == CODE),
            "{invalid}"
        );
    }
    let tree =
        parse_str(r#"<div role="tab" aria-selected="true"><a href="/">"Home"</a><a href="/help">"Help"</a></div>"#)
            .unwrap();
    let bounded = validate_bounded(&tree, 1);
    assert!(bounded.limit_reached);
    assert_eq!(bounded.validation.warnings.len(), 1);
    assert_eq!(bounded.validation.warnings[0].title, CODE);
}
