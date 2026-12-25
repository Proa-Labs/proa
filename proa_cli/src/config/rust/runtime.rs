// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

//! Build only the CLI's pinned library in the user cache. The authored Rust
//! never participates in this Cargo invocation, including its dep-info.

use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
    process::Stdio,
    time::{Duration, SystemTime},
};

use anyhow::{bail, Context, Result};
use proa_build::build::CargoArtifactCollector;

use super::{exclusive_lock, fingerprint, host_build, write_changed};

const MANIFEST: &str = include_str!("../runner/Cargo.toml.in");
const LOCKFILE: &str = include_str!("../runner/Cargo.lock.in");
const LIB: &str = include_str!("../runner/lib.rs");
const MODEL: &str = include_str!("../runner/model.rs");

/// Each compiler or CLI release selects a new key, so old runtimes would
/// otherwise accumulate. Config executables stay usable after removal.
const IDLE_RUNTIME: Duration = Duration::from_secs(30 * 24 * 60 * 60);

pub(super) fn key(host: &str, rustc_version: &str) -> String {
    fingerprint(&[MANIFEST, LOCKFILE, LIB, MODEL, host, rustc_version])
}

fn cache_root() -> Option<PathBuf> {
    // Unit tests share a disposable cache under Cargo's build directory.
    #[cfg(test)]
    let home = PathBuf::from(env!("OUT_DIR"));
    #[cfg(not(test))]
    let home = std::env::var_os("PROA_HOME")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::home_dir().map(|home| home.join(".proa")))?;
    // Cargo runs from the project root, which may differ from the CLI's cwd.
    std::path::absolute(home.join("cache/config")).ok()
}

fn prepare(package: PathBuf) -> Result<PathBuf> {
    let mut dirs = fs::DirBuilder::new();
    dirs.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut dirs, 0o700);
    dirs.create(package.join("src"))?;
    let setup = exclusive_lock(&package.join(".lock"))?;
    // Record the use under the lock, so `prune` never removes a runtime that
    // a concurrent build has just selected.
    setup.set_modified(SystemTime::now())?;
    write_changed(&package.join("Cargo.toml"), MANIFEST)?;
    write_changed(&package.join("Cargo.lock"), LOCKFILE)?;
    write_changed(&package.join("src/lib.rs"), LIB)?;
    write_changed(&package.join("src/model.rs"), MODEL)?;
    Ok(package)
}

/// Remove sibling runtimes that no build has prepared for `IDLE_RUNTIME`.
/// Only key-named directories are candidates, and a locked one is skipped.
fn prune(cache: &Path, current: &str) {
    let Some(cutoff) = SystemTime::now().checked_sub(IDLE_RUNTIME) else {
        return;
    };
    let Ok(entries) = fs::read_dir(cache) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let is_key = name
            .to_str()
            .is_some_and(|name| name.len() == 64 && name.bytes().all(|b| b.is_ascii_hexdigit()));
        if !is_key || name == current {
            continue;
        }
        let dir = entry.path();
        let Ok(lock) = fs::File::open(dir.join(".lock")) else {
            continue;
        };
        let idle = lock.try_lock().is_ok()
            && lock
                .metadata()
                .and_then(|metadata| metadata.modified())
                .is_ok_and(|used| used < cutoff);
        if idle {
            let _ = fs::remove_dir_all(&dir);
        }
    }
}

pub(super) struct Runtime {
    pub rustflags: String,
    pub relink: bool,
}

pub(super) fn build(
    root: &Path,
    host: &str,
    key: &str,
    state: &Path,
    share: bool,
) -> Result<Runtime> {
    // Source replacements and path overrides may introduce project-local code.
    // Also keep working when the user has no writable home directory.
    let shared = cache_root().filter(|_| share).and_then(|cache| {
        let package = prepare(cache.join(key)).ok()?;
        prune(&cache, key);
        Some(package)
    });
    let package = shared.map_or_else(|| prepare(state.join("local-runtime")), Ok)?;

    // Cargo fingerprints the intermediate artifacts by profile and build
    // settings. Keep its unversioned final libproa_config.rlib private so
    // another project's profile cannot replace it while we link.
    let output = host_build(root, host, &package)
        .args(["--lib", "--message-format=json-render-diagnostics"])
        .arg("--target-dir")
        .arg(state.join("runtime"))
        .stderr(Stdio::inherit())
        .output()
        .context("start Cargo for the Proa config runtime")?;
    if !output.status.success() {
        bail!("could not build the Proa config runtime");
    }
    link_inputs(&output.stdout, !share)
}

fn link_inputs(messages: &[u8], has_overrides: bool) -> Result<Runtime> {
    // Use exactly the dependency paths selected by this build. In particular,
    // Cargo 1.98 and 1.100 place intermediate libraries in different layouts.
    let mut collector = CargoArtifactCollector::default();
    collector.ingest_reader(messages)?;
    // Native import libraries can live outside the reported rlib directories.
    // Preserve Cargo's search order, path kinds and spaces within each path.
    let mut rustflags: Vec<_> = collector
        .linked_paths()
        .iter()
        .map(|path| format!("-L{path}"))
        .collect();
    let artifacts = collector.finish()?;
    let relink = has_overrides && artifacts.iter().any(|artifact| !artifact.fresh);
    let mut flags = BTreeSet::new();
    for artifact in artifacts {
        for path in artifact.filenames {
            let library = path.extension().is_some_and(|ext| ext == "rlib");
            if library || artifact.target.kind.contains("proc-macro") {
                let directory = path.parent().context("missing library directory")?;
                flags.insert(format!("-Ldependency={}", directory.display()));
            }
            if library {
                // Retain the imports available before the runtime was split.
                let name = match artifact.target.name.as_str() {
                    "proa_config" => "proa",
                    name @ ("tokio" | "serde" | "serde_json") => name,
                    _ => continue,
                };
                flags.insert(format!("--extern={name}={}", path.display()));
            }
        }
    }
    rustflags.extend(flags);
    if rustflags.iter().any(|flag| flag.contains('\x1f')) {
        bail!("config runtime path contains the Cargo flag separator");
    }
    Ok(Runtime {
        rustflags: rustflags.join("\x1f"),
        relink,
    })
}

#[test]
fn config_link_preserves_native_search_paths_and_relinks_changed_overrides() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let script = serde_json::json!({
        "reason": "build-script-executed",
        "package_id": "native-dep",
        "out_dir": root,
        "linked_paths": [r"native=C:\Program Files\sdk", "native=/another/lib"],
        "linked_libs": [], "cfgs": [], "env": [],
    });
    let library = serde_json::json!({
        "reason": "compiler-artifact",
        "package_id": "native-dep",
        "manifest_path": root.join("Cargo.toml"),
        "target": {
            "name": "native_dep", "kind": ["lib"], "crate_types": ["lib"],
            "src_path": root.join("src/lib.rs"), "edition": "2024",
        },
        "profile": {}, "features": [], "filenames": [root.join("libnative_dep.rlib")],
        "executable": null, "fresh": false,
    });
    let messages =
        format!("{script}\n{library}\n{{\"reason\":\"build-finished\",\"success\":true}}\n");
    let shared = link_inputs(messages.as_bytes(), false).unwrap();
    assert!(!shared.relink);
    assert_eq!(
        shared.rustflags.split('\x1f').take(2).collect::<Vec<_>>(),
        [r"-Lnative=C:\Program Files\sdk", "-Lnative=/another/lib"]
    );
    assert!(link_inputs(messages.as_bytes(), true).unwrap().relink);
}
