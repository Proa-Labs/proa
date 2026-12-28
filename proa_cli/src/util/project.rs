// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

//! Project-root discovery shared by commands that operate on a Proa project.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};

use crate::config;

pub(crate) fn cargo_package_name(root: &Path) -> Option<String> {
    let source = std::fs::read_to_string(root.join("Cargo.toml")).ok()?;
    let manifest = toml::from_str::<toml::Value>(&source).ok()?;
    Some(manifest.get("package")?.get("name")?.as_str()?.to_owned())
}

pub(crate) const PROJECT_REQUIRED: &str =
    "could not find a Proa project root or proa.config.rs (pass --root)";

pub(crate) fn resolve_config_root(root: Option<PathBuf>) -> Result<PathBuf> {
    find_config_root(root)?.context(PROJECT_REQUIRED)
}

pub(crate) fn find_config_root(root: Option<PathBuf>) -> Result<Option<PathBuf>> {
    if root.is_some() {
        return Ok(root);
    }
    Ok(resolve_config_root_from(&std::env::current_dir()?))
}

fn resolve_config_root_from(current: &Path) -> Option<PathBuf> {
    // A virtual Cargo workspace owns the shared target directory even if
    // it has no src/ directory or project configuration of its own.
    current
        .ancestors()
        .find(|dir| config::project_config_path(dir).is_some() || dir.join("Cargo.toml").is_file())
        .map(Path::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_root_discovery_accepts_virtual_cargo_workspaces() {
        let temp = tempfile::tempdir().unwrap();
        std::fs::write(temp.path().join("Cargo.toml"), "[workspace]\n").unwrap();
        let nested = temp.path().join("member").join("src");
        std::fs::create_dir_all(&nested).unwrap();

        assert_eq!(
            resolve_config_root_from(&nested).unwrap(),
            temp.path().to_path_buf()
        );
    }
}
