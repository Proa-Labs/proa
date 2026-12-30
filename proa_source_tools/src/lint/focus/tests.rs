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
