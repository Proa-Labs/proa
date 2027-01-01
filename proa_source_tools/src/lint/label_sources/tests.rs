// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

use super::super::{lint_file, Diagnostic, Path, Severity};

const LABEL: &str = "a11y/empty-label-reference";
const OBJECT: &str = "a11y/object-name";

fn hints(markup: &str) -> Vec<Diagnostic> {
    let source = format!("fn example() {{ html_sync! {{ {markup} }}; }}");
    lint_file(Path::new("test.rs"), &source)
        .into_iter()
        .filter(|d| matches!(d.code, LABEL | OBJECT))
        .collect()
}

#[test]
fn conflicting_image_signals_are_for_review_not_a_blanket_prohibition() {
    let body = r#"<img alt="" aria-label="Logo" />
        <IMG ALT="" ARIA-LABELLEDBY="name" /><span hidden id="name">"Logo"</span>
        <img alt="" /><img alt="Logo" aria-label="Logo" />
        <img alt="" aria-label={label} />
        <img alt="" aria-hidden="true" aria-label="Logo" />
        <img alt="" role="img" aria-label="Logo" />
        <img alt={alt} aria-label="Logo" />
        <img alt="" aria-labelledby="blank" /><span id="blank"></span>
        <img alt="" aria-label=" " />
        <img alt="" aria-labelledby="maybe"/><span id="maybe">{label}</span>
        <img alt="" aria-labelledby="mixed"/><span id="mixed">"First"</span><span id="mixed"></span>
        <img alt="" aria-labelledby="other"/>
        <img alt="" aria-labelledby="named"/><span id="named" aria-label={text}></span>
        <img alt="" _a11y_ok aria-label="Logo" />
        <img alt="" title="Divider" aria-labelledby="name"/>
        <img alt="" aria-label={fallback} aria-labelledby="name"/>
        <img alt="" title="Fallback" aria-labelledby="blank"/>"#;
    for name in ["html", "html_sync", "xml", "xml_sync"] {
        let source = format!("fn example() {{ {name}! {{ {body} }}; }}");
        let findings = lint_file(Path::new("test.rs"), &source);
        let lines: Vec<_> = findings
            .iter()
            .filter(|d| d.code == "a11y/decorative-image-name")
            .map(|d| (d.line, d.severity))
            .collect();
        if name.starts_with("html") {
            assert_eq!(
                lines,
                [1, 2, 15, 16].map(|line| (line, Severity::Info)),
                "{name}"
            );
            assert_eq!(
                findings
                    .iter()
                    .filter(|d| d.code == LABEL && d.line == 8)
                    .count(),
                1
            );
        } else {
            assert!(lines.is_empty());
        }
    }
}

#[test]
fn label_sources_use_the_winning_visibility_and_preserve_hidden_reference_text() {
    let source = r#"
        <span id="blank"></span>
        <span id="text" style="display:none">"Announcement"</span>
        <button style="display:none; display:flex" aria-labelledby="blank"><svg><PATH /></svg></button>
        <object data="clip.mp4" style="font-family:';display:none;'; display:block"></object>
        <div style="visibility:hidden">
            <button aria-labelledby="blank"/>
            <button style="visibility:visible" aria-labelledby="blank"/>
        </div>
        <div style="display:none"><button style="display:block" aria-labelledby="blank"/></div>
        <button style="display:none !important;display:block" aria-labelledby="blank"/>
        <button aria-labelledby="text"/>
    "#;
    let lines: Vec<_> = hints(source).iter().map(|d| (d.line, d.code)).collect();
    assert_eq!(lines, [(4, LABEL), (5, OBJECT), (8, LABEL)]);
}

#[test]
fn empty_id_references_point_to_the_attribute_in_html_only() {
    let body = r#"<select aria-labelledby="country"><option>"UK"</option></select><span hidden id="country">" "</span>"#;
    for name in ["html", "html_sync", "xml", "xml_sync"] {
        let source = format!("fn example() {{ {name}! {{ {body} }}; }}");
        let found: Vec<_> = lint_file(Path::new("test.rs"), &source)
            .into_iter()
            .filter(|d| d.code == LABEL)
            .collect();
        if name.starts_with("xml") {
            assert!(found.is_empty());
            continue;
        }
        assert_eq!(found.len(), 1, "{name}");
        assert_eq!(found[0].severity, Severity::Info);
        assert_eq!(found[0].column, source.find("\"country\"").unwrap() + 1);
    }
}

