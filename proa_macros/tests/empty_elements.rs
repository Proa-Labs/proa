// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

use proa_core::render_to_string;
use proa_macros::{html_sync, xml_sync};

// Real dialog markup. An unclosed overlay makes the entire dialog a
// descendant of aria-hidden, including the controls that dismiss it.
#[test]
fn empty_overlay_is_a_sibling_for_both_consolidation_paths() {
    let class = "overlay";
    let output = render_to_string(html_sync! {
        <div aria-hidden="true" />
        <div class={class} aria-hidden="true" />
        <div role="alertdialog" aria-label="Confirm">
            <button>"Cancel"</button>
        </div>
    });
    assert_eq!(
        output,
        concat!(
            r#"<div aria-hidden="true"></div>"#,
            r#"<div class="overlay" aria-hidden="true"></div>"#,
            r#"<div role="alertdialog" aria-label="Confirm"><button>Cancel</button></div>"#,
        )
    );
}

#[test]
fn void_html_svg_xml_and_empty_html_have_distinct_endings() {
    let src = "/avatar";
    let output = render_to_string(html_sync! {
        <br />
        <img src={src} alt="" />
        <my-chip />
        <textarea aria-label="Note" />
        <svg>
            <path d="M0 0" />
            <circle r="1" />
        </svg>
        <span>"After"</span>
    });
    assert_eq!(
        output,
        concat!(
            r#"<br><img src="/avatar" alt=""><my-chip></my-chip>"#,
            r#"<textarea aria-label="Note"></textarea>"#,
            r#"<svg><path d="M0 0"/><circle r="1"/></svg><span>After</span>"#,
        )
    );
    let xml = render_to_string(xml_sync! {
        <root>
            <div />
            <img src={src} />
            <br></br>
        </root>
    });
    assert_eq!(xml, r#"<root><div/><img src="/avatar"/><br></br></root>"#);
}

#[test]
fn html_tag_normalization_and_xml_case_preservation_do_not_change_shape() {
    assert_eq!(
        render_to_string(html_sync! { <BR /><hr /><img src="/i" alt="" /> }),
        r#"<br><hr><img src="/i" alt="">"#
    );
    let output = render_to_string(html_sync! {
        <svg>
            <animatemotion dur="1s">
                <mpath href="#curve" />
            </animatemotion>
        </svg>
    });
    assert_eq!(
        output,
        r##"<svg><animatemotion dur="1s"><mpath href="#curve"></mpath></animatemotion></svg>"##
    );
    assert_eq!(render_to_string(xml_sync! { <Empty /> }), "<Empty/>");
}

#[test]
fn validation_marker_stays_out_of_both_html_paths() {
    let class = "copy";
    let output = render_to_string(html_sync! {
        <button _a11y_ok />
        <button _a11y_ok class={class} />
    });
    assert_eq!(output, r#"<button></button><button class="copy"></button>"#);
}
