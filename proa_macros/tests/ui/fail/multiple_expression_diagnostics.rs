// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

use proa_macros::{html, html_sync, xml_sync};

fn main() {
    let _ = html_sync! {
        <table>
            <tr>
                <td aria-colindex="0">"Total"</td>
                <td role="imaginary">"Price"</td>
            </tr>
        </table>
    };

    let _ = html! {
        <section>
            <img src="/photo.jpg" />
            <span role="widget">"Name"</span>
        </section>
    };

    let _ = xml_sync! {
        <feed>
            "a\0"
            <title>"b\0"</title>
        </feed>
    };
}
