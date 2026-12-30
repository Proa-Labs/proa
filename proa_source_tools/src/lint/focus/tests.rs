// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

use super::super::{lint_file, Diagnostic, Path, Severity};
const HOVER: &str = "a11y/hover-keyboard";
const KEY: &str = "a11y/key-target";

fn diagnostics(source: &str) -> Vec<Diagnostic> {
    lint_file(Path::new("sample.rs"), source)
        .into_iter()
        .filter(|d| matches!(d.code, HOVER | KEY))
        .collect()
}

fn codes(markup: &str) -> Vec<&'static str> {
    let source = format!("fn example() {{ html_sync! {{ {markup} }}; }}");
    diagnostics(&source).into_iter().map(|d| d.code).collect()
}

#[test]
fn point_at_each_handler_with_one_hint_per_issue() {
    for name in ["html", "html_sync", "xml", "xml_sync"] {
        let source = format!(
            r#"fn render() {{
    {name}! {{
        <button on_mouseover={{open}} on_mouseout={{close}}>"Details"</button>
        <h2 on_keydown={{handle}}>"Reports"</h2>
    }};
}}"#
        );
        let found = diagnostics(&source);
        if name.starts_with("xml") {
            assert!(found.is_empty());
            continue;
        }
        assert_eq!(found.len(), 2, "{name}");
        for (diag, (code, line, token)) in found
            .iter()
            .zip([(HOVER, 3, "on_mouseover"), (KEY, 4, "on_keydown")])
        {
            assert_eq!(
                (diag.code, diag.line, diag.severity),
                (code, line, Severity::Info)
            );
            let row = source.lines().nth(line - 1).unwrap();
            assert_eq!(diag.column, row.find(token).unwrap() + 1);
        }
    }
}

#[test]
fn hover_enter_and_exit_each_need_a_plausible_alternative() {
    for markup in [
        r#"<button onmouseover={show}>"Price"</button>"#,
        r#"<map name="m"><area href="/north" alt="North" on_mouseover={show} /></map>"#,
        r#"<main hidden={busy}><button on_mouseover={show}>"Price"</button></main>"#,
        r#"<aside inert={pending}><button on_mouseover={show}>"Price"</button></aside>"#,
        r#"<div aria-hidden={loading}><button on_mouseover={show}>"Price"</button></div>"#,
        r#"<button on_pointerdown={start} on_pointerenter={show} on_pointerleave={stop}>"Price"</button>"#,
        r#"<a href="/" on_pointerover={show}>"Article"</a>"#,
        r#"<button on_mouseover={show} on_focus={show} on_mouseout={hide}>"Preview"</button>"#,
        r#"<div tabindex="0" on_pointerleave={hide}>"Gallery"</div>"#,
        r#"<span onmouseenter="preview()">"More"</span>"#,
        r#"<span on_mouseover={show} on_focus={show}>"More"</span>"#,
        r#"<a onmouseover={show} onfocus={show}>"Preview"</a>"#,
        r#"<span contenteditable="false" on_mouseout={hide} on_blur={hide}>"More"</span>"#,
        r#"<fieldset disabled><legend><button onmouseover={show}>"Info"</button></legend></fieldset>"#,
        r#"<button onmouseout={hide} onfocus={show}>"Price"</button>"#,
        r#"<button on_focus={show}><span on_mouseover={show} on_mouseout={hide}>"Cost"</span></button>"#,
        r#"<div on_focus={show}><span on_mouseover={show}>"Cost"</span></div>"#,
        r#"<div onfocusin={show}><span on_mouseover={show}>"Cost"</span></div>"#,
        r#"<div onfocusin={show}><button on_mouseover={show} on_mouseout={hide}>"Cost"</button></div>"#,
        r#"<div on_focus={show}><button on_mouseover={show}>"Cost"</button></div>"#,
        r#"<div tabindex="0" on_focus={show}><button on_mouseover={show}>"Cost"</button></div>"#,
    ] {
        assert_eq!(codes(markup), [HOVER], "{markup}");
    }
    for markup in [
        r#"<button onmouseover={show} onfocus={show}>"Price"</button>"#,
        r#"<button on_pointerdown={start} on_pointerup={end} on_pointerleave={end}>"Press"</button>"#,
        r#"<button on_mousedown={start} on_mouseout={cancel}>"Press"</button>"#,
        r#"<FIELDSET DISABLED><BUTTON on_mouseover={show}>"Offline"</BUTTON></FIELDSET>"#,
        r#"<progress value="1"><a href="/load" on_mouseover={show}>"Status"</a></progress>"#,
        r#"<button on_pointerenter={show} on_focus={show} on_pointerleave={hide} on_blur={hide}>"More"</button>"#,
        r#"<button onmouseover={show} onkeydown={show}>"Price"</button>"#,
        r#"<map name="m"><area href="/north" alt="North" on_mouseover={show} on_focus={show} /></map>"#,
        r#"<map name="m"><area on_mouseover={show} /></map>"#,
        r#"<button on_keydown={show}><span on_mouseover={show}>"Price"</span></button>"#,
        r#"<div onfocusin={show} onfocusout={hide}><button on_mouseover={show} on_mouseout={hide}>"Price"</button></div>"#,
        r#"<div onkeydown={show}><button on_mouseover={show}>"Price"</button></div>"#,
        r#"<button on_focus={show} on_blur={hide}><span on_mouseover={show} on_mouseout={hide}>"Cost"</span></button>"#,
        r#"<a href="/" on_focus={show}><><em><span on_mouseover={show}>"Cost"</span></em></></a>"#,
        r#"<div onmouseover={show}><button>"Reports"</button></div>"#,
        r#"<button disabled on_mouseover={show}>"Offline"</button>"#,
        r#"<fieldset disabled><button on_mouseover={show}>"Offline"</button></fieldset>"#,
        r#"<fieldset disabled><legend hidden>"One"</legend><legend><button onmouseover={show}>"Two"</button></legend></fieldset>"#,
        r#"<input type="hidden" onmouseover={show} />"#,
        r#"<span tabindex="0" on_mouseover={show} on_focus={show}>"More"</span>"#,
        r#"<a href={url} onmouseover={show} onfocus={show}>"Preview"</a>"#,
        r#"<a href="/" on_pointerout={hide} on_blur={hide}>"Home"</a>"#,
        r#"<button on_pointerover={show} _a11y_ok>"Price"</button>"#,
        r#"<button on_click={show}>"More"</button>"#,
    ] {
        assert!(codes(markup).is_empty(), "{markup}");
    }
}

