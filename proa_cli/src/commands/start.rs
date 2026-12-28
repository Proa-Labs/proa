// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

//! Start a previously built release artifact.

use std::{
    env,
    path::{Path, PathBuf},
    process::Command,
};

use anyhow::{bail, Context, Result};
use clap::Args;
use proa_assets::{MANIFEST_FILE, OUTPUT_ENV};

use crate::{
    config, lifecycle,
    util::{find_config_root, PROJECT_REQUIRED},
};

#[derive(Debug, Args)]
pub(crate) struct StartArgs {
    /// Project root. Defaults to the nearest project.
    #[arg(long)]
    root: Option<PathBuf>,
    /// Run an executable exported with `proa build --artifact-out <PATH>`.
    /// Relative paths use the project root or, outside a project, the current directory.
    #[arg(long, value_name = "PATH")]
    bin: Option<PathBuf>,
    /// Use a separate public asset catalog. By default Proa finds the build's assets.
    #[arg(long, value_name = "DIR")]
    public_assets: Option<PathBuf>,
    #[arg(long)]
    host: Option<String>,
    #[arg(long)]
    port: Option<u16>,
}

#[derive(serde::Deserialize)]
struct CargoTargetMetadata {
    target_directory: PathBuf,
}

fn resolve_target_dir(root: &Path) -> PathBuf {
    let manifest_path = root.join("Cargo.toml");
    if manifest_path.is_file() {
        let cargo = env::var_os("CARGO")
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| "cargo".into());
        if let Ok(output) = Command::new(cargo)
            .current_dir(root)
            .args([
                "metadata",
                "--format-version=1",
                "--no-deps",
                "--manifest-path",
            ])
            .arg(&manifest_path)
            .output()
        {
            if output.status.success() {
                if let Ok(metadata) = serde_json::from_slice::<CargoTargetMetadata>(&output.stdout)
                {
                    if metadata.target_directory.is_absolute() {
                        return metadata.target_directory;
                    }
                    return root.join(metadata.target_directory);
                }
            }
        }
    }
    match env::var_os("CARGO_TARGET_DIR").filter(|value| !value.is_empty()) {
        Some(dir) => {
            let path = PathBuf::from(dir);
            if path.is_absolute() {
                path
            } else {
                root.join(path)
            }
        }
        None => root.join("target"),
    }
}

fn paths_match(left: &Path, right: &Path) -> bool {
    if left == right {
        return true;
    }
    match (left.canonicalize(), right.canonicalize()) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    }
}

pub(crate) fn run(args: StartArgs) -> Result<()> {
    let project = find_config_root(args.root)?;
    let root = std::path::absolute(project.as_deref().unwrap_or(Path::new(".")))
        .context("resolve the release project root")?;
    // A relocated export carries its own adjacent asset catalog. Do not
    // consult Cargo or unrelated build manifests when no project exists.
    let target_dir = project.map(|_| resolve_target_dir(&root));
    let recorded = target_dir
        .as_deref()
        .map(lifecycle::load_start_manifest)
        .unwrap_or_default();
    let executable = if let Some(path) = &args.bin {
        root.join(path)
    } else {
        let target_dir = target_dir.context(PROJECT_REQUIRED)?;
        let project = config::load_project_config(&root)?;
        let configured_binary = lifecycle::start_binary(&root, &project);
        let mut filename = std::ffi::OsString::from(&configured_binary);
        let suffix = std::env::consts::EXE_SUFFIX;
        if !suffix.is_empty() && !configured_binary.to_ascii_lowercase().ends_with(suffix) {
            filename.push(suffix);
        }
        let default_release = target_dir.join("release").join(filename);
        if default_release.is_file() {
            default_release
        } else if let Some(entry) = recorded.iter().rev().find(|entry| {
            entry.target_triple.is_none()
                && entry.binary == configured_binary
                && entry.executable.is_file()
        }) {
            root.join(&entry.executable)
        } else {
            default_release
        }
    };
    if !executable.is_file() {
        if let Some(path) = args.bin {
            bail!(
                "release executable not found at {}\nRun `proa build --artifact-out {}` first.",
                executable.display(),
                crate::util::quote_cli_path(&path)
            );
        }
        bail!(
            "release executable not found at {}\nRun `proa build` first.",
            executable.display()
        );
    }
    let mut command = Command::new(&executable);
    command.current_dir(&root);
    if let Some(directory) = args.public_assets {
        let directory = root.join(directory);
        if !directory.join(MANIFEST_FILE).is_file() {
            bail!(
                "public asset catalog is missing at {}; pass a directory published by proa build",
                directory.display()
            );
        }
        command.env(OUTPUT_ENV, directory);
    } else if env::var_os(OUTPUT_ENV).is_none() {
        if let Some(directory) = recorded
            .iter()
            .rev()
            .find(|entry| paths_match(&entry.executable, &executable))
            .and_then(|entry| entry.public_assets.as_deref())
        {
            if directory.join(MANIFEST_FILE).is_file() {
                command.env(OUTPUT_ENV, directory);
            }
        }
    }
    if let Some(host) = args.host {
        command.env("PROA_HOST", host);
    }
    if let Some(port) = args.port {
        command.env("PORT", port.to_string());
    }
    let label = executable.file_name().unwrap_or_default().to_string_lossy();
    eprintln!("Starting {label}…");
    let status = command
        .status()
        .with_context(|| format!("start {}", executable.display()))?;
    if !status.success() {
        bail!("release application exited with {status}");
    }
    Ok(())
}
