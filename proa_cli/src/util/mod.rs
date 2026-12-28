// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

//! Small helpers shared across the command layer.

use std::path::Path;

mod executable;
mod project;

pub(crate) use executable::{current_executable, external_path};
pub(crate) use project::{
    cargo_package_name, find_config_root, resolve_config_root, PROJECT_REQUIRED,
};

pub(crate) fn quote_cli_path(path: &Path) -> String {
    let text = path.to_string_lossy();
    let is_plain = !text.is_empty()
        && text.bytes().all(|byte| {
            byte.is_ascii_alphanumeric() || matches!(byte, b'/' | b'.' | b'_' | b'-' | b':')
        });
    if is_plain {
        return text.into_owned();
    }
    #[cfg(windows)]
    {
        format!("\"{}\"", text.replace('"', "\\\""))
    }
    #[cfg(not(windows))]
    {
        format!("'{}'", text.replace('\'', "'\\''"))
    }
}