#[test]
fn an_icon_may_supply_a_name_when_the_reference_is_empty() {
    let icon = |attrs: &str| {
        hints(&format!(
            r#"<span id="name"></span><button aria-labelledby="name"><img src="/search.svg" {attrs} /></button>"#
        ))
    };
    for attrs in [r#"alt="""#, r#"alt="Search" role="none""#] {
        let found = icon(attrs);
        assert_eq!(found.len(), 1, "{attrs}");
        assert_eq!(found[0].code, LABEL);
    }
    for attrs in [
        r#"alt="Search""#,
        r#"alt={label}"#,
        r#"alt="" title="Search""#,
        r#"alt="" aria-label="Search""#,
        r#"alt="" aria-labelledby="outside""#,
        r#"alt="" aria-label={label}"#,
        r#"alt="Search" role="none" tabindex="-1""#,
    ] {
        assert!(icon(attrs).is_empty(), "{attrs}");
    }
}

#[test]
fn distinguish_a_wrapped_icon_from_a_label_source() {
    let icon = r#"<span id="x"></span><button aria-labelledby="x"><span class="icon"><img src="/search.svg" alt="" /></span></button>"#;
    let found = hints(icon);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].code, LABEL);
    for markup in [
        icon.replace(r#"alt="""#, r#"alt="Search""#),
        icon.replace(r#"class="icon""#, r#"title="Search""#),
        icon.replace("<img", r#"{name}<img"#),
        icon.replace("<img", r#"<span>"Search"</span><img"#),
        // A directly referenced hidden node can still supply text.
        r#"<span id="x" hidden><span aria-hidden="true">"Search"</span></span><button aria-labelledby="x" />"#.to_owned(),
    ] {
        assert!(hints(&markup).is_empty(), "{markup}");
    }
}

#[test]
fn a_combobox_needs_a_label_distinct_from_its_current_value() {
    let menu = r#"<span id="name"></span><button type="button" role="combobox" aria-labelledby="name" aria-controls="fruits" aria-expanded="false">"Apple"</button>"#;
    for markup in [
        menu.to_owned(),
        menu.replace("combobox", "COMBOBOX button"),
        menu.replace("combobox", "future-role combobox"),
        menu.replace("<button", "<div")
            .replace("</button>", "</div>"),
        menu.replace("<button", "<span")
            .replace("</button>", "</span>"),
    ] {
        let found = hints(&markup);
        assert_eq!(found.len(), 1, "{markup}");
        assert_eq!(found[0].code, LABEL);
    }
    for markup in [
        menu.replace("></span>", r#">"Fruit"</span>"#),
        menu.replace("<button", r#"<label for="fruit">"Fruit"</label><button id="fruit""#),
        menu.replace("combobox", "button combobox"),
        menu.replace(r#"role="combobox""#, ""),
        menu.replace(r#"role="combobox""#, "role={role}"),
        menu.replace(r#"aria-labelledby="name""#, r#"aria-labelledby="name" aria-label="Fruit""#),
        menu.replace(r#"aria-labelledby="name""#, r#"aria-labelledby="name external""#),
        r#"<span id="name"></span><input type="button" value="Apple" role="combobox" aria-labelledby="name" aria-controls="fruits" aria-expanded="false" />"#.to_owned(),
    ] {
        assert!(hints(&markup).is_empty(), "{markup}");
    }
}

#[test]
fn defer_to_the_final_tree_if_any_label_might_supply_text() {
    for source in [
        r#"<div hidden id="x">"Title"</div><input aria-labelledby="x" />"#,
        r#"<span id="x"></span><span id="y">"City"</span><input aria-labelledby="x y" />"#,
        r#"<span id="x"></span><input aria-labelledby="x external" />"#,
        r#"<span id="x">{city}</span><input aria-labelledby="x" />"#,
        r#"<span id="x"></span><input aria-labelledby={id} />"#,
        r#"<span id="x"></span><input aria-labelledby="X" />"#,
        r#"<span id="x"></span><span id="x"></span><input aria-labelledby="x" />"#,
        r#"<input value="Paris" id="x"/><button aria-labelledby="x" />"#,
        r#"<span id="x"><img src="pic" alt="Home"/></span><input aria-labelledby="x" />"#,
        r#"<template><span id="x"></span></template><input aria-labelledby="x" />"#,
        r#"<span id="x"></span><input aria-labelledby="x" _a11y_ok />"#,
        r#"<span id="x"></span><button aria-labelledby="x" aria-label="Save" />"#,
        r#"<span id="x"></span><div inert><input aria-labelledby="x" /></div>"#,
        r#"<span id="x"></span><input type="hidden" aria-labelledby="x" />"#,
        r#"<span id="x"></span><span aria-labelledby="x"></span>"#,
        r#"<span id="x"></span><button aria-labelledby="x">"Save"</button>"#,
        r#"<span id="x"></span><button aria-labelledby="x"><svg><title>"Home"</title></svg></button>"#,
        r#"<span id="x"></span><button aria-labelledby="x"><svg aria-label="Find"></svg></button>"#,
        r#"<span id="x"></span><button aria-labelledby="x"><svg><path aria-label={description} /></svg></button>"#,
        r#"<span id="x"></span><button aria-labelledby="x"><svg><title>"City"</title><path d="M0 0" /></svg></button>"#,
        r#"<span id="x"></span><button aria-labelledby="x"><svg>{icon}</svg></button>"#,
        r#"<span id="x"></span><button aria-labelledby="x"><svg><text>"Town"</text></svg></button>"#,
        r#"<label><span id="x"></span><span>{text}</span><input aria-labelledby="x" /></label>"#,
        r#"<span id="x"></span><a href="/" aria-labelledby="x">"Home"</a>"#,
        r#"<span id="x"></span><h1 aria-labelledby="x">"Routes"</h1>"#,
        r#"<span id="x"></span><h1 aria-labelledby="x">{title}</h1>"#,
        r#"<span id="x"></span><input id="c" aria-labelledby="x" /><label for="c">"City"</label>"#,
        r#"<span id="x"></span><label>"Name"<input aria-labelledby="x" /></label>"#,
        r#"<span id="x"></span><input type="submit" value="Save" aria-labelledby="x" />"#,
        r#"<span id="x"></span><input type="reset" aria-labelledby="x" />"#,
        r#"<span id="x"></span><input type="button" value={name} aria-labelledby="x" />"#,
        r#"<span id="x"></span><input type="image" alt="Save" aria-labelledby="x" />"#,
    ] {
        assert!(hints(source).is_empty(), "{source}");
    }
}

#[test]
fn report_once_when_every_local_text_label_is_empty() {
    for source in [
        r#"<div id="x"></div><input aria-labelledby="x" />"#,
        r#"<label id="city-label" for="city"></label><input id="city" aria-labelledby="city-label" />"#,
        r#"<span id="x"></span><label><input aria-labelledby="x" /></label>"#,
        r#"<label><span id="x"></span><input aria-labelledby="x" /></label>"#,
        r#"<span id="y"></span><button aria-labelledby="y"><svg></svg></button>"#,
        r#"<span id="x"></span><button aria-labelledby="x"><svg><path d="M0 0" /></svg></button>"#,
        r#"<span id="x"></span><button aria-labelledby="x"><svg><circle r="1"/><rect width="4"/></svg></button>"#,
        // Placeholder text can disappear. It does not repair the empty reference.
        r#"<span id="x"></span><input placeholder="City" aria-labelledby="x" />"#,
        r#"<span id="x"></span><h1 aria-labelledby="x"><span aria-hidden="true">"Routes"</span></h1>"#,
        r#"<div id="x"></div><select aria-labelledby="x" id="d"><option>"UK"</option></select>"#,
        r#"<><label id="x">" "</label><span id="y" hidden /></><h1 aria_labelledby="x y"></h1>"#,
        r#"<span id="x"></span><object aria-labelledby="x" data="voice.mp3"></object>"#,
        r#"<a href="/"><img src="logo" alt="" aria-labelledby="x" /></a><span id="x"></span>"#,
    ] {
        let found = hints(source);
        assert_eq!(found.len(), 1, "{source}");
        assert_eq!(found[0].code, LABEL);
    }
}

#[test]
fn a_wrapper_around_the_control_cannot_supply_its_own_label() {
    for label in [
        r#"<label><span><input aria-labelledby="x"/></span></label>"#,
        r#"<label><span><strong>""</strong><em><select aria-labelledby="x"><option>"BE"</option></select></em></span></label>"#,
        r#"<label for="here"><span><input id="here" aria-labelledby="x"/></span></label>"#,
        r#"<label><span aria-hidden="true">"Name"</span><input aria-labelledby="x"/></label>"#,
        r#"<label><img alt="" src="/divider.svg"/><input aria-labelledby="x"/></label>"#,
        r#"<label><img alt="City" src="/city.svg" role="none"/><input aria-labelledby="x"/></label>"#,
        r#"<label for="city"><img alt="City" src="/city.svg" role="presentation"/></label><input id="city" aria-labelledby="x"/>"#,
    ] {
        let found = hints(&format!(r#"<span id="x"/>{label}"#));
        assert_eq!(found.len(), 1, "{label}");
        assert_eq!(found[0].code, LABEL);
    }
}

#[test]
fn only_the_associated_control_gets_a_label() {
    for label in [
        r#"<label for="other">"Name"<input aria-labelledby="x"/></label><input id="other"/>"#,
        r#"<label>"Name"<input/><input aria-labelledby="x"/></label>"#,
        r#"<label>"Name"<><em><output/></em></><input aria-labelledby="x"/></label>"#,
        r#"<label>"Name"<span hidden><input/></span><input aria-labelledby="x"/></label>"#,
        r#"<label>"Name"<input _a11y_ok/><input aria-labelledby="x"/></label>"#,
        r#"<label>"Name"<input aria-labelledby="x"/><input aria-labelledby="x"/></label>"#,
    ] {
        let found = hints(&format!(r#"<span id="x"/>{label}"#));
        assert_eq!(found.len(), 1, "{label}");
        assert_eq!(found[0].code, LABEL);
    }
    for label in [
        r#"<label for="field">"Name"<input id="field" aria-labelledby="x"/></label>"#,
        r#"<label><span><input aria-labelledby="x"/></span><span><b>"Name"</b></span></label>"#,
        r#"<label><span>{caption}</span><input aria-labelledby="x"/></label>"#,
        r#"<label><img alt="Name" src="/name.svg"/><input aria-labelledby="x"/></label>"#,
        r#"<label>"Name"<input type="hidden"/><input aria-labelledby="x"/></label>"#,
        r#"<label>"Name"<template><input/></template><input aria-labelledby="x"/></label>"#,
        r#"<label>"City"<noscript><input/></noscript><input aria-labelledby="x"/></label>"#,
        r#"<label for={target}>"Name"<input id="f" aria-labelledby="x"/></label>"#,
        // Native HTML validation already rejects nested labels. Do not
        // guess which label names the field in this malformed subtree.
        r#"<label>"City"<label><input aria-labelledby="x"/></label></label>"#,
    ] {
        assert!(
            hints(&format!(r#"<span id="x"/>{label}"#)).is_empty(),
            "{label}"
        );
    }
}

#[test]
fn only_review_likely_media_objects() {
    for source in [
        r#"<object data="/voice.mp3"></object>"#,
        r#"<object data="/media//voice.mp3"></object>"#,
        r#"<div style={theme}><object data="track.ogg"></object></div>"#,
        r#"<object data="/film.MP4?download=1" title=""></object>"#,
        r#"<object data="map.svg#layer"><p>"Map fallback"</p></object>"#,
        r#"<object type="image/png" data="/media"></object>"#,
        r#"<OBJECT TYPE="Audio/Ogg; codecs=opus" DATA="/clip"></OBJECT>"#,
        r#"<object data="cover.webp" aria-label=" "></object>"#,
        r#"<object data="cover.webp" alt="Red cover"></object>"#,
    ] {
        let found = hints(source);
        assert_eq!(found.len(), 1, "{source}");
        assert_eq!(found[0].code, OBJECT);
        assert_eq!(found[0].severity, Severity::Info);
        let offset = source.to_ascii_lowercase().find("<object").unwrap();
        assert_eq!(
            found[0].column,
            "fn example() { html_sync! { <".len() + offset + 1
        );
    }
    for source in [
        r#"<object data="/voice.mp3" aria-label="Broadcast"></object>"#,
        r#"<object data="movie.webm" title={name}></object>"#,
        r#"<object data="https://site.mp3"></object>"#,
        r#"<object data="//site.svg"></object>"#,
        r#"<object data="movie.webm" aria-labelledby="outside"></object>"#,
        r#"<object data={url}></object>"#,
        r#"<object data="movie.webm" type={mime}></object>"#,
        r#"<object data="movie.webm" type="text/html"></object>"#,
        r#"<object type="audio/ogg"></object>"#,
        r#"<object data="manual.pdf#page=3.jpg"></object>"#,
        r#"<object data="manual.pdf?file=1.mp3"></object>"#,
        r#"<object data="x.png" role="presentation"></object>"#,
        r#"<object data="x.png" _a11y_ok></object>"#,
        r#"<object data="x.png" style="display: none;"></object>"#,
        r#"<div style="VISIBILITY: Hidden !important"><object data="x.png"></object></div>"#,
        r#"<object data="x.png" style={style}></object>"#,
        r#"<div aria-hidden="true"><object data="x.png"></object></div>"#,
        r#"<template><object data="x.png"></object></template>"#,
    ] {
        assert!(hints(source).is_empty(), "{source}");
    }
}
