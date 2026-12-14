// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

use std::process::Command;

/// Keep config compilation and idle-cache cleanup inside Cargo's test output.
pub fn cli(binary: &str) -> Command {
    let mut command = Command::new(binary);
    command.env("PROA_HOME", env!("OUT_DIR"));
    command
}
