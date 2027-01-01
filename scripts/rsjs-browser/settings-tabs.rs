// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

mod fixture;
pub mod settings_console;

use proa_core::{WebContext, WebRenderSync};
use settings_console::{AUDIT_EVENTS, SettingsPanel};

fn main() {
    let mut cx = WebContext::new();
    SettingsPanel {
        audit_events: AUDIT_EVENTS,
    }
    .render(&mut cx)
    .unwrap();
    fixture::write(cx);
}
