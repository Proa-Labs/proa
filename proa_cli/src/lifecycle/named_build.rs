// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

//! Named builds use the same executable and sibling bundle as --artifact-out.

use std::{
    env, fmt, fs,
    path::{Path, PathBuf},
    str::FromStr,
};

use crate::util::{quote_cli_path, resolve_config_root};

#[derive(Clone, Debug)]
pub(crate) struct BuildName(String);

impl FromStr for BuildName {
    type Err = &'static str;

    fn from_str(name: &str) -> Result<Self, Self::Err> {
        // One shell-safe filename, distinct from every sibling <name>.assets.
        let mut bytes = name.bytes();
        if !bytes.next().is_some_and(|c| c.is_ascii_alphanumeric())
            || !bytes.all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
        {
            return Err(
                "start with a letter or digit and use only ASCII letters, digits, '-' and '_'",
            );
        }
        Ok(Self(name.to_owned()))
    }
}

impl fmt::Display for BuildName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl BuildName {
    pub(crate) fn executable(&self, target_dir: &Path) -> PathBuf {
        target_dir
            .join("proa-builds")
            .join(format!("{self}{}", env::consts::EXE_SUFFIX))
    }

    pub(super) fn print_summary(&self, root: &Path, executable: &Path, assets: Option<&Path>) {
        let cwd = env::current_dir().ok();
        let cwd = cwd.as_deref();
        println!("\n✓ Built {self}");
        println!("  Executable     {}", short_path(executable, cwd).display());
        if let Some(assets) = assets {
            println!("  Public assets  {}", short_path(assets, cwd).display());
        }
        // Start searches ancestors too. A build from target/release still needs
        // only the name, while an explicit root outside the project must travel
        // with the printed command.
        let inferred = resolve_config_root(None)
            .ok()
            .and_then(|dir| fs::canonicalize(dir).ok());
        if inferred.as_deref() == Some(root) {
            println!("  Run            proa start {self}");
        } else {
            println!(
                "  Run            proa start {self} --root={}",
                quote_cli_path(short_path(root, cwd))
            );
        }
    }
}

fn short_path<'a>(path: &'a Path, cwd: Option<&Path>) -> &'a Path {
    cwd.and_then(|dir| path.strip_prefix(dir).ok())
        .unwrap_or(path)
}