#[test]
fn distinguish_unreachable_keys_from_delegation_or_programmatic_focus() {
    for markup in [
        r#"<h2 onkeydown={open}>"Details"</h2>"#,
        r#"<div on_keyup={save}>"Save"</div>"#,
        r#"<span onkeypress="send()">"Send"</span>"#,
        r#"<div role="button" on_keydown={open}>"Details"</div>"#,
    ] {
        assert_eq!(codes(markup), [KEY], "{markup}");
    }
    for markup in [
        r#"<button onkeydown={open}>"Details"</button>"#,
        r#"<a href="/details" on_keydown={open}>"Details"</a>"#,
        r#"<h2 onkeydown={open}><button>"Reports"</button></h2>"#,
        r#"<div onkeydown={save}>{component}</div>"#,
        r#"<div id="results" on_keydown={save}></div>"#,
        r#"<div onkeyup={save} tabindex="-1">"Save"</div>"#,
        r#"<div onkeyup={save} tabindex="0px">"Save"</div>"#,
        r#"<div on_keydown={save} tabindex={target}>"Save"</div>"#,
        r#"<div contenteditable onkeydown={save}>"Save"</div>"#,
        r#"<dialog onkeydown={cancel}>"Loading"</dialog>"#,
        r#"<div onclick={save} onkeydown={save}>"Save"</div>"#,
        r#"<div on_document_keydown={save}>"Save"</div>"#,
        r#"<div on_keydown={save} _a11y_ok>"Save"</div>"#,
    ] {
        assert!(codes(markup).is_empty(), "{markup}");
    }
}

#[test]
fn only_the_first_summary_can_rely_on_native_focus() {
    for markup in [
        r#"<details><summary>"One"</summary><summary onmouseover={show} onfocus={show}>"Two"</summary></details>"#,
        r#"<details><><summary hidden>"One"</summary></><summary onmouseover={show} onfocus={show}>"Two"</summary></details>"#,
        r#"<section><summary onmouseover={show} onfocus={show}>"More"</summary></section>"#,
    ] {
        assert_eq!(codes(markup), [HOVER], "{markup}");
    }
    for markup in [
        r#"<summary onmouseover={show} onfocus={show}>"More"</summary>"#,
        r#"<details><><summary onmouseover={show} onfocus={show}>"More"</summary></></details>"#,
        r#"<details><summary>"One"</summary><summary tabindex="0" onmouseover={show} onfocus={show}>"Two"</summary></details>"#,
        r#"<details><summary>"One"</summary><details><summary onkeydown={show}>"Two"</summary></details></details>"#,
    ] {
        assert!(codes(markup).is_empty(), "{markup}");
    }
}

