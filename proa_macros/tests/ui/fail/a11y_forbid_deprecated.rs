// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

#![forbid(deprecated)]

use proa_macros::html_sync;

fn main() {
    let _ = html_sync! {
        <button></button>
    };
}
