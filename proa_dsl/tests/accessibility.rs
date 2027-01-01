// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

use proa_dsl::consolidate::{validate, validate_bounded, Validation};
use proa_dsl::parse_str;

fn check(source: &str) -> Validation {
    validate(&parse_str(source).unwrap_or_else(|errors| panic!("{source}: {errors:?}")))
}

fn hints(source: &str) -> Vec<String> {
    let result = check(source);
    assert!(result.errors.is_empty(), "{source}: {:?}", result.errors);
    result
        .warnings
        .into_iter()
        .filter(|w| w.title.starts_with("a11y/"))
        .map(|w| w.title)
        .collect()
}

#[test]
fn empty_or_decorative_children_do_not_name_controls() {
    for source in [
        r#"<button />"#,
        r#"<button aria-label="  "><svg aria-hidden="true"><title>"close"</title></svg></button>"#,
        r#"<button><span hidden>"Save"</span><img src="icon" alt=""/></button>"#,
        r#"<div role="button"><svg><path d="M1 1" /></svg></div>"#,
        r#"<button aria-describedby="help"><span>" "</span></button>"#,
    ] {
        assert_eq!(hints(source), ["a11y/button-name"], "{source}");
    }
    assert_eq!(
        hints(r#"<a href="/"><img src="icon" alt=""/></a>"#),
        ["a11y/link-name"]
    );
    assert_eq!(
        hints(r#"<div role="img"><span>"icon"</span></div>"#),
        ["a11y/image-name"]
    );
    assert_eq!(
        hints(r#"<iframe src="/map"/><h2>" "</h2><title></title>"#),
        ["a11y/frame-title", "a11y/empty-heading", "a11y/empty-title"]
    );
}

#[test]
fn control_names_recognize_mixed_case_html_without_folding_ids() {
    for source in [
        r#"<button><IMG src="/save.svg" alt="Save" /></button>"#,
        r#"<a href="/"><ImG src="/home.svg" ALT="Home" /></a>"#,
        r#"<h2><IMG src="/news.svg" alt="News" /></h2>"#,
        r#"<LABEL for="City">"City"</LABEL><INPUT id="City" />"#,
    ] {
        assert!(hints(source).is_empty(), "{source}");
    }
    assert_eq!(
        hints(r#"<BUTTON><IMG src="/save.svg" alt="" /></BUTTON>"#),
        ["a11y/button-name"]
    );
    assert_eq!(
        hints(r#"<button><TEMPLATE>"Save"</TEMPLATE></button>"#),
        ["a11y/button-name"]
    );
    assert_eq!(
        hints(r#"<label for="City">"City"</label><InPuT id="city" />"#),
        ["a11y/form-label"]
    );
}

#[test]
fn static_dynamic_and_external_name_sources_are_respected() {
    for source in [
        r#"<button aria_label="Save"><svg aria-hidden="true" /></button>"#,
        r#"<button aria-labelledby="outside"/><a href="/" title="Home" />"#,
        r#"<button><span class="sr-only">"Menu"</span></button>"#,
        r#"<button><img src="download.svg" alt="Download"/></button>"#,
        r#"<button><svg><title>"Dismiss"</title></svg></button>"#,
        r#"<h3><button>{self.label}</button></h3>"#,
        r#"<button><span hidden={open}>"Open"</span><span hidden={!open}>"Close"</span></button>"#,
        r#"<button aria_label={label}/><button>{Icon {}}</button>"#,
        r#"<a href="/">{if logged_in { account } else { login }}</a>"#,
        r#"<label for="close">"Close"</label><button id="close" />"#,
        r#"<iframe src="/map" title="Store locator"/><a id="section"></a>"#,
        r#"<template><button /></template><div inert><button /></div>"#,
    ] {
        assert!(hints(source).is_empty(), "{source}");
    }
}

#[test]
fn an_image_submit_button_needs_action_text_even_if_it_has_an_aria_name() {
    for source in [
        r#"<input type="image" src="s" alt="" />"#,
        r#"<input type="ImAgE" src="s" alt="  " aria-label="Search" />"#,
        r#"<label>"Search"<input type="image" src="s" alt="\t" /></label>"#,
        r#"<INPUT TYPE="IMAGE" SRC="s" ALT="" />"#,
    ] {
        assert_eq!(hints(source), ["a11y/image-button-alt"], "{source}");
    }
    let literal = r#"<input type="image" src="s" alt="" />"#;
    let warning = check(literal)
        .warnings
        .into_iter()
        .find(|w| w.title == "a11y/image-button-alt")
        .unwrap();
    assert_eq!(warning.span.start().column, literal.find("\"\"").unwrap());
    assert_eq!(
        hints(r#"<img src="s" role="button" tabindex="0" alt=" " />"#),
        ["a11y/button-name"]
    );
    let bare = check(r#"<input type="image" src="s" alt />"#);
    assert!(bare.errors.iter().any(|e| e.to_string().contains("alt")));
    assert!(!bare
        .warnings
        .iter()
        .any(|w| w.title == "a11y/image-button-alt"));
    let absent = check(r#"<input type="image" src="s" />"#);
    assert!(absent.errors.iter().any(|e| e.to_string().contains("alt")));
    assert!(!absent.warnings.iter().any(|w| w.title == "a11y/form-label"));
}

#[test]
fn distinguish_decorative_images_from_spaces_and_preserve_dynamic_alternatives() {
    for source in [
        r#"<img src="flower" alt=" " />"#,
        r#"<img src="flower" alt=" \t\n" />"#,
        r#"<IMG SRC="flower" ALT=" " />"#,
    ] {
        assert_eq!(hints(source), ["a11y/image-alt"], "{source}");
    }
    for source in [
        r#"<img src="flower" alt="" />"#,
        r#"<img src="flower" alt="" aria-labelledby="name"/>"#,
        r#"<img src="flower" alt=" Red rose " />"#,
        r#"<img src="flower" alt={description} />"#,
        r#"<img src="flower" alt=" " _a11y_ok />"#,
        r#"<img src="flower" alt=" " aria-label="Rose" />"#,
        r#"<img src="flower" alt=" " role="none" />"#,
        r#"<input type="image" src="s" alt="Search" />"#,
        r#"<input type="image" src="s" alt={action} />"#,
        r#"<input type={kind} src="s" alt="" />"#,
        r#"<input type="image" src="s" alt="" _a11y_ok />"#,
        r#"<template><input type="image" src="s" alt="" /></template>"#,
        r#"<div hidden><img src="flower" alt=" " /></div>"#,
    ] {
        assert!(hints(source).is_empty(), "{source}");
    }
}

#[test]
fn an_explicitly_decorative_image_does_not_name_its_parent() {
    let wrapped =
        check(r#"<a href="/"><><span><img src="s" role="none" alt="Home" /></span></></a>"#);
    assert!(wrapped
        .warnings
        .iter()
        .any(|warning| warning.title == "a11y/link-name"
            && warning.message.contains("presentational role")));
    for (source, expected) in [
        (
            r#"<h1><img src="s" role="presentation" alt="Routes" /></h1>"#,
            "a11y/empty-heading",
        ),
        (
            r#"<a href="/"><img src="s" role="none" alt="Home" /></a>"#,
            "a11y/link-name",
        ),
        (
            // Both none and presentation left the parent unnamed in
            // Chromium and triggered axe button-name in all three engines.
            r#"<button><img src="s" role="none" title="Search" alt="Find" /></button>"#,
            "a11y/button-name",
        ),
    ] {
        assert_eq!(hints(source), [expected], "{source}");
    }
    for source in [
        r#"<a href="/"><img src="s" role="none" alt="Home" aria-describedby="hint" /></a>"#,
        r#"<h1><img src="s" role="presentation" tabindex="-1" alt="Start" /></h1>"#,
        r##"<h1><img src="s" role="presentation" usemap="#map" alt="Routes" /></h1>"##,
        r#"<h1><img src="s" role={role} alt="Routes" /></h1>"#,
        r#"<button>"Find"<img src="s" role="none" alt="Search" /></button>"#,
        r#"<a href="/" aria-label="Home"><img src="s" role="none" alt="Home" /></a>"#,
    ] {
        assert!(hints(source).is_empty(), "{source}");
    }
}

#[test]
fn an_image_alternative_names_the_image_itself_with_a_widget_role() {
    for source in [
        r#"<img src="x" role="button" alt="Close" tabindex="0" onclick="close()" onkeydown="key()"/>"#,
        r#"<img src="x" role="button" alt={label}/>"#,
        r#"<img src="x" role="link" alt="Read article"/>"#,
        r#"<img src="x" role="slider" aria-valuenow="4" alt="Volume"/>"#,
    ] {
        assert!(hints(source).is_empty(), "{source}");
    }
    assert_eq!(
        hints(r#"<img src="x" role="button" alt=""/>"#),
        ["a11y/button-name"]
    );
    // A name does not satisfy the separate keyboard check.
    assert_eq!(
        hints(r#"<img src="x" role="button" alt="Close" on_click={close}/>"#),
        ["a11y/click-keyboard"]
    );
}

#[test]
fn a_composite_graphic_keeps_its_children_and_needs_its_own_name() {
    let chart =
        r#"<div role="img" aria-label="Sales rose 5%"><span>"▂"</span><span>"▇"</span></div>"#;
    let result = check(chart);
    assert!(result.errors.is_empty());
    assert!(result.warnings.is_empty());
    let unnamed = chart.replace(r#" aria-label="Sales rose 5%""#, "");
    assert_eq!(hints(&unnamed), ["a11y/image-name"]);
    let empty = check(r#"<span role="img" aria-label="New"/>"#);
    assert!(empty
        .warnings
        .iter()
        .any(|w| w.title.contains("prefer <img>")));
}

#[test]
fn svg_titles_name_their_direct_parent_only() {
    for source in [
        r#"<svg><g role="img"><title>"Sales"</title><rect width="4" height="9"/></g></svg>"#,
        r#"<svg role="img"><><title>{label}</title></></svg>"#,
        r#"<svg role="img"><TITLE>"Map"</TITLE></svg>"#,
        r#"<SVG role="img"><Title>"Map"</Title></SVG>"#,
        r#"<svg role="img" aria-label="Sales"><text>"40"</text></svg>"#,
    ] {
        assert!(hints(source).is_empty(), "{source}");
    }
    for source in [
        r#"<svg role="img"><text>"40"</text></svg>"#,
        r#"<svg role="img"><g><title>"Section"</title></g></svg>"#,
        r#"<SVG><FOREIGNOBJECT><div role="img"><title>"HTML"</title></div></FOREIGNOBJECT></SVG>"#,
        r#"<svg><g role="img"><path d="M0 0"/></g></svg>"#,
    ] {
        assert_eq!(hints(source), ["a11y/image-name"], "{source}");
    }
}

#[test]
fn range_values_are_not_control_names() {
    assert_eq!(
        hints(r#"<progress max="5" value="2">"40%"</progress><meter max="5" value="3"/>"#),
        ["a11y/form-label", "a11y/form-label"]
    );
    for role in ["meter", "progressbar", "slider", "spinbutton"] {
        let source = format!(r#"<div role="{role}" aria-valuenow="40">"40"</div>"#);
        assert_eq!(hints(&source), ["a11y/range-name"]);
    }
    assert!(hints(
        r#"<label for="sent">"Upload"</label><progress id="sent" value="0.4"/>
        <label>"Charge"<meter value="0.9"/></label>
        <div role="progressbar" aria-label={task}/>"#
    )
    .is_empty());
}

#[test]
fn aria_naming_depends_on_the_effective_role() {
    for source in [
        r#"<div aria-label="Photos"/>"#,
        r#"<div popover role="generic" aria-label="Filters"/>"#,
        r#"<p popover aria-label="Filters">"Show all"</p>"#,
        r#"<span aria-labelledby="summary">"50"</span>"#,
        r#"<code aria-label={snippet} />"#,
        r#"<time datetime="2026-01-02" aria-label="Jan 2">"1/2"</time>"#,
        r#"<time role="time" datetime="2026-01-02" aria-label="Jan 2">"1/2"</time>"#,
        r#"<TIME role="time" datetime="2026-01-02" aria-label="Jan 2">"1/2"</TIME>"#,
        r#"<SPAN aria-label="Info">"More"</SPAN>"#,
        r#"<p role="generic" aria-label="Explanation">"Available"</p>"#,
        r#"<div role="presentation" aria-label="Separator"/>"#,
    ] {
        assert_eq!(hints(source), ["a11y/prohibited-name"], "{source}");
    }
    assert_eq!(
        hints(r#"<button><span aria-label="Close"/></button>"#),
        ["a11y/button-name", "a11y/prohibited-name"]
    );
    for source in [
        r#"<div role="group" aria-label="Photos"/>"#,
        r#"<button popovertarget="filters">"Filters"</button><div id="filters" popover aria-label="Filters"/>"#,
        r#"<span popover="manual" aria-labelledby="summary">"50"</span>"#,
        r#"<div role={role} aria-label={name} />"#,
        r#"<span role="img" aria-label="Sun"/>"#,
        r#"<time role="link" tabindex="0" aria-label="Jan 2">"1/2"</time>"#,
        r#"<span role="time" aria-label="Jan 2">"1/2"</span>"#,
        r#"<p role="link" tabindex="0" aria-labelledby="text">"Go"</p>"#,
        r#"<div contenteditable aria-label="Message"/>"#,
        r#"<header aria-label="Site"/><footer aria-label="Legal"/>"#,
    ] {
        assert!(hints(source).is_empty(), "{source}");
    }
}

#[test]
fn hidden_controls_can_still_take_the_wrapping_label() {
    for first in [
        r#"<span hidden><input /></span>"#,
        r#"<button hidden>"Choose"</button>"#,
        r#"<><span inert><select></select></span></>"#,
        r#"<input disabled hidden />"#,
        r#"<span aria-hidden="true"><input disabled /></span>"#,
        r#"<span hidden><INPUT /></span>"#,
    ] {
        let source = format!(r#"<label>"City"{first}<input name="city" /></label>"#);
        assert_eq!(hints(&source), ["a11y/form-label"], "{first}");
    }
    for first in [
        r#"<input type="hidden"/>"#,
        r#"<span hidden><input type="HIDDEN" /></span>"#,
        r#"<template><input /></template>"#,
        r#"<span inert>"Help"</span>"#,
        r#"<span hidden><input type={kind} /></span>"#,
    ] {
        let source = format!(r#"<label>"City"{first}<input name="city" /></label>"#);
        assert!(hints(&source).is_empty(), "{first}");
    }
    let explicit = r#"<label for="city">"City"<input hidden /><input id="city" /></label>"#;
    assert!(hints(explicit).is_empty());
}

#[test]
fn wrapping_labels_can_name_a_different_control_without_scripting() {
    for source in [
        r#"<label>"City"<noscript><input name="city" /></noscript></label>"#,
        r#"<label>"City"<><span><noscript><input /></noscript></span></><input /></label>"#,
        r#"<label>"City"<NOSCRIPT><input /></NOSCRIPT><input /></label>"#,
        r#"<LABEL for="city">"City"</LABEL><input id="city" />"#,
    ] {
        assert!(hints(source).is_empty(), "{source}");
    }
    for source in [
        r#"<label>"City"<input /><noscript><input /></noscript></label>"#,
        r#"<label>"City"<noscript><input hidden /><input /></noscript></label>"#,
        r#"<label>"City"<noscript><input /></noscript><noscript><input /></noscript></label>"#,
        r#"<label>"City"<noscript><input /></noscript><input /><input /></label>"#,
        r#"<TEMPLATE><label for="city">"City"</label></TEMPLATE><input id="city" />"#,
    ] {
        assert_eq!(hints(source), ["a11y/form-label"], "{source}");
    }
}

#[test]
fn labels_match_only_their_controls_in_either_direction_across_fragments() {
    let input = r#"
        <>
            <label for="country">"Country"</label>
            <select id="country"><option>"USA"</option></select>
            <label><span>"Postal code"</span><input id="zip" /></label>
            <textarea id="note" />
        </>
        <label for="note">"Note"</label>
        <input aria-labelledby={ids} />
        <label for={target}>"Dynamic"</label><input id={target} />
    "#;
    assert!(hints(input).is_empty());
    assert_eq!(
        hints(r#"<label>"Price"<><span><input name="min"/></span></><input name="max"/></label>"#),
        ["a11y/form-label"]
    );
    assert!(
        hints(r#"<label>"Price"<input type="hidden"/><input name="price"/></label>"#).is_empty()
    );
    for source in [
        r#"<input type="email" placeholder="Work email" />"#,
        r#"<label for="elsewhere">"Name"</label><input id="name" />"#,
        r#"<label for="other">"Name"<input id="name"/></label>"#,
        r#"<label><select><option>"one"</option></select></label>"#,
        r#"<textarea aria-label=" ">"Default value"</textarea>"#,
        r#"<input type="button" value=" "/>"#,
        r#"<input type="checkbox" checked/>"#,
    ] {
        assert_eq!(hints(source), ["a11y/form-label"], "{source}");
    }
    assert!(hints(
        r#"
        <input type="HIDDEN"/><input type="reset"/><input type="submit"/>
        <input type="image" src="/find" alt="Find"/><input type="button" value="OK"/>
        <input type={kind}/><input aria-label="Search" /><select aria-labelledby="label" />
    "#
    )
    .is_empty());
}

#[test]
fn click_only_controls_need_a_keyboard_path() {
    assert!(
        hints(r#"<div style="display:none"><div on_click={save}>"Save"</div></div>"#).is_empty()
    );
    assert_eq!(
        hints(
            r#"<div style="visibility:hidden"><div style="visibility:visible" on_click={save}>"Save"</div></div>"#
        ),
        ["a11y/click-keyboard"]
    );
    // The outer action lacks a keyboard path, and its role flattens
    // the separate Cancel button. Report both issues in document order.
    assert_eq!(
        hints(r#"<div role="button" on_click={save}><button>"Cancel"</button></div>"#),
        ["a11y/click-keyboard", "a11y/nested-focus"]
    );
    for source in [
        r#"<div on_click={save}>"Save"</div>"#,
        r#"<span onclick="save()" tabindex="0">"Save"</span>"#,
        r#"<div role="button" on_click={save} on_keydown={activate}>"Save"</div>"#,
        r#"<div role="button" onclick="save()" onkeypress="activate(event)">"Save"</div>"#,
        r#"<a on_click={save}>"Save"</a>"#,
        r#"<div on_click={save}>{label}</div>"#,
        r#"<div on_click={save}>{LABEL}</div>"#,
        r#"<div on_click={save}><LABEL>"Save"</LABEL></div>"#,
        r#"<div on_click={save}><audio><button>"Save"</button></audio></div>"#,
        r#"<div on_click={save}>{strings::LABEL}</div>"#,
        r#"<div on_click={save}>{Some(label)}</div>"#,
        r#"<div on_click={save}>{Option::Some(label)}</div>"#,
        r#"<div on_click={save}>{String::from(label)}</div>"#,
        r#"<div on_click={save}>{SafeText::from_trusted(label)}</div>"#,
        r#"<div on_click={save}>{Plan::Pro.label()}</div>"#,
        r#"<div on_click={save}>{rsjs::server_only(label)}</div>"#,
        r#"<div on_click={save}>{label.trim()}</div>"#,
        r#"<div on_click={save}>{show.then_some(label)}</div>"#,
        r#"<div on_click={save}>{show.then(|| label.trim())}</div>"#,
        r#"<div tabindex="0" on_click={save}><button>"Cancel"</button></div>"#,
        r#"<div on_click={save}>{if done { "Done" } else { "Save" }}</div>"#,
    ] {
        assert_eq!(hints(source), ["a11y/click-keyboard"], "{source}");
    }
    for source in [
        r#"<button on_click={save}>"Save"</button>"#,
        r#"<BUTTON on_click={save}>"Save"</BUTTON>"#,
        r#"<div on_click={delegate}><BuTtOn>"Save"</BuTtOn></div>"#,
        r#"<DIALOG on_click={close}>"Details"</DIALOG>"#,
        r#"<audio controls><span on_click={save}>"Save"</span></audio>"#,
        r#"<a href="/" onclick="log()">"Home"</a>"#,
        r#"<span tabindex="0" role="button" on_click={save} on_keyup={activate}>"Save"</span>"#,
        r#"<div tabindex="0" onclick="save()" onkeydown="activate()">"Save"</div>"#,
        r#"<div role="button" tabindex="0" onclick="save()" onkeypress="activate(event)">"Save"</div>"#,
        r#"<div role="button" tabindex="0" on_click={save} on_keypress={activate}>"Save"</div>"#,
        r#"<sl-button on_click={activate}>"Save"</sl-button>"#,
        r#"<div on_click={delegate}><sl-button>"Save"</sl-button></div>"#,
        r#"<div on_click={delegate}><button>"Save"</button></div>"#,
        r#"<div role="toolbar" aria-label="Format" on_click={delegate}><button>"Bold"</button></div>"#,
        r#"<div role="group" on_click={delegate}><button>"Save"</button></div>"#,
        r#"<div role="tablist" aria-label="Views" on_click={select}>
            <div role="tab" aria-selected="true" tabindex="0" on_keydown={keys}>"Code"</div>
        </div>"#,
        r#"<div tabindex="-1" on_click={delegate}><button>"Save"</button></div>"#,
        r#"<div on_click={delegate}>{Link::new("Open", url)}</div>"#,
        r#"<div on_click={delegate}>{ui::Link::new("Open", url).class("strong")}</div>"#,
        r#"<div on_click={delegate}>{Button { children: Some("Save") }}</div>"#,
        r#"<div on_click={delegate}>{SaveButton}</div>"#,
        r#"<div on_click={delegate}>{ui::SaveButton}</div>"#,
        r#"<div on_click={delegate}>{ActionButton("Save")}</div>"#,
        r#"<div on_click={delegate}>{ui::ActionButton("Save")}</div>"#,
        r#"<div on_click={delegate}>{to_async(Button::new("Save"))}</div>"#,
        r#"<div on_click={delegate}>{Some(SaveButton)}</div>"#,
        r#"<div on_click={delegate}>{show.then_some(SaveButton)}</div>"#,
        r#"<div on_click={delegate}>{show.then(|| SaveButton)}</div>"#,
        r#"<div on_click={delegate}>{(SaveButton, CancelButton)}</div>"#,
        r#"<div on_click={delegate}>{if show { html_sync! { <button>"Open"</button> } }}</div>"#,
    ] {
        assert!(hints(source).is_empty(), "{source}");
    }
}

#[test]
fn disabled_children_cannot_receive_delegated_clicks() {
    assert_eq!(
        hints(
            r#"<fieldset disabled>
            <legend><div on_click={delegate}><button>"Enable"</button></div></legend>
            <div on_click={save}><button>"Current"</button></div>
        </fieldset>"#
        ),
        ["a11y/click-keyboard"]
    );
    for child in [
        r#"<button disabled>"Current"</button>"#,
        r#"<input aria-label="Edit" disabled />"#,
        r#"<label>"Edit"<input disabled /></label>"#,
        r#"<select aria-label="Plan" disabled><option>"Basic"</option></select>"#,
        r#"<textarea aria-label="Notes" disabled />"#,
        r#"<fieldset disabled><button>"Current"</button></fieldset>"#,
        r#"<fieldset disabled><fieldset disabled><legend><button>"Current"</button></legend></fieldset></fieldset>"#,
    ] {
        let source = format!(r#"<div on_click={{select}}>"Pro plan"{child}</div>"#);
        assert_eq!(hints(&source), ["a11y/click-keyboard"], "{child}");
    }
    for child in [
        r#"<button disabled={saving}>"Save"</button>"#,
        r#"<label>"Edit"<input /></label>"#,
        r#"<button disabled>"Saving"</button><button>"Undo"</button>"#,
        r#"<fieldset disabled={saving}><button>"Save"</button></fieldset>"#,
        r#"<fieldset disabled><><legend><button>"Edit"</button></legend></></fieldset>"#,
        r#"<fieldset disabled><a href="/">"Help"</a></fieldset>"#,
    ] {
        let source = format!(r#"<div on_click={{delegate}}>{child}</div>"#);
        assert!(hints(&source).is_empty(), "{child}");
    }
}

#[test]
fn composite_keyboard_handlers_only_cover_their_own_items() {
    for source in [
        r#"<ul role="listbox" tabindex="0" aria-label="City" aria-activedescendant={active} on_keydown={keys}>
            <li id="nyc" role="option" aria-selected="true" on_click={pick}>"New York"</li>
        </ul>"#,
        r#"<div role="tablist" on_keydown={keys}>
            <div role="tab" tabindex="0" aria-selected="true" on_click={pick}>"A"</div>
            <div role="tab" tabindex="-1" aria-selected="false" on_click={pick}>"B"</div>
        </div>"#,
        r#"<div role="menu" tabindex="0" on_keydown={keys}>
            <><div role="group"><div role="menuitem" on_click={pick}>"Save"</div></div></>
        </div>"#,
    ] {
        assert!(hints(source).is_empty(), "{source}");
    }
    for source in [
        r#"<div role="listbox" aria-label="Size" tabindex="0">
            <div role="option" aria-selected="true" on_click={pick}>"A"</div>
        </div>"#,
        r#"<div role="listbox" aria-label="Size" on_keydown={keys}>
            <div role="option" aria-selected="true" on_click={pick}>"A"</div>
        </div>"#,
        r#"<div role="menu" tabindex="0" on_keydown={keys}>
            <div role="button" on_click={pick}>"Delete"</div>
        </div>"#,
        r#"<div role="menu" tabindex="0" on_keydown={keys}>
            <div role="menu">
                <div role="menuitem" on_click={pick}>"Delete"</div>
            </div>
        </div>"#,
    ] {
        assert_eq!(hints(source), ["a11y/click-keyboard"], "{source}");
    }
}

#[test]
fn only_the_item_label_can_share_the_items_keyboard_path() {
    let list = r#"<ul role="listbox" tabindex="0" aria-label="Cities" on_keydown={keys}>
        <li role="option" aria-selected="true">
            <strong><span on_click={pick}>"Paris"</span></strong>
        </li>
    </ul>"#;
    assert!(hints(list).is_empty());
    let grouped = list
        .replace("<strong>", "<><strong><>")
        .replace("</strong>", "</></strong></>");
    assert!(hints(&grouped).is_empty());
    assert!(hints(&grouped.replace("<span", "<></><span")).is_empty());
    assert_eq!(
        hints(&list.replace("<span", r#"<span tabindex="0""#)),
        ["a11y/nested-focus", "a11y/click-keyboard"]
    );
    for markup in [
        list.replace("on_keydown={keys}", ""),
        list.replace(r#"tabindex="0""#, ""),
        list.replace("<span", r#"<span role="button""#),
        list.replace("<span", r#""Remove "<span"#),
        list.replace("<strong", r#""Destination "<strong"#),
        list.replace("<strong", "<strong on_click={another}"),
        grouped.replace("</span>", r#"</span><span>"Remove"</span>"#),
        grouped.replace("<strong", "<strong on_click={another}"),
    ] {
        assert_eq!(hints(&markup), ["a11y/click-keyboard"], "{markup}");
    }
}

#[test]
fn a_visible_option_needs_a_reachable_keyboard_target() {
    let list = r#"<ul id="cities" role="listbox" aria-label="City" tabindex="0" style="visibility:hidden" on_keydown={keys}>
        <li role="option" aria-selected="true" style="visibility:visible" on_click={pick}>"Paris"</li>
    </ul>"#;
    assert_eq!(hints(list), ["a11y/click-keyboard"]);
    // A visible option can pass its keys up to a hidden listener.
    assert!(hints(&list.replace("<li", r#"<li tabindex="0""#)).is_empty());
    let input = r#"<input role="combobox" aria-label="City" aria-expanded="true"
        aria-controls="cities" aria-activedescendant={active} on_keydown={keys} />"#;
    assert!(hints(&format!("{input}{list}")).is_empty());
}

#[test]
fn keyboard_controller_can_be_a_sibling_of_the_popup() {
    let popup = r#"<ul id="cities" role="listbox" aria-label="Cities">
        <li id="nyc" role="option" aria-selected="true" on_click={pick}>"New York"</li>
    </ul>"#;
    let input = r#"<input role="combobox" aria-label="City" aria-expanded="true"
        aria-controls="cities" aria-activedescendant={active} on_keydown={keys} />"#;
    for source in [
        format!("<div>{input}{popup}</div>"),
        format!("<div>{}{popup}</div>", input.replace("<input", "<INPUT")),
        format!("<div><fieldset disabled><legend>{input}</legend></fieldset>{popup}</div>"),
        format!(
            "<div>{}{popup}</div>",
            input.replace("<input", "<input disabled={loading}")
        ),
        format!(
            "<div>{input}{}</div>",
            popup
                .replace(" on_click={pick}", "")
                .replace("<ul", "<ul on_click={pick}")
        ),
        format!("<>{popup}<>{input}</></>"),
        format!(
            "<div>{}{popup}</div>",
            input.replace("cities", "districts cities")
        ),
    ] {
        assert!(hints(&source).is_empty(), "{source}");
    }
    for other in [
        input.replace("cities", "other-cities"),
        input.replace("<input", r#"<INPUT type="hidden" tabindex="0""#),
        input.replace("on_keydown={keys}", ""),
        input.replace("on_keydown", "on_click"),
        input.replace("<input", "<input disabled"),
        format!("<fieldset disabled>{input}</fieldset>"),
        format!("<div inert>{input}</div>"),
        format!(r#"<div style="display:none">{input}</div>"#),
        format!(r#"<div style="visibility:hidden">{input}</div>"#),
        format!("<template>{input}</template>"),
        format!("<TEMPLATE>{input}</TEMPLATE>"),
        format!("<AUDIO>{input}</AUDIO>"),
    ] {
        assert_eq!(
            hints(&format!("<div>{other}{popup}</div>")),
            ["a11y/click-keyboard"],
            "{other}"
        );
    }
    let delegated = popup
        .replace(" on_click={pick}", "")
        .replace("<ul", "<ul on_click={pick}");
    assert_eq!(hints(&delegated), ["a11y/click-keyboard"]);
}

#[test]
fn native_grid_cells_can_delegate_keys_to_the_grid() {
    let grid = r#"<table role="grid" aria-label="Choose a date" on_keydown={keys}>
        <tbody><tr>
            <th scope="row" tabindex="-1" on_click={pick}>"Week 1"</th>
            <td tabindex="-1" on_click={pick}>"12"</td>
            <td tabindex="0" on_click={pick}>"13"</td>
        </tr></tbody>
    </table>"#;
    assert!(hints(grid).is_empty());
    let upper = grid.replace("th", "TH").replace("td", "TD");
    assert!(hints(&upper).is_empty());
    let nested = r#"<td><TABLE><tbody><tr><td tabindex="0" on_click={pick}>"12"</td></tr></tbody></TABLE></td>"#;
    assert_eq!(
        hints(&grid.replace(r#"<td tabindex="0" on_click={pick}>"13"</td>"#, nested)),
        ["a11y/click-keyboard"]
    );
    let delegated = grid
        .replace(" on_click={pick}", "")
        .replace("<table", "<table on_click={pick}");
    assert!(hints(&delegated).is_empty());
    assert_eq!(
        hints(&delegated.replace("on_keydown={keys}", "")),
        ["a11y/click-keyboard"]
    );
    assert_eq!(
        hints(
            &delegated
                .replace("tabindex=\"0\"", "")
                .replace("tabindex=\"-1\"", "")
        ),
        ["a11y/click-keyboard"]
    );
    assert!(!check(grid)
        .warnings
        .iter()
        .any(|warning| warning.title.contains("tabindex=0 but no role")));
    assert_eq!(
        hints(&grid.replace("on_keydown={keys}", "")),
        ["a11y/click-keyboard"; 3]
    );
    assert_eq!(
        hints(&grid.replace("role=\"grid\"", "")),
        ["a11y/click-keyboard"; 3]
    );
}

#[test]
fn hidden_editors_and_media_controls_can_receive_focus_without_tabindex() {
    for source in [
        r#"<div aria-hidden="true"><div contenteditable="true"></div></div>"#,
        r#"<div aria-hidden="true" contenteditable />"#,
        r#"<section aria-hidden="true"><div contenteditable="" /></section>"#,
        r#"<span contenteditable="PLAINTEXT-ONLY" aria-hidden="true" />"#,
        r#"<div aria-hidden="true" contenteditable><div contenteditable="true" /></div>"#,
        r#"<div contenteditable><div contenteditable="false"><span contenteditable aria-hidden="true" /></div></div>"#,
        r#"<div contenteditable><span contenteditable aria-hidden="true" tabindex="-1" /></div>"#,
        r#"<div contenteditable><a href="/x" aria-hidden="true" tabindex="-1">"X"</a></div>"#,
        r#"<div contenteditable><a href="/x" aria-hidden="true" contenteditable="false">"X"</a></div>"#,
        r#"<audio controls aria-hidden="true" />"#,
        r#"<video controls aria-hidden="true" />"#,
    ] {
        assert_eq!(hints(source), ["a11y/hidden-focus"], "{source}");
    }
    for source in [
        r#"<div aria-hidden="true" contenteditable="FaLsE" />"#,
        r#"<div aria-hidden="true" contenteditable="invalid" />"#,
        r#"<div aria-hidden="true" contenteditable={mode} />"#,
        r#"<div contenteditable><span aria-hidden="true" contenteditable /></div>"#,
        r#"<div contenteditable><a href="/x" aria-hidden="true">"X"</a></div>"#,
        r#"<div inert aria-hidden="true"><div contenteditable /></div>"#,
        r#"<audio aria-hidden="true" /><video aria-hidden="true" />"#,
    ] {
        assert!(hints(source).is_empty(), "{source}");
    }
}

#[test]
fn optional_attributes_alone_do_not_establish_focusability() {
    assert!(hints(
        r#"
        <div aria-hidden="true">
            <span tabindex={maybe_tabindex}>"Icon"</span>
            <a href={maybe_url}>"Open"</a>
            <video controls={show_controls} />
            <input type={kind} />
        </div>
    "#
    )
    .is_empty());
    // A button needs no tabindex to receive focus.
    assert_eq!(
        hints(r#"<button aria-hidden="true" tabindex={maybe_tabindex}>"Save"</button>"#),
        ["a11y/hidden-focus"]
    );
}

#[test]
fn disabled_fieldsets_exempt_the_first_legend_and_leave_other_focus_targets_alone() {
    for source in [
        r#"<fieldset disabled aria-hidden="true"><button>"Save"</button></fieldset>"#,
        r#"<fieldset disabled><div aria-hidden="true"><input tabindex="0" /><textarea /><select /></div></fieldset>"#,
        r#"<fieldset disabled aria-hidden="true"><legend><button disabled>"Edit"</button></legend><button>"Save"</button></fieldset>"#,
        r#"<fieldset disabled aria-hidden="true"><fieldset disabled><legend><button>"Edit"</button></legend></fieldset></fieldset>"#,
        r#"<fieldset disabled aria-hidden="true"><><legend hidden /><legend><button>"Edit"</button></legend></></fieldset>"#,
    ] {
        assert!(hints(source).is_empty(), "{source}");
    }
    for source in [
        r#"<fieldset disabled aria-hidden="true"><legend><span><button>"Edit"</button></span></legend><button>"Save"</button></fieldset>"#,
        r#"<fieldset disabled><><legend><input aria-hidden="true" /></legend></><input aria-hidden="true" /></fieldset>"#,
        r#"<fieldset disabled aria-hidden="true"><a href="/">"Help"</a></fieldset>"#,
        r#"<fieldset disabled aria-hidden="true"><div contenteditable /></fieldset>"#,
        r#"<fieldset disabled aria-hidden="true"><span tabindex="0" /></fieldset>"#,
        r#"<fieldset aria-hidden="true"><button>"Save"</button></fieldset>"#,
    ] {
        assert_eq!(hints(source), ["a11y/hidden-focus"], "{source}");
    }
}

#[test]
fn audio_without_controls_does_not_make_its_fallback_keyboard_reachable() {
    for source in [
        r#"<audio aria-hidden="true"><a href="/clip">"Save"</a></audio>"#,
        r#"<div aria-hidden="true"><AUDIO><span><button>"Play"</button></span></AUDIO></div>"#,
    ] {
        assert!(hints(source).is_empty(), "{source}");
    }
    for source in [
        r#"<audio aria-hidden="true" tabindex="0"><a href="/clip">"Save"</a></audio>"#,
        r#"<audio controls><a aria-hidden="true" href="/clip">"Save"</a></audio>"#,
        r#"<audio controls={player}><a aria-hidden="true" href="/clip">"Save"</a></audio>"#,
        r#"<video><a aria-hidden="true" href="/clip">"Save"</a></video>"#,
        r#"<div aria-hidden="true"><audio></audio><a href="/clip">"Save"</a></div>"#,
    ] {
        assert_eq!(hints(source), ["a11y/hidden-focus"], "{source}");
    }
}

#[test]
fn hidden_focus_and_opt_out_have_local_scope_and_respect_the_budget() {
    assert_eq!(
        hints(
            r#"<div aria-hidden="true"><span tabindex="-1"></span><button disabled>"OK"</button></div>"#
        ),
        ["a11y/hidden-focus"]
    );
    assert_eq!(
        hints(r#"<div _a11y_ok on_click={save}><button /></div>"#),
        ["a11y/button-name"]
    );
    assert!(hints(r#"<button _a11y_ok /><input type="text" _a11y_ok />"#).is_empty());
    assert!(!check(r#"<img _a11y_ok />"#).errors.is_empty());
    let root = parse_str("<button/><input/><textarea/>").unwrap();
    let result = validate_bounded(&root, 2);
    assert!(result.limit_reached);
    assert_eq!(result.validation.warnings.len(), 2);
    assert_eq!(result.validation.warnings[1].title, "a11y/form-label");
}

#[test]
fn role_fallbacks_drive_required_states_values_and_names() {
    use proa_dsl::consolidate::accessibility::first_recognized_role;
    assert_eq!(
        first_recognized_role("unknown\tChEcKbOx button"),
        Some("checkbox")
    );
    assert_eq!(first_recognized_role("widget typo"), None);
    assert_eq!(
        first_recognized_role("graphics-symbol img"),
        Some("graphics-symbol")
    );
    assert_eq!(first_recognized_role("IMAGE link"), Some("img"));
    assert_eq!(
        first_recognized_role("doc-chapter article"),
        Some("doc-chapter")
    );
    for (source, expected) in [
        (
            r#"<div role="future checkbox">"Agree"</div>"#,
            "aria-checked",
        ),
        (
            r#"<div role="FUTURE sWiTch checkbox" aria-checked="mixed">"Sound"</div>"#,
            "use true or false",
        ),
        (
            r#"<div role="widget checkbox" aria-checked="true">"Agree"</div>"#,
            "abstract ARIA role",
        ),
        (r#"<span role="list-box"/>"#, "\"listbox\""),
        (
            r#"<span role="typo misspelling"/>"#,
            "not a valid ARIA role",
        ),
        (
            r#"<span role="doc-chaptr"/>"#,
            "Did you mean \"doc-chapter\"",
        ),
        (
            r#"<span role="graphics-symbols"/>"#,
            "Did you mean \"graphics-symbol\"",
        ),
    ] {
        let result = check(source);
        assert!(
            result
                .errors
                .iter()
                .any(|e| e.to_string().contains(expected)),
            "{source}: {:?}",
            result.errors
        );
    }
    assert_eq!(
        hints(r#"<div role="unknown BUTTON checkbox"/>"#),
        ["a11y/button-name"]
    );
    assert_eq!(
        hints(r#"<span role="future code" aria-label="Tag"/>"#),
        ["a11y/prohibited-name"]
    );
    assert!(hints(
        r#"<ul role="future LiStBoX" aria-label="Cities" tabindex="0" on_keydown={keys}>
        <li role="future Option" aria-selected="true" on_click={select}>"Paris"</li>
    </ul>"#
    )
    .is_empty());
}

#[test]
fn graphics_and_publishing_roles_are_valid_and_graphics_need_names() {
    for source in [
        r#"<section role="doc-chapter">"Chapter 1"</section>"#,
        r#"<span role="doc-pagebreak" aria-label="Page 12"/>"#,
        r#"<svg role="graphics-document"><title>"Rainfall"</title><g role="graphics-object"/></svg>"#,
        r#"<svg><circle role="graphics-symbol img" aria-label="March"/></svg>"#,
        r#"<svg role="graphics-document">{graphic}</svg>"#,
        r#"<span role="image" title="Cloudy"/>"#,
    ] {
        assert!(hints(source).is_empty(), "{source}");
    }
    for source in [
        r#"<svg role="graphics-document"><g><title>"January"</title></g></svg>"#,
        r#"<svg><circle role="graphics-symbol"/></svg>"#,
        r#"<span role="image"/>"#,
    ] {
        assert_eq!(hints(source), ["a11y/image-name"], "{source}");
    }
}

#[test]
fn aria_properties_follow_explicit_implicit_and_inherited_roles() {
    for source in [
        r#"<a href="/cart" aria-pressed="true">"Cart"</a>"#,
        r#"<button aria-sort="ascending">"Sort"</button>"#,
        r#"<div role="note" aria_checked="false">"Heads up"</div>"#,
        r#"<div role="future note" aria-expanded="true"/>"#,
        r#"<audio controls aria-orientation="horizontal" />"#,
        r#"<input type="CHECKBOX" aria-label="Save" aria-multiline="false"/>"#,
        r#"<button ARIA_SELECTED="false">"Zoom"</button>"#,
        r#"<div role="tab" aria-valuetext="new">"Inbox"</div>"#,
    ] {
        assert_eq!(hints(source), ["a11y/role-property"], "{source}");
    }
    for source in [
        r#"<button aria-pressed="true">"Mute"</button>"#,
        r#"<button role="tab" aria-selected="false">"Help"</button>"#,
        r#"<a href="/help" aria-expanded="true">"Help"</a>"#,
        r#"<div role="treeitem" aria-checked="true" aria-level="1">"Inbox"</div>"#,
        r#"<div role="option" aria-checked="true" aria-selected="false">"Blue"</div>"#,
        r#"<div role="rowheader" aria-sort="ascending" aria-colindex="1">"Email"</div>"#,
        r#"<div role="switch" aria-checked="true" aria-readonly="true">"Sound"</div>"#,
        r#"<input list="items" aria-expanded="true" aria-label="Search"/>"#,
        r#"<input type={kind} aria-checked="false" aria-label="Size"/>"#,
        r#"<button role={role} aria-selected="true">"News"</button>"#,
        r#"<button aria-selected={selected}>"News"</button>"#,
        r#"<div role="note" aria-live="polite">"Heads up"</div>"#,
        r#"<td aria-selected="true">"Seat 12"</td>"#,
    ] {
        assert!(hints(source).is_empty(), "{source}");
    }
}

#[test]
fn custom_field_values_and_wrapping_labels_do_not_name_a_div() {
    for source in [
        r#"<label>"First name"<span role="textbox"/></label>"#,
        r#"<label for="n">"First name"</label><div role="textbox" id="n" />"#,
        r#"<div role="searchbox" contenteditable>"Paris"</div>"#,
        r#"<div role="combobox" aria-expanded="false" aria-controls="cities">"Paris"</div>"#,
        r#"<button role="combobox" aria-expanded="false" aria-controls="cities">"Paris"</button>"#,
        r#"<label><span><button role="combobox" aria-expanded="false" aria-controls="cities">"Paris"</button></span></label>"#,
        r#"<label><meter value="0.9">"90%"</meter></label>"#,
    ] {
        assert_eq!(hints(source), ["a11y/form-label"], "{source}");
    }
    for source in [
        r#"<div role="textbox" aria-labelledby="name" contenteditable>"Ana"</div>"#,
        r#"<label for="city">"City"</label><button id="city" role="combobox" aria-expanded="false" aria-controls="cities">"Paris"</button>"#,
        r#"<label>"City"<button role="combobox" aria-expanded="false" aria-controls="cities">"Paris"</button></label>"#,
        r#"<label>"Speed"<button role="slider" aria-valuenow="50">"50"</button></label>"#,
        r#"<label>"Search"<input type="search"/></label>"#,
        r#"<div role="textbox" aria_label={name}/>"#,
        r#"<div role="listbox" aria-labelledby="cities"/>"#,
        r#"<div role="option" aria-selected="true">{city}</div>"#,
        r#"<button role="switch" aria-checked="true">"Dark mode"</button>"#,
        r#"<div role="checkbox" aria-checked="true"><span>"Save"</span></div>"#,
        r#"<shop-field role="textbox"/>"#,
    ] {
        assert!(hints(source).is_empty(), "{source}");
    }
    for source in [
        r#"<div role="switch" aria-checked="true"/>"#,
        r#"<div role="dialog"><h2>"Confirm"</h2></div>"#,
        r#"<div role="listbox"><div role="option" aria-selected="true">"Blue"</div></div>"#,
        r#"<div role="tab"><svg aria-hidden="true"/></div>"#,
    ] {
        assert_eq!(hints(source), ["a11y/widget-name"], "{source}");
    }
}

#[test]
fn explicit_form_and_table_names_follow_the_published_aria_version() {
    for source in [
        r#"<div role="table"></div>"#,
        r#"<form role="form"></form>"#,
        r#"<div role="future form"></div>"#,
    ] {
        let result = check(source);
        let names = result
            .warnings
            .iter()
            .filter(|w| w.title == "a11y/widget-name")
            .collect::<Vec<_>>();
        assert_eq!(names.len(), 1, "{source}");
        assert!(
            names[0].message.contains("1.2") && names[0].message.contains("1.3 draft"),
            "{source}"
        );
    }
    for source in [
        r#"<form></form>"#,
        r#"<table><tr><td>"1"</td></tr></table>"#,
        r#"<table role="table"><caption>"Orders"</caption></table>"#,
        r#"<div role="table" aria-label="Orders"></div>"#,
        r#"<form role="form" aria-labelledby="search"></form>"#,
        r#"<div role="form" aria-label={label}></div>"#,
    ] {
        assert!(
            !hints(source).iter().any(|h| h == "a11y/widget-name"),
            "{source}"
        );
    }
}

#[test]
fn static_active_descendant_needs_a_focus_path() {
    assert_eq!(
        hints(r#"<div role="listbox" aria-label="Size" aria-activedescendant="first"/>"#),
        ["a11y/active-descendant-focus"]
    );
    for source in [
        r#"<div tabindex="-1" role="listbox" aria-label="Size" aria-activedescendant="first"/>"#,
        r#"<div contenteditable role="textbox" aria-label="City" aria-activedescendant="first"/>"#,
        r#"<input role="combobox" aria-label="City" aria-expanded="true" aria-controls="cities" aria-activedescendant="first"/>"#,
        r#"<div role="listbox" aria-label="Size" tabindex={focus} aria-activedescendant="first"/>"#,
        r#"<div role="listbox" aria-label="Size" aria-activedescendant={active}/>"#,
    ] {
        assert!(hints(source).is_empty(), "{source}");
    }
}

#[test]
fn selected_host_overrides_and_suppression_are_local() {
    for source in [
        r#"<button role="heading" aria-level="2">"Continue"</button>"#,
        r#"<h2 role="button" tabindex="0">"Continue"</h2>"#,
        r#"<textarea role="note" aria-label="Comments"/>"#,
    ] {
        assert_eq!(hints(source), ["a11y/role-override"], "{source}");
    }
    for source in [
        r#"<h2><button>"Continue"</button></h2>"#,
        r#"<h2 role="tab" aria-selected="true">"Home"</h2>"#,
        r#"<h2 role="doc-subtitle">"Tools"</h2>"#,
        r#"<button role="link">"Details"</button>"#,
        r#"<button _a11y_ok role="heading" aria-selected="true">"Continue"</button>"#,
        r#"<aside hidden><button aria-selected="true">"News"</button></aside>"#,
    ] {
        assert!(hints(source).is_empty(), "{source}");
    }
    let root = parse_str(
        r#"<button aria-checked="true" aria-selected="true" aria-sort="ascending">"Save"</button>"#,
    )
    .unwrap();
    let result = validate_bounded(&root, 2);
    assert!(result.limit_reached);
    assert_eq!(result.validation.warnings.len(), 2);
}

#[test]
fn malformed_aria_input_is_a_diagnostic_even_at_utf8_boundaries() {
    for source in [
        r#"<div role="🛸"/>"#,
        r#"<div role="doc-abé"/>"#,
        r#"<div role="graphics-abé"/>"#,
        r#"<div aria_="x"/>"#,
        r#"<div aria_à漢字="x"/>"#,
    ] {
        let result = check(source);
        assert_eq!(result.errors.len(), 1, "{source}");
        assert!(result.errors[0].to_string().contains("not a valid ARIA"));
    }
}

#[test]
fn aria_tables_distinguish_lists_states_and_native_semantics() {
    for source in [
        r#"<div aria-relevant="removals additions text" aria-dropeffect="copy move" />"#,
        r#"<div aria-hidden="undefined" aria-expanded="undefined" aria-busy="TRUE"/>"#,
        r#"<div role="spinbutton" aria-label="Amount"/>"#,
        r#"<div role="scrollbar" aria-controls="list" aria-valuenow="0"/>"#,
        r#"<input type="checkbox" role="checkbox" aria-label="Save"/>"#,
        r#"<input role="slider" type="range" aria-label="Quantity"/>"#,
        r#"<h2 role="heading">"Title"</h2><option role="option">"One"</option>"#,
        r#"<select role="combobox" aria-label="State"/>"#,
        r#"<div role="checkbox" aria-checked="mixed">"All"</div>"#,
        r#"<div aria-rowspan="0" aria-setsize="-1" aria-colcount="-1"/>"#,
    ] {
        assert!(check(source).errors.is_empty(), "{source}");
    }
    for (source, needle) in [
        (
            r#"<div role="scrollbar" aria-valuenow="1"/>"#,
            "aria-controls",
        ),
        (
            r#"<div aria-relevant="removals unknown"/>"#,
            "aria-relevant",
        ),
        (r#"<div aria-atomic="sometimes"/>"#, "aria-atomic"),
        (
            r#"<div role="switch" aria-checked="undefined"/>"#,
            "aria-checked",
        ),
        (
            r#"<div role="radio" aria-checked="mixed"/>"#,
            "aria-checked",
        ),
        (r#"<div role="heading" aria-level="0"/>"#, "aria-level"),
        (r#"<div aria-rowspan="-1"/>"#, "aria-rowspan"),
        (r#"<div aria-valuenow="NaN"/>"#, "aria-valuenow"),
        (
            r#"<div aria-posinset="3" aria-setsize="2"/>"#,
            "aria-posinset",
        ),
    ] {
        let result = check(source);
        assert!(
            result.errors.iter().any(|e| e.to_string().contains(needle)),
            "{source}"
        );
    }
}

#[test]
fn languages_distinguish_registered_primaries_from_words_and_misspellings() {
    for bad in ["dutch", "English", "invalid", "em-US", "eng", "zz", "qzz"] {
        let source = format!(r#"<html lang="{bad}"><p lang="{bad}">"Hello"</p></html>"#);
        assert_eq!(
            hints(&source),
            ["a11y/page-language", "a11y/passage-language"],
            "{source}"
        );
        let result = check(&source);
        assert!(
            result.warnings.iter().all(|w| w.message.contains("IANA")),
            "{source}"
        );
    }
    for good in [
        "en",
        "FR",
        "pt-BR",
        "fr-CH",
        "zh-Hant-TW",
        "zh-cmn-Hans-CN",
        "es-419",
        "sl-rozaj-biske-1994",
        "de-CH-1901",
        "es-u-nu-latn",
        "en-a-aaa-B-bb-x-1",
        "en-0-foo",
        "de-x-phonebk",
        "X-company",
        "qaa",
        "qtz",
        "und",
        "mul",
        "zxx",
        "yue",
        "tlh",
        "en-GB",
        "qaa-Qaaa-QM",
        "qtz-Qabx-XZ-x-priv",
        "es-001",
        "en-US-u-ca-gregory",
        "sgn-ase",
        "zh-yue-Hant-HK",
        "de-1901-x-1901",
        "i-lux",
        "I-DEFAULT",
        "en-GB-oed",
        "sgn-BE-FR",
        "iw",
    ] {
        let source = format!(r#"<html lang="{good}"><p lang="{good}">"Hello"</p></html>"#);
        assert!(check(&source).warnings.is_empty(), "{source}");
    }
}

#[test]
fn unknown_subtags_name_the_part_to_correct() {
    for (tag, reason) in [
        ("en-UK", "region"),
        ("en-Fake", "script"),
        ("en-cmn", "extended language"),
        ("en-bogus", "variant"),
    ] {
        let source = format!(r#"<html lang="{tag}"></html>"#);
        let result = check(&source);
        assert!(
            result
                .warnings
                .iter()
                .any(|w| w.title == "a11y/page-language" && w.message.contains(reason)),
            "{source}"
        );
    }
}

#[test]
fn language_checks_do_not_disappear_in_initially_hidden_panels() {
    for wrapper in [
        "section hidden",
        "div inert",
        r#"div aria-hidden="true""#,
        "template",
    ] {
        let tag = wrapper.split_whitespace().next().unwrap();
        let source = format!(r#"<{wrapper}><p lang="en_US">"Hello"</p></{tag}>"#);
        assert_eq!(hints(&source), ["a11y/passage-language"], "{source}");
    }
    let result = check(r#"<html lang="de-1901-1901"><p lang="en-a-xa-A-xb">"Hello"</p></html>"#);
    assert_eq!(result.warnings.len(), 2);
    for warning in result.warnings {
        assert!(warning.message.contains("repeated") && warning.message.contains("§2.2.9"));
    }
}

#[test]
fn language_extensions_use_distinct_case_insensitive_singletons() {
    for key in ('a'..='z').chain('0'..='9') {
        let upper = key.to_ascii_uppercase();
        let source = format!(r#"<p lang="de-{upper}-foo">"Hallo"</p>"#);
        assert!(hints(&source).is_empty(), "{source}");
        let repeated = format!(r#"<p lang="de-{key}-foo-{upper}-bar">"Hallo"</p>"#);
        if key == 'x' {
            assert!(hints(&repeated).is_empty(), "{repeated}");
        } else {
            assert_eq!(hints(&repeated), ["a11y/passage-language"], "{repeated}");
        }
    }
}

#[test]
fn languages_reject_malformed_subtags_without_guessing_at_runtime_values() {
    for bad in [
        "#1",
        "en_US",
        "-en",
        " fr",
        "it ",
        "es--419",
        "en-",
        "Français",
        "a",
        "i-madeup",
        "x",
        "x-",
        "en-x",
        "es-4",
        "en-a",
        "en-U-X-test",
        "en-US-GB",
        "en-US-Latn",
        "en-abcd-12",
        "en-abc-deu-fra-xyz",
        "de-1a9",
        "de-1901-1901",
        "sl-rozaj-ROZAJ",
        "zh-cmn-yue",
        "en-UK",
        "en-998",
        "en-Qaby",
        "en-Fake-GB",
        "en-fakefoo",
        "en-cmn",
        "zh-漢字",
        "en-123456789",
        "en-a-test-A-test",
        "de-0-foo-0-bar",
    ] {
        let source = format!(r#"<p lang="{bad}">"Hello"</p>"#);
        assert_eq!(hints(&source), ["a11y/passage-language"], "{source}");
    }
    assert_eq!(hints(r#"<html lang></html>"#), ["a11y/page-language"]);
    assert!(hints(r#"<html lang={locale}><p lang>{text}</p></html>"#).is_empty());
    assert_eq!(
        hints(r#"<html _a11y_ok lang="English"><p lang="eng">"Hello"</p></html>"#),
        ["a11y/passage-language"]
    );
    let root = parse_str(r#"<html><p lang="English">"Hello"</p></html>"#).unwrap();
    let limited = validate_bounded(&root, 1);
    assert!(limited.limit_reached);
    assert_eq!(limited.validation.warnings.len(), 1);
}

#[test]
fn page_language_requires_a_nonempty_tag() {
    for source in [
        r#"<html></html>"#,
        r#"<html lang=" "></html>"#,
        r#"<html lang="en_US"></html>"#,
    ] {
        assert!(
            check(source)
                .warnings
                .iter()
                .any(|w| w.message.contains("3.1.1")),
            "{source}"
        );
    }
    for source in [
        r#"<html lang="es-419"></html>"#,
        r#"<html lang="zh-Hant-TW"></html>"#,
        r#"<html lang={lang}></html>"#,
    ] {
        assert!(
            !check(source)
                .warnings
                .iter()
                .any(|w| w.message.contains("3.1.1")),
            "{source}"
        );
    }
}

#[test]
fn plain_label_must_survive_an_accessible_name_override() {
    for source in [
        r#"<button aria-label="Send message">"Save"</button>"#,
        r#"<BuTtOn aria-label="Send message">"Save"</BuTtOn>"#,
        r#"<button role="future button" aria-label="Submit">"Save"</button>"#,
        r#"<a href="/basket" aria_label="Checkout">"View cart"</a>"#,
        r#"<details><summary aria-label="More">"Shipping"</summary></details>"#,
    ] {
        assert_eq!(hints(source), ["a11y/label-in-name"], "{source}");
    }
    for source in [
        r#"<button aria-label="Next item">"Next…"</button>"#,
        r#"<button role="combobox" aria-label="City" aria-expanded="false" aria-controls="cities">"Paris"</button>"#,
        r#"<button role="future slider" aria-label="Volume" aria-valuenow="50">"Medium"</button>"#,
        r#"<button role={kind} aria-label="City">"Paris"</button>"#,
        r#"<button aria-label="Open your résumé">"RÉSUMÉ"</button>"#,
        r#"<button aria-label="Close">"×"</button>"#,
        r#"<button aria-label="Bold">"B"</button>"#,
        r#"<button aria-label={self.name}>"Save"</button>"#,
        r#"<button aria-label="Save">{content}</button>"#,
        r#"<button aria-label="Send" aria-labelledby="other">"Save"</button>"#,
        r#"<a href="/" aria-label="Home"><span>"Front page"</span></a>"#,
    ] {
        assert!(hints(source).is_empty(), "{source}");
    }
}

#[test]
fn mixed_case_tags_reach_the_same_accessibility_checks() {
    for (source, code) in [
        (
            r#"<INPUT aria-label="Name" autocomplete="given name" />"#,
            "a11y/autocomplete",
        ),
        (
            r#"<A href="/saved" aria-pressed="true">"Saved"</A>"#,
            "a11y/role-property",
        ),
        (
            r#"<MeTa name="viewport" content="user-scalable=no" />"#,
            "a11y/viewport-zoom",
        ),
        (
            r#"<AuDiO autoplay src="/clip.wav"></AuDiO>"#,
            "a11y/audio-autoplay",
        ),
    ] {
        assert_eq!(hints(source), [code], "{source}");
    }
    assert!(hints(r#"<InPuT aria-label="Name" autocomplete="given-name" />"#).is_empty());
}

#[test]
fn autofill_tokens_follow_html_order_and_field_groups() {
    for tokens in [
        "off",
        " ON ",
        "username webauthn",
        "current-password",
        "one-time-code",
        "section-blue SHIPPING address-line1",
        "work email",
        "billing mobile TEL",
        "cc-csc",
    ] {
        let source = format!(r#"<input aria-label="Field" autocomplete="{tokens}" />"#);
        assert!(hints(&source).is_empty(), "{tokens}");
    }
    for tokens in [
        "",
        "first-name",
        "home name",
        "email shipping",
        "section-order",
        "webauthn",
        "username webauthn email",
        "street-address postal-code",
        "billing shipping country",
    ] {
        let source = format!(r#"<input aria-label="Field" autocomplete="{tokens}" />"#);
        assert_eq!(hints(&source), ["a11y/autocomplete"], "{tokens}");
    }
    assert_eq!(
        hints(r#"<label>"Country"<select autocomplete="country webauthn" /></label>"#),
        ["a11y/autocomplete"]
    );
    assert!(hints(r#"<textarea aria-label="Address" autocomplete={purpose} />"#).is_empty());
    assert!(hints(r#"<input type="hidden" autocomplete="off" />"#).is_empty());
}

#[test]
fn passage_languages_allow_unknown_and_dynamic_values() {
    assert!(check(r#"<p lang="pt_BR">"Olá"</p>"#)
        .warnings
        .iter()
        .any(|w| w.message.contains("3.1.2")));
    for source in [
        r#"<p lang="pt-BR">"Olá"</p>"#,
        r#"<p lang="">"Unknown language"</p>"#,
        r#"<p lang={language}>{text}</p>"#,
        r#"<p>"Inherited language"</p>"#,
    ] {
        assert!(check(source).warnings.is_empty(), "{source}");
    }
}

#[test]
fn interactive_nesting_follows_each_containers_content_model() {
    let nested = check(r#"<label>"Outer"<label>"Inner"</label></label>"#);
    assert_eq!(nested.errors.len(), 1);
    assert!(nested.errors[0]
        .to_string()
        .contains("<label> cannot be nested"));
    for source in [
        r#"<button><a href="/">"Home"</a></button>"#,
        r#"<a href="/"><span><button>"Save"</button></span></a>"#,
        r#"<a href="/"><span tabindex="-1">"Home"</span></a>"#,
        r#"<button><span tabindex="0">"Add"</span></button>"#,
        r#"<a href="/"><video controls /></a>"#,
        r#"<a href="/"><audio controls="" /></a>"#,
        r##"<a href="/"><img alt="Map" src="/map" usemap="#map" /></a>"##,
        r#"<a href="/"><input /></a>"#,
        r#"<a href="/"><input type="text" /></a>"#,
    ] {
        assert!(
            check(source)
                .errors
                .iter()
                .any(|e| e.to_string().contains("cannot appear")),
            "{source}"
        );
    }
    for source in [
        r#"<details><summary>"More"</summary><a href="/">"Home"</a></details>"#,
        r#"<label>"Country"<select><option>"USA"</option></select></label>"#,
        r#"<a href="/"><input type="HIDDEN"/>"Home"</a>"#,
        r#"<button><span tabindex={maybe_tabindex}>"Add"</span></button>"#,
        r#"<a href="/watch"><video controls={show_controls} /></a>"#,
        r#"<a href="/listen"><audio controls={show_controls} /></a>"#,
        r#"<a href="/"><img alt="Map" src="/map" usemap={maybe_map} /></a>"#,
        r#"<a href="/"><input type={kind} /></a>"#,
        r#"<button><a href={maybe_href}>"Home"</a></button>"#,
    ] {
        assert!(check(source).errors.is_empty(), "{source}");
    }
}

#[test]
fn check_required_numeric_aria_attributes_and_image_control_types() {
    for source in [
        r#"<div aria-valuemin="2" aria-valuemax="1"/>"#,
        r#"<div aria-valuenow="11" aria-valuemax="10"/>"#,
        r#"<div aria-valuenow="-1" aria-valuemin="0"/>"#,
        r#"<div aria-colindex="0"/>"#,
        r#"<div role="switch" aria-checked="mixed"/>"#,
        r#"<input type="IMAGE" src="/x" />"#,
    ] {
        assert!(!check(source).errors.is_empty(), "{source}");
    }
}

#[test]
fn zoom_limits_respect_viewport_keys_values_and_overrides() {
    for limit in [
        "width=device-width, USER-scalable = No",
        "width=device-width user-scalable=no",
        "width=device-width; maximum-scale = 1",
        "width=device-width  maximum-scale = 1.5 user-scalable = yes",
        "user-scalable=0",
        "user-scalable=false",
        "user-scalable=.5",
        "maximum-scale=1.999",
        "maximum-scale=yes",
        "maximum-scale=none",
        "maximum-scale=1.5x",
        "maximum-scale=+15e-1x",
        "maximum-scale=1, maximum-scale=",
        "user-scalable= = no",
        "maximum-scale=0",
        "maximum-scale=3, maximum-scale=1",
        "user-scalable=no, maximum-scale=3",
        "user-scalable=yes,initial-scale=0.8,maximum-scale=1.5",
    ] {
        let source = format!(r#"<meta name="ViewPort" content="{limit}" />"#);
        assert_eq!(hints(&source), ["a11y/viewport-zoom"], "{limit}");
    }
    for allowed in [
        "width=device-width, initial-scale=1",
        "maximum-scale=2.0",
        "maximum-scale=2x",
        "width=device-width, maximum-scale=",
        "user-scalable=,maximum-scale==3",
        "maximum-scale=2,maximum-scale=   ",
        "maximum-scale=+2e0",
        "maximum-scale=2e",
        "maximum-scale=device-width",
        "maximum-scale=-1",
        "maximum-scale=3,user-scalable=yes",
        "maximum-scale=1,maximum-scale=2",
        "maximum-scale=1 maximum-scale=2",
        "user-scalable=no, user-scalable=1",
        "initial-scale=.5,minimum-scale=1",
        "not-user-scalable=no,maximum-scale-extra=1",
        "user-scalable=-1",
        "user-scalable=device-height",
        "user-scalable=device-width",
    ] {
        let source = format!(r#"<meta name="viewport" content="{allowed}" />"#);
        assert!(hints(&source).is_empty(), "{allowed}");
    }
    assert!(hints(
        r#"
        <meta name="viewport" content={settings} />
        <meta name={kind} content="user-scalable=no" />
        <meta name="description" content="maximum-scale=1" />
        <template><meta name="viewport" content="user-scalable=no" /></template>
        <meta _a11y_ok name="viewport" content="user-scalable=no" />
    "#
    )
    .is_empty());
}

#[test]
fn refresh_checks_the_first_effective_timer_and_the_twenty_hour_boundary() {
    for delay in [
        "30",
        " 005.75",
        "5 ; URL='/next'",
        "2, /results",
        "3 /results",
        "72000; https://example.org/",
    ] {
        let source = format!(r#"<meta http-equiv="Refresh" content="{delay}" />"#);
        assert_eq!(hints(&source), ["a11y/timed-refresh"], "{delay}");
    }
    for allowed in [
        "0",
        "0; URL='/next'",
        ".5",
        "0.8",
        "72001",
        "9999999999999999999999999999",
        "-5",
        "+5",
        "5: /next",
        "5seconds",
        "; 30",
        "abc",
    ] {
        let source = format!(r#"<meta http-equiv="refresh" content="{allowed}" />"#);
        assert!(hints(&source).is_empty(), "{allowed}");
    }
    let timed = r#"<meta http-equiv="refresh" content="5; /next" />"#;
    // HTML validation rejects the bare attribute independently. Source
    // tools must still see the next effective directive.
    let bare = check(&format!(r#"<meta http-equiv="refresh" content />{timed}"#));
    assert_eq!(bare.errors.len(), 1);
    assert!(bare
        .warnings
        .iter()
        .any(|w| w.title == "a11y/timed-refresh"));
    for first in [
        r#"<meta http-equiv="refresh" content="0; /here" />"#,
        r#"<meta http-equiv="refresh" content="72001" />"#,
        r#"<meta http-equiv="refresh" content={delay} />"#,
        r#"<meta http-equiv={directive} content="5" />"#,
        r#"<meta _a11y_ok http-equiv="refresh" content="30" />"#,
    ] {
        assert!(hints(&format!("{first}{timed}")).is_empty(), "{first}");
    }
    for ignored in [
        r#"<meta http-equiv="refresh" content="0: /here" />"#,
        r#"<meta http-equiv="refresh" content="" />"#,
        r#"<noscript><meta http-equiv="refresh" content="0; /fallback" /></noscript>"#,
        r#"<meta name="description" content="0" />"#,
        r#"<meta http-equiv="refresh" content="-5" />"#,
        r#"<template><meta http-equiv="refresh" content="0" /></template>"#,
    ] {
        assert_eq!(
            hints(&format!("{ignored}{timed}{timed}")),
            ["a11y/timed-refresh"],
            "{ignored}"
        );
    }
}

#[test]
fn check_audio_and_motion_separately_even_when_media_is_aria_hidden() {
    assert_eq!(
        hints(r#"<audio src="/song" autoplay />"#),
        ["a11y/audio-autoplay"]
    );
    assert_eq!(
        hints(r#"<video autoplay loop aria-hidden="true" />"#),
        ["a11y/audio-autoplay", "a11y/auto-motion"]
    );
    assert_eq!(
        hints(r#"<video muted autoplay="autoplay" loop />"#),
        ["a11y/auto-motion"]
    );
    assert_eq!(
        hints(r#"<marquee>"Offers"</marquee>"#),
        ["a11y/auto-motion"]
    );
    assert!(hints(
        r#"
        <video controls loop autoplay />
        <video controls={native} autoplay loop />
        <video autoplay muted loop={repeat} />
        <video autoplay={auto} loop />
        <video _a11y_ok autoplay loop />
        <video autoplay muted />
        <audio autoplay muted={quiet} />
        <audio autoplay controls />
        <marquee hidden>"Offers"</marquee>
        <template><audio autoplay /></template>
    "#
    )
    .is_empty());
}

#[test]
fn hidden_content_can_still_make_sound_and_inert_content_can_still_move() {
    let source = r#"
        <div hidden>
            <audio autoplay controls />
            <button />
            <video muted autoplay loop />
            <meta http-equiv="refresh" content="30" />
        </div>
        <div inert>
            <button />
            <video muted controls autoplay loop />
        </div>
        <marquee inert>"News"</marquee>
    "#;
    assert_eq!(
        hints(source),
        [
            "a11y/audio-autoplay",
            "a11y/timed-refresh",
            "a11y/auto-motion",
            "a11y/auto-motion",
        ]
    );
    assert!(hints(
        r#"
        <noscript><meta http-equiv="refresh" content="0" /></noscript>
        <noscript><meta http-equiv="refresh" content="5" /></noscript>
        <meta http-equiv="refresh" content="0" />
        <meta http-equiv="refresh" content="5" />
    "#
    )
    .is_empty());
}