#[test]
fn inline_hiding_respects_the_subtree_and_visibility_overrides() {
    for markup in [
        r#"<button style="display:none" on_mouseover={show}>"Preview"</button>"#,
        r#"<button style="display:none; display:hidden" on_mouseover={show}>"Preview"</button>"#,
        r#"<button style="display:none; display:bogus" on_mouseover={show}>"Preview"</button>"#,
        r#"<button style="display:none; /* until open */" on_mouseover={show}>"Preview"</button>"#,
        r#"<div style="display:typo !important;display:none" on_keydown={save}>"Save"</div>"#,
        r#"<button style="display:none; color:var(--ink)" on_mouseover={show}>"Preview"</button>"#,
        r#"<button style="font-family:'Demo; Serif'; visibility:hidden" on_mouseover={show}>"Preview"</button>"#,
        r#"<button style="visibility:hidden; visibility:none" on_mouseover={show}>"Preview"</button>"#,
        r#"<div style="visibility:collapse" on_keydown={save}>"Save"</div>"#,
        r#"<div STYLE="color:red; DISPLAY: None ! important; display:block"><><button style="visibility:visible" onmouseover={show}>"Preview"</button></></div>"#,
        r#"<div style="visibility:hidden"><p on_keydown={save}>"Save"</p></div>"#,
        r#"<div style="visibility:hidden"><div style="visibility:inherit" on_keydown={save}>"Save"</div></div>"#,
    ] {
        assert!(codes(markup).is_empty(), "{markup}");
    }
    for markup in [
        r#"<div style="visibility:hidden"><button style="visibility:visible" onmouseover={show}>"Preview"</button></div>"#,
        r#"<div style="display:none; display:block"><button onmouseover={show}>"Preview"</button></div>"#,
        r#"<button style="display:block!important; display:none" onmouseover={show}>"Preview"</button>"#,
        r#"<button style="display:none; display:inline flex" onmouseover={show}>"Preview"</button>"#,
        r#"<button style="display:none; display:var(--kind)" onmouseover={show}>"Preview"</button>"#,
        r#"<button style="display:hidden; visibility:none" onmouseover={show}>"Preview"</button>"#,
        r#"<button style="display:noneish" onmouseover={show}>"Preview"</button>"#,
        r#"<button style="visibility:hidden;visibility:var(--v, visible)" onmouseover={show}>"Preview"</button>"#,
        r#"<button style="font-family:'Demo;display:none; Serif'" onmouseover={show}>"Preview"</button>"#,
        r#"<button style="--x:var(--fallback, foo;display:none;bar)" onmouseover={show}>"Preview"</button>"#,
        r#"<button style={theme} onmouseover={show}>"Preview"</button>"#,
    ] {
        assert_eq!(codes(markup), [HOVER], "{markup}");
    }
}

#[test]
fn key_events_reach_an_editing_host_not_every_editable_descendant() {
    for markup in [
        r#"<div contenteditable="yes" on_keydown={save}>"Save"</div>"#,
        r#"<div contenteditable><a href="/x" on_keydown={save}>"X"</a></div>"#,
        r#"<div contenteditable=" true " on_keydown={save}>"Save"</div>"#,
        r#"<div contenteditable><span contenteditable="yes" on_keydown={save}>"Text"</span></div>"#,
        r#"<div contenteditable><><span contenteditable="true" on_keydown={save}>"Text"</span></></div>"#,
        r#"<div contenteditable><div contenteditable="false"><span contenteditable="yes" on_keydown={save}>"Text"</span></div></div>"#,
    ] {
        assert_eq!(codes(markup), [KEY], "{markup}");
    }
    for markup in [
        r#"<div contenteditable="" on_keydown={save}>"Save"</div>"#,
        r#"<div contenteditable><a href="/x" on_keydown={save} tabindex="0">"X"</a></div>"#,
        r#"<div contenteditable><a href="/x" on_keydown={save} contenteditable="false">"X"</a></div>"#,
        r#"<div contenteditable><a href="/x" on_keydown={save} contenteditable={mode}>"X"</a></div>"#,
        r#"<div CONTENTEDITABLE="TrUe" on_keydown={save}>"Save"</div>"#,
        r#"<div contenteditable="PLAINTEXT-ONLY" on_keydown={save}>"Save"</div>"#,
        r#"<div contenteditable={enabled} on_keydown={save}>"Save"</div>"#,
        r#"<div contenteditable><div contenteditable="false"><span contenteditable on_keydown={save}>"Text"</span></div></div>"#,
        r#"<div contenteditable><span tabindex="0" on_keydown={save}>"Text"</span></div>"#,
    ] {
        assert!(codes(markup).is_empty(), "{markup}");
    }
}

#[test]
fn a_key_handler_and_a_roving_option_can_control_a_listbox() {
    fn uncontrolled(markup: &str) -> bool {
        let source = format!("fn example() {{ html_sync! {{ {markup} }}; }}");
        lint_file(Path::new("sample.rs"), &source)
            .iter()
            .any(|d| d.code == "a11y/listbox-control")
    }
    let menu = r#"<ul role="listbox" aria-label="Fruit" on_keydown={keys}>
        <li role="option" aria-selected="true" tabindex="0" on_click={pick}>"Apple"</li>
        <li role="option" aria-selected="false" tabindex="-1" on_click={pick}>"Pear"</li>
    </ul>"#;
    for markup in [
        menu.to_owned(),
        menu.replace("<ul ", r#"<ul style="visibility:hidden" "#),
        menu.replace(r#"tabindex="0""#, "tabindex={index}"),
        menu.replace("on_keydown", "onkeyup"),
        r#"<div role="listbox" aria-label="Fruit" tabindex={index} aria-activedescendant={active} on_keydown={keys}>
            <div id="apple" role="option" aria-selected="true">"Apple"</div>
        </div>"#.to_owned(),
        r#"<div role="listbox" on_keydown={keys} aria-label="Fruit"><><div role="group" aria-label="Local">
            <span role="option" tabindex="0" aria-selected="true">"Pear"</span>
        </div></></div>"#.to_owned(),
    ] {
        assert!(!uncontrolled(&markup), "{markup}");
    }
    for markup in [
        menu.replace("on_keydown={keys}", ""),
        menu.replace(r#"tabindex="0""#, r#"tabindex="-1""#),
        menu.replace(r#"tabindex="0""#, r#"tabindex="bad""#),
        menu.replace(r#"tabindex="0""#, r#"tabindex="0" hidden"#),
        menu.replace(r#"tabindex="0""#, r#"tabindex="0" style="display:none""#),
        menu.replace(r#"role="option""#, r#"role="button""#),
        format!(r#"<div role="listbox" aria-label="Outside" on_keydown={{keys}}>{menu}</div>"#),
    ] {
        assert!(uncontrolled(&markup), "{markup}");
    }
}

#[test]
fn native_options_can_provide_a_tab_stop() {
    for (option, reachable) in [
        (r#"<button role="option">"Apple"</button>"#, true),
        (
            r#"<button role="option" tabindex="bad">"Apple"</button>"#,
            true,
        ),
        (
            r#"<button role="option" tabindex="-1">"Apple"</button>"#,
            false,
        ),
        (r#"<button role="option" disabled>"Apple"</button>"#, false),
        (
            r#"<button role="option" disabled tabindex="0">"Apple"</button>"#,
            false,
        ),
        (
            r#"<fieldset disabled><button role="option">"Apple"</button></fieldset>"#,
            false,
        ),
        (r#"<a role="option" href="/apple">"Apple"</a>"#, true),
        (
            r#"<a role="option" href="/apple" tabindex="-1">"Apple"</a>"#,
            false,
        ),
        (r#"<a role="option">"Apple"</a>"#, false),
        (
            r#"<div contenteditable><a role="option" href="/apple">"Apple"</a></div>"#,
            false,
        ),
    ] {
        let option = option.replace(r#"role="option""#, r#"role="option" aria-selected="true""#);
        let source = format!(
            r#"fn demo() {{ html_sync! {{
            <div role="listbox" on_keydown={{keys}} aria-label="Fruit">
                {option}
                <button role="option" aria-selected="false" tabindex="-1">"Pear"</button>
            </div>
        }}; }}"#
        );
        let lint = lint_file(Path::new("sample.rs"), &source);
        assert_eq!(
            lint.iter().any(|d| d.code == "a11y/listbox-control"),
            !reachable,
            "{option}"
        );
    }
}

fn listbox(child: &str) -> String {
    format!(r#"<div role="listbox" aria-label="Fruit" on_keydown={{keys}}>{child}</div>"#)
}

fn assert_listbox_path(markup: &str, reachable: bool) {
    proa_dsl::parse_str(markup).unwrap();
    let source = format!("fn demo() {{ html_sync! {{ {markup} }}; }}");
    let findings = lint_file(Path::new("sample.rs"), &source);
    let count = findings
        .iter()
        .filter(|d| d.code == "a11y/listbox-control")
        .count();
    assert_eq!(count, usize::from(!reachable), "{markup}");
}

#[test]
fn input_options_need_an_available_tab_stop() {
    for (attrs, reachable) in [
        (r#"type="checkbox""#, true),
        (r#"type="button""#, true),
        (r#"TYPE="CHECKBOX" tabindex="bad""#, true),
        ("type={kind} disabled={pending}", true),
        (r#"type="checkbox" tabindex="-1""#, false),
        (r#"type="hidden""#, false),
        (r#"type="HiDdEn" tabindex="0""#, false),
        (r#"type="hidden" tabindex={index}"#, false),
        ("disabled", false),
        ("hidden", false),
        ("inert", false),
    ] {
        let option =
            format!(r#"<input {attrs} role="option" aria-selected="true" aria-label="Apple" />"#);
        assert_listbox_path(&listbox(&option), reachable);
    }
}

#[test]
fn option_controls_inherit_fieldsets_in_the_same_tree() {
    let option =
        r#"<input type="checkbox" role="option" aria-selected="true" aria-label="Apple" />"#;
    let list = listbox(option);
    let fieldset = |body: &str| format!("<fieldset disabled>{body}</fieldset>");
    let legend = |body: &str| format!("<legend>{body}</legend>");
    for (markup, reachable) in [
        (list.replace("on_keydown={keys}", ""), false),
        (listbox(&fieldset(option)), false),
        (listbox(&fieldset(&legend(option))), true),
        (fieldset(&list), false),
        (fieldset(&legend(&list)), true),
        (
            fieldset(&format!(
                r#"<><legend hidden>"First"</legend></>{}"#,
                legend(&list)
            )),
            false,
        ),
        (
            format!(r#"<FIELDSET DISABLED="false"><fieldset>{list}</fieldset></FIELDSET>"#),
            false,
        ),
        (
            format!("<fieldset disabled={{pending}}>{list}</fieldset>"),
            true,
        ),
        (listbox(&format!("<datalist>{option}</datalist>")), false),
        (listbox(&format!("<audio>{option}</audio>")), false),
        (listbox(&format!("<VIDEO controls>{option}</VIDEO>")), false),
        (listbox(&format!("<canvas>{option}</canvas>")), true),
        (listbox(&format!("<noscript>{option}</noscript>")), false),
        (listbox(&format!("<template>{option}</template>")), false),
        (
            fieldset(&format!(
                r#"<fruit-list><template shadowrootmode="open">{list}</template></fruit-list>"#
            )),
            true,
        ),
        (fieldset(&format!("<TEMPLATE>{list}</TEMPLATE>")), true),
        (format!("<template>{}</template>", fieldset(&list)), false),
    ] {
        assert_listbox_path(&markup, reachable);
    }
}

#[test]
fn option_roles_can_be_dynamic_and_links_inherit_editability() {
    let link = r#"<a href="/apple" role="option" aria-selected="true">"Apple"</a>"#;
    let option = r#"<div role={item_role} tabindex="0">"Apple"</div>"#;
    let editable = r#"<span role="option" aria-selected="true" contenteditable>"Apple"</span>"#;
    let editor = |content: &str| format!("<div contenteditable>{content}</div>");
    for (markup, reachable) in [
        (listbox(option), true),
        (listbox(&option.replace('0', "-1")), false),
        (listbox(&option.replace("<div", "<div hidden")), false),
        (
            listbox(&format!("<div role={{wrapper}}>{option}</div>")),
            true,
        ),
        (
            listbox(&option.replace("{item_role}", r#""button""#)),
            false,
        ),
        (editor(&listbox(link)), false),
        (
            editor(&listbox(&link.replace("<a ", r#"<a tabindex="0" "#))),
            true,
        ),
        (
            editor(&listbox(
                &link.replace("<a ", r#"<a contenteditable="false" "#),
            )),
            true,
        ),
        (
            editor(&listbox(link).replace("<div ", r#"<div contenteditable="false" "#)),
            true,
        ),
        (
            editor(&format!("<template>{}</template>", listbox(link))),
            true,
        ),
        (
            listbox(link).replace("<div ", "<div contenteditable "),
            true,
        ),
        (listbox(&link.replace("<a ", "<a contenteditable ")), true),
        (listbox(editable), true),
        (editor(&listbox(editable)), false),
    ] {
        assert_listbox_path(&markup, reachable);
    }
}

#[test]
fn media_controls_can_receive_focus_for_hover_actions() {
    for source in [
        r#"<video controls on_mouseover={show} on_mouseout={hide}></video>"#,
        r#"<audio controls="" on_pointerleave={hide}></audio>"#,
        r#"<VIDEO CONTROLS="false" on_pointerenter={show}></VIDEO>"#,
        r#"<video controls on_mouseover={show} on_focus={show} on_mouseout={hide}></video>"#,
        r#"<div tabindex="0" on_focus={show}><audio controls on_mouseover={show}></audio></div>"#,
        r#"<fieldset disabled><audio controls on_mouseover={show}></audio></fieldset>"#,
        r#"<video tabindex="0" on_mouseover={show}></video>"#,
        r#"<video controls on_mouseover={show}><a href="/a" on_mouseover={show}>"Save"</a></video>"#,
        r#"<canvas><a href="/a" on_mouseover={show}>"Save"</a></canvas>"#,
    ] {
        assert_eq!(codes(source), [HOVER], "{source}");
    }
    for source in [
        r#"<audio controls on_mouseover={show} on_mouseout={hide} on_focus={show} on_blur={hide}></audio>"#,
        r#"<div on_focusin={show} on_focusout={hide}><video controls on_mouseover={show} on_mouseout={hide}></video></div>"#,
        r#"<video controls on_mouseover={show} on_keydown={toggle}></video>"#,
        // A negative index can still receive programmatic focus.
        r#"<video controls tabindex="-1" on_mouseover={show} on_focus={show}></video>"#,
        r#"<audio on_mouseover={show}></audio>"#,
        r#"<video controls={enabled} on_mouseover={show}></video>"#,
        r#"<audio hidden controls on_mouseover={show}></audio>"#,
        r#"<video controls inert on_pointerover={show}></video>"#,
        r#"<audio controls _a11y_ok on_mouseover={show}></audio>"#,
        r#"<canvas controls on_mouseover={show}></canvas>"#,
        r#"<audio controls><a href="/a" on_mouseover={show}>"Save"</a></audio>"#,
        r#"<VIDEO><a href="/a" on_mouseover={show}>"Save"</a></VIDEO>"#,
    ] {
        assert!(codes(source).is_empty(), "{source}");
    }
}

#[test]
fn a_loop_can_supply_the_roving_options() {
    let list = r#"<ul role="listbox" aria-label="Cities" on_keydown={move_focus}>
        {for city in cities {
            html_sync! {
                <li role="option" aria-selected={city.selected} tabindex={city.tabindex}>{city.name}</li>
            }
        }}
    </ul>"#;
    for (markup, expected) in [
        (list.to_owned(), false),
        (list.replace("on_keydown={move_focus}", ""), true),
        (r#"<div role="listbox" aria-label="Cities" on_keydown={keys}>{city.name}</div>"#.to_owned(), true),
        (r#"<div role="listbox" aria-label="Cities" on_keydown={keys}>{CityOptions { cities }}</div>"#.to_owned(), false),
    ] {
        let source = format!("fn example() {{ html_sync! {{ {markup} }}; }}");
        let found = lint_file(Path::new("sample.rs"), &source);
        assert_eq!(found.iter().any(|d| d.code == "a11y/listbox-control"), expected, "{markup}");
    }
}

#[test]
fn a_hidden_list_cannot_supply_its_own_focus_target() {
    let list = r#"<ul id="cities" role="listbox" aria-label="City" tabindex="0" style="visibility:hidden" on_keydown={keys}>
        <li role="option" aria-selected="true" style="visibility:visible" on_mouseover={show}>"Paris"</li>
    </ul>"#;
    let controller = r#"<input role="combobox" aria-label="City" aria-expanded="true"
        aria-controls="cities" aria-activedescendant={active} on_keydown={keys} />"#;
    assert_eq!(codes(list), [HOVER]);
    let inherited = list.replace(r#" style="visibility:hidden""#, "");
    assert_eq!(
        codes(&format!(
            r#"<div style="visibility:hidden">{inherited}</div>"#
        )),
        [HOVER]
    );
    assert!(codes(&inherited).is_empty());
    assert!(codes(&format!("{controller}{list}")).is_empty());
    assert_eq!(
        codes(&format!(
            "{}{list}",
            controller.replace("<input", r#"<input style="visibility:hidden""#)
        )),
        [HOVER]
    );
    assert!(codes(&list.replace("<li", r#"<li tabindex="0""#)).is_empty());
    let wrapped = list.replace(
        r#"style="visibility:visible" on_mouseover={show}>"Paris""#,
        r#"tabindex="0"><span style="visibility:visible" on_mouseover={show}>"Paris"</span>"#,
    );
    assert_eq!(codes(&wrapped), [HOVER]);
}

#[test]
fn a_sibling_can_handle_keys_for_its_own_options() {
    let controller = r#"<input role="combobox" aria-label="City" aria-expanded="true"
        aria-controls="cities" aria-activedescendant={active} on_keydown={keys} />"#;
    let list = r#"<ul id="cities" role="listbox" aria-label="Cities">
        <li role="option" aria-selected="true" on_mouseover={activate}>"Paris"</li>
    </ul>"#;
    for markup in [
        format!("<>{controller}{list}</>"),
        format!("<>{}{list}</>", controller.replace("<input", "<InPuT")),
        format!("<>{list}<>{controller}</></>"),
        format!(
            "{controller}{}",
            list.replace("<ul", r#"<ul style="visibility:hidden""#)
                .replace("<li", r#"<li style="visibility:visible""#)
        ),
        format!("<fieldset disabled><legend>{controller}</legend>{list}</fieldset>"),
    ] {
        assert!(codes(&markup).is_empty(), "{markup}");
    }
    for other in [
        controller.replace("cities", "countries"),
        format!("<TeMpLaTe>{controller}</TeMpLaTe>"),
        format!("<video controls>{controller}</video>"),
        controller.replace("<input", "<INPUT disabled"),
        controller.replace("on_keydown={keys}", ""),
        controller.replace("<input", "<input disabled"),
        format!(r#"<div style="display:none">{controller}</div>"#),
        format!("<fieldset disabled>{controller}</fieldset>"),
    ] {
        assert_eq!(codes(&format!("{other}{list}")), [HOVER], "{other}");
    }
    let wrapped = list.replace(
        r#" on_mouseover={activate}>"Paris""#,
        r#"><strong><span on_mouseover={activate}>"Paris"</span></strong>"#,
    );
    assert!(codes(&format!("{controller}{wrapped}")).is_empty());
    let grouped = wrapped
        .replace("<strong>", "<>")
        .replace("</strong>", "</>");
    assert!(codes(&format!("{controller}{grouped}")).is_empty());
    let siblings = grouped.replace("</span>", r#"</span><><span>"Remove"</span></>"#);
    assert_eq!(codes(&format!("{controller}{siblings}")), [HOVER]);
    let clickable = wrapped.replace("<li", "<li on_click={pick}");
    assert!(codes(&format!("{controller}{clickable}")).is_empty());
    assert_eq!(codes(&wrapped), [HOVER]);
    for extra in [r#"tabindex="0""#, r#"role="button""#] {
        let independent = wrapped.replace("<span", &format!("<span {extra}"));
        assert_eq!(codes(&format!("{controller}{independent}")), [HOVER]);
    }
    let unrelated = list.replace(r#"role="option""#, r#"role="button""#);
    assert_eq!(codes(&format!("{controller}{unrelated}")), [HOVER]);
}

#[test]
fn skip_hidden_controls_and_template_content() {
    for source in [
        r#"<template><button onmouseover={show}>"Buy"</button></template>"#,
        r#"<section hidden><button onmouseover={preview}>"Info"</button></section>"#,
        r#"<div inert><h2 onkeydown={show}>"Title"</h2></div>"#,
        r#"<div aria-hidden="true"><h2 onkeydown={show}>"Title"</h2></div>"#,
    ] {
        assert!(codes(source).is_empty(), "{source}");
    }
}
