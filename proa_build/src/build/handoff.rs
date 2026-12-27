// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

//! One linked invocation's handoff of Cargo libraries between its two rustc
//! wrappers. Never search another target, write through a Cargo hard link, or
//! treat a previous invocation as proof. A miss always runs the final compiler.

use super::*;
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;
use tempfile::TempDir;

pub(crate) const DIRECTORY: &str = "PROA_RSJS_LIBRARY_HANDOFF_DIR";
const PREFIX: &str = ".library-handoff-";
const LEASE: &str = ".proa-handoff-v1";

pub(crate) struct Exchange {
    // Drop the directory while the lease is still held.
    dir: TempDir,
    _lease: File,
}

impl Exchange {
    pub(crate) fn path(&self) -> &Path {
        self.dir.path()
    }
}

pub(crate) fn begin(final_root: &Path) -> Option<Exchange> {
    if !cfg!(any(target_os = "macos", target_os = "linux")) || !relocatable(final_root) {
        return None;
    }
    prune_abandoned(final_root);
    // Created under the already validated final root, so neither the files nor
    // their changing names contribute to the package source closure.
    let mut builder = tempfile::Builder::new();
    builder.prefix(PREFIX);
    #[cfg(unix)]
    builder.permissions(fs::Permissions::from_mode(0o700));
    let dir = builder.tempdir_in(final_root).ok()?;
    let mut lease = File::create_new(dir.path().join(LEASE)).ok()?;
    lease.try_lock().ok()?;
    // Only a locked, initialized directory is eligible for later cleanup.
    lease.write_all(LEASE.as_bytes()).ok()?;
    Some(Exchange { dir, _lease: lease })
}

// A killed build cannot drop its TempDir. Never remove a live exchange or
// assume a directory belongs to us just because its name has our prefix.
fn prune_abandoned(root: &Path) {
    let Ok(entries) = fs::read_dir(root) else {
        return;
    };
    for entry in entries.flatten() {
        if !entry
            .file_name()
            .as_encoded_bytes()
            .starts_with(PREFIX.as_bytes())
            || !entry.file_type().is_ok_and(|kind| kind.is_dir())
        {
            continue;
        }
        let marker = entry.path().join(LEASE);
        if !fs::symlink_metadata(&marker)
            .is_ok_and(|m| m.is_file() && m.len() == LEASE.len() as u64)
        {
            continue;
        }
        let Ok(mut lease) = OpenOptions::new().read(true).write(true).open(marker) else {
            continue;
        };
        let mut tag = [0; LEASE.len()];
        if lease.try_lock().is_ok() && lease.read_exact(&mut tag).is_ok() && tag == LEASE.as_bytes()
        {
            let _ = fs::remove_dir_all(entry.path());
        }
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Receipt {
    invocation: String,
    out: PathBuf,
    hashes: [String; 3],
}

pub(super) struct Library {
    directory: PathBuf,
    package: PathBuf,
    files: [PathBuf; 3],
    invocation: String,
}

/// Only plain host libraries with matching native codegen can use Cargo's
/// unmodified settings in both passes. Keep all path packages,
/// build scripts, compiler plugins, custom output modes and native code on the
/// original path. The exact Cargo flags (including metadata and feature flags)
/// are compared again at consumption.
impl Library {
    pub(super) fn candidate(
        input: &NormalizedRustcInvocation,
        args: &[OsString],
        dep_info: &Path,
        target: &Path,
        rustc: &OsStr,
    ) -> Option<Self> {
        let directory = PathBuf::from(env::var_os(DIRECTORY)?);
        let package = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR")?);
        let registry = env::var_os("CARGO_HOME")
            .map(PathBuf::from)
            .or_else(|| env::home_dir().map(|home| home.join(".cargo")))?
            .join("registry/src");
        if !cfg!(any(target_os = "macos", target_os = "linux"))
            || !directory.is_absolute()
            || !package.parent()?.parent()?.ends_with("registry/src")
            || !relocatable(dep_info.parent()?)
            || input.crate_name.contains("rsjs")
            || !input
                .dependency_paths
                .values()
                .all(|path| marker(&directory, path).is_some_and(|stamp| stamp.is_file()))
            || env::var_os("CARGO_PRIMARY_PACKAGE").is_some()
            || input.crate_types.len() != 1
            || !input.crate_types.contains("lib")
            || input.target.is_some()
            || !input.native_libraries.is_empty()
            || !input.unstable_options.is_empty()
            || !dep_info.starts_with(target)
            || !args.iter().any(|a| a == "--emit=dep-info,metadata,link")
            || descriptor_has_explicit_output(args).ok()?
        {
            return None;
        }
        // Cargo may preserve a symlinked home in its manifest paths, while
        // the source paths recorded from rustc dep-info are canonical.
        let package = fs::canonicalize(package).ok()?;
        if package.parent()?.parent()? != fs::canonicalize(registry).ok()? {
            return None;
        }
        let extra = input.cargo_extra_filename().ok()??;
        let stem = format!("lib{}{extra}", input.crate_name);
        let files = [
            dep_info.to_owned(),
            dep_info.with_file_name(format!("{stem}.rmeta")),
            dep_info.with_file_name(format!("{stem}.rlib")),
        ];
        let invocation = compile_key(args, input, target, &package, rustc)?;
        Some(Self {
            directory,
            package,
            files,
            invocation,
        })
    }

    // Cargo pipelines a dependent as soon as it sees the metadata artifact.
    // Mark the descriptor output before dispatch so a child can only use
    // ordinary codegen if the whole graph excludes plugins and path crates.
    // In the *separate* final target, mark only after a verified restore.
    pub(super) fn mark_outputs(&self) -> Option<()> {
        fs::write(marker(&self.directory, &self.files[1])?, []).ok()
    }

    fn slot(&self, id: DescriptorCargoUnitId) -> PathBuf {
        self.directory.join(id.to_string())
    }

    // Publish only after rustc has supplied its complete input set. The
    // descriptor target lease may end before the final wrapper starts, so take
    // private copies, never a path back to mutable compiler outputs.
    pub(super) fn publish(
        &self,
        id: DescriptorCargoUnitId,
        sidecar: &DescriptorUnitSidecar,
    ) -> Option<()> {
        let dir = self.slot(id);
        let out = self.files[0].parent()?.to_owned();
        if sidecar.source_dependencies.is_empty() || !sidecar.out_dir_dependencies.is_empty() {
            return None;
        }
        if !sidecar.source_dependencies.iter().all(|source| {
            source.absolute_path.starts_with(&self.package)
                && independent_source(&source.absolute_path)
        }) {
            return None;
        }
        fs::create_dir(&dir).ok()?;
        let mut hashes: [String; 3] = Default::default();
        for (i, file) in self.files.iter().enumerate() {
            let copy = dir.join(i.to_string());
            if !fs::symlink_metadata(file).ok()?.is_file() {
                return None;
            }
            let bytes = fs::read(file).ok()?;
            if i == 0 {
                check_environment(&bytes, &sidecar.environment_dependencies)?;
            }
            hashes[i] = artifact_digest(&bytes);
            fs::write(copy, bytes).ok()?;
        }
        // The rlib being transferred must be the very carrier that was
        // hashed for the descriptor sidecar, including on pipelined builds.
        if hashes[2] != sidecar.descriptor_object_hash {
            return None;
        }
        let record = Receipt {
            invocation: self.invocation.clone(),
            out,
            hashes,
        };
        fs::write(dir.join("receipt"), serde_json::to_vec(&record).ok()?).ok()?;
        Some(())
    }

    pub(super) fn restore(
        &self,
        mapped: &LoadedFinalUnit,
        input: &NormalizedRustcInvocation,
        rustc: &OsStr,
    ) -> Option<()> {
        let id = mapped.cargo_unit_id;
        let dir = self.slot(id);
        let receipt: Receipt = serde_json::from_slice(&fs::read(dir.join("receipt")).ok()?).ok()?;
        if receipt.invocation != self.invocation {
            return None;
        }
        // The final unit map deliberately uses a weaker join coordinate.
        // Recreate the descriptor's *full* identity before reusing bytes.
        let mut current = input.clone();
        current.rustc_identity_hash =
            hash_bytes(FILE_HASH_DOMAIN, &query_rustc_identity(rustc).ok()?);
        if current.unit_id_with_codegen(true) != id {
            return None;
        }
        self.install(&dir, &receipt, &mapped.environment_dependencies)?;
        self.mark_outputs()?;
        for (emit, file) in ["dep-info", "metadata", "link"]
            .into_iter()
            .zip(&self.files)
        {
            eprintln!(
                "{}",
                serde_json::json!({"$message_type":"artifact","artifact":file,"emit":emit})
            );
        }
        Some(())
    }

    fn install(
        &self,
        dir: &Path,
        receipt: &Receipt,
        environment: &[DescriptorEnvironmentDependency],
    ) -> Option<()> {
        let out = self.files[0].parent()?;
        // Match rustc's output permissions, letting the kernel apply the
        // process umask without ever changing it for other threads.
        let mut builder = tempfile::Builder::new();
        builder.prefix(".proa-restore-");
        #[cfg(unix)]
        builder.permissions(fs::Permissions::from_mode(0o666));
        let mut staged = Vec::new();
        for (index, expected) in receipt.hashes.iter().enumerate() {
            let source = dir.join(index.to_string());
            if !fs::symlink_metadata(&source).ok()?.is_file() {
                return None;
            }
            let mut bytes = fs::read(source).ok()?;
            if artifact_digest(&bytes) != *expected {
                return None;
            }
            if index == 0 {
                check_environment(&bytes, environment)?;
                bytes = relocate_dep_info(&bytes, &receipt.out, out, &self.files)?;
            }
            let mut temp = builder.tempfile_in(out).ok()?;
            temp.write_all(&bytes).ok()?;
            staged.push(temp);
        }
        // Only replace output entries, never truncate in place. Cargo may
        // have hard-linked a previous build's files to another location.
        for (temp, file) in staged.into_iter().zip(&self.files) {
            temp.persist(file).ok()?;
        }
        Some(())
    }
}

// The final wrapper already compared the mapped hashes with its current
// environment. Bind the exact transferred dep-info to those same hashes.
// Check the raw names first: normalizing strips phase-owned reads and
// deliberately treats different OUT_DIR roots as equivalent coordinates.
fn check_environment(bytes: &[u8], expected: &[DescriptorEnvironmentDependency]) -> Option<()> {
    let reads = parse_rustc_dep_info(bytes).ok()?.environment;
    if reads.iter().any(|read| {
        read.name == "OUT_DIR"
            || wrapper_control_environment(&read.name)
            || read.name.starts_with("RSJS_")
            || read.name.starts_with("PROA_RSJS_")
    }) {
        return None;
    }
    let observed = normalize_environment_dependencies(reads, None, None, &BTreeMap::new()).ok()?;
    (observed == expected).then_some(())
}

fn artifact_digest(bytes: &[u8]) -> String {
    let mut hash = Sha256::new();
    hash.update(DESCRIPTOR_OBJECT_HASH_DOMAIN);
    hash.update(bytes);
    hex_digest(&hash.finalize().into())
}

// Both .rmeta and .rlib name the same Cargo unit. Use the absolute path
// (including its target root) so descriptor marks never authorize final use.
fn marker(dir: &Path, path: &Path) -> Option<PathBuf> {
    let path = path.with_extension("");
    Some(dir.join(format!(
        "lib-{}",
        exact_sha256_hex(path.to_str()?.as_bytes())
    )))
}

// Check every source rustc actually read, including included files and
// exported macro definitions. A false positive (even a comment) costs only
// a compile. Proc macros are excluded from the whole graph by the markers,
// and rustc's raw dep-info separately identifies env! and option_env! reads.
fn independent_source(path: &Path) -> bool {
    fs::read_to_string(path)
        .is_ok_and(|source| !source.contains("rsjs") && !source.contains("RSJS"))
}

// rustc writes the output prefix literally, even when it contains spaces.
// Restrict ambiguous separators before opting into ordinary codegen.
fn relocatable(path: &Path) -> bool {
    path.to_str()
        .is_some_and(|s| !s.contains(['\t', '\r', '\n', '\\', ':']))
}

fn relocate_dep_info(
    bytes: &[u8],
    old: &Path,
    new: &Path,
    files: &[PathBuf; 3],
) -> Option<Vec<u8>> {
    let text = std::str::from_utf8(bytes).ok()?;
    let mut rewritten = String::new();
    let mut seen = BTreeSet::new();
    if !relocatable(old) || !relocatable(new) {
        return None;
    }
    for line in text.split_inclusive('\n') {
        if let Some(rest) = line
            .strip_prefix(old.to_str()?)
            .and_then(|s| s.strip_prefix('/'))
        {
            let (file, sources) = rest.split_once(": ")?;
            if !seen.insert(file)
                || !files
                    .iter()
                    .any(|p| p.file_name() == Some(OsStr::new(file)))
            {
                return None;
            }
            writeln!(
                rewritten,
                "{}/{file}: {}",
                new.to_str()?,
                sources.trim_end_matches('\n')
            )
            .ok()?;
        } else {
            rewritten.push_str(line);
        }
    }
    (seen.len() == files.len() && !rewritten.contains(old.to_str()?))
        .then(|| rewritten.into_bytes())
}

fn compile_key(
    args: &[OsString],
    input: &NormalizedRustcInvocation,
    target: &Path,
    package: &Path,
    rustc: &OsStr,
) -> Option<String> {
    let mut normalized = Vec::new();
    let mut arguments = args.iter();
    let mut saw_width = false;
    while let Some(arg) = arguments.next() {
        let arg = arg.to_str()?;
        // Cargo adds this only when stderr has a terminal width. A piped
        // pass can omit it, and resizing a terminal cannot change an rlib.
        if arg == "--diagnostic-width" || arg.starts_with("--diagnostic-width=") {
            let width = match arg.strip_prefix("--diagnostic-width=") {
                Some(width) => width,
                None => arguments.next()?.to_str()?,
            };
            if saw_width || width.parse::<usize>().is_err() {
                return None;
            }
            saw_width = true;
            continue;
        }
        if let Some(joined) = arg.strip_prefix("-C") {
            let value = if joined.is_empty() {
                arguments.next()?.to_str()?
            } else {
                joined
            };
            // In particular, never transfer linker-plugin-lto bitcode:
            // the descriptor linker and object reader need native objects.
            if !supported_library_codegen(value)
                && !matches!(value.split_once('='), Some(("metadata" | "extra-filename", v)) if !v.is_empty())
            {
                return None;
            }
            normalized.push("-C".to_owned());
            normalized.push(value.to_owned());
            continue;
        }
        normalized.push(arg.to_owned());
        match arg {
            "--out-dir" => {
                let relative = Path::new(arguments.next()?).strip_prefix(target).ok()?;
                normalized.push(relative.to_str()?.to_owned());
            }
            "--extern" | "-L" => {
                let (kind, path) = arguments.next()?.to_str()?.split_once('=')?;
                let path = Path::new(path);
                if arg == "--extern" {
                    if !matches!(path.extension()?.to_str()?, "rlib" | "rmeta")
                        || !input.dependencies.contains_key(kind)
                    {
                        return None;
                    }
                } else if kind != "dependency" {
                    return None;
                }
                normalized.push(format!(
                    "{kind}={}",
                    path.strip_prefix(target).ok()?.to_str()?
                ));
            }
            "--crate-name" | "--crate-type" | "--cfg" | "--check-cfg" | "--cap-lints" => {
                normalized.push(arguments.next()?.to_str()?.to_owned());
            }
            "--emit=dep-info,metadata,link"
            | "--error-format=json"
            | "--force-warn=unused_crate_dependencies" => {}
            _ if arg.starts_with("--edition=") || arg.starts_with("--json=") => {}
            // Only the crate root is known before rustc runs. The dep-info
            // later distinguishes real env reads from disabled code and docs.
            _ if Path::new(arg).is_absolute() && arg.ends_with(".rs") => {
                let root = fs::canonicalize(arg).ok()?;
                if !root.starts_with(package) || !independent_source(&root) {
                    return None;
                }
            }
            _ => return None,
        }
    }
    // The full unit ID already binds the compiler version, source closure,
    // dependency bytes and logical environment. The additional key retains
    // exact flag order and Cargo options omitted from the descriptor ID.
    let bytes = serde_json::to_vec(&(rustc, normalized)).ok()?;
    Some(hex_digest(&hash_bytes(b"proa.rsjs.handoff.v1", &bytes)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    fn only_abandoned_handoffs_are_pruned() {
        let root = TempDir::new().unwrap();
        let unrelated = root.path().join(format!("{PREFIX}other"));
        fs::create_dir(&unrelated).unwrap();
        fs::write(unrelated.join(LEASE), vec![0; LEASE.len()]).unwrap();
        let alias = root.path().join(format!("{PREFIX}symlink"));
        std::os::unix::fs::symlink(&unrelated, &alias).unwrap();
        let first = begin(root.path()).unwrap();
        let second = begin(root.path()).unwrap();
        assert!(first.path().is_dir());
        // Model an abandoned directory with no live lease. A concurrent
        // child process can briefly inherit the descriptor, so dropping our
        // handle alone need not release the lock before the next scan.
        let abandoned = first.dir.keep();
        first._lease.unlock().unwrap();
        drop(first._lease);
        let third = begin(root.path()).unwrap();
        assert!(!abandoned.exists());
        assert!(second.path().is_dir());
        assert!(third.path().is_dir());
        assert!(unrelated.join(LEASE).is_file());
        assert!(alias.is_symlink());
        let normal = third.path().to_owned();
        drop(third);
        assert!(!normal.exists());
    }

    #[test]
    fn ambiguous_output_paths_are_ineligible_before_codegen() {
        assert!(relocatable(Path::new("/My Projects/target")));
        for path in ["/target:x", "/target\\x", "/target\nx", "/target\tx"] {
            assert!(!relocatable(Path::new(path)));
        }
    }

    #[test]
    fn handoff_requires_the_exact_observed_environment_including_absence() {
        let dep_info =
            |line: &str| format!("lib.rlib: /src/lib.rs\n\n/src/lib.rs:\n# env-dep:{line}\n");
        let read = |value: Option<&str>| DescriptorEnvironmentDependency {
            name: "VALUE".into(),
            value_hash: value
                .map(|v| observed_environment_value_hash("VALUE", b"exact-value", v.as_bytes())),
        };
        for (line, value) in [
            ("VALUE", None),
            ("VALUE=", Some("")),
            ("VALUE=one", Some("one")),
        ] {
            let bytes = dep_info(line);
            for expected in [None, Some(""), Some("one"), Some("two")] {
                assert_eq!(
                    check_environment(bytes.as_bytes(), &[read(expected)]).is_some(),
                    value == expected
                );
            }
            assert!(check_environment(bytes.as_bytes(), &[]).is_none());
        }
        // A missing control variable is still a read. Sidecar normalization
        // alone would discard it, hiding a possible value in the other pass.
        for name in [
            "OUT_DIR",
            "RSJS_FINAL_PHASE",
            "PROA_RSJS_OTHER",
            "RUSTC_WRAPPER",
        ] {
            let bytes = dep_info(name);
            let missing = DescriptorEnvironmentDependency {
                name: name.into(),
                value_hash: None,
            };
            assert!(check_environment(bytes.as_bytes(), &[]).is_none());
            assert!(check_environment(bytes.as_bytes(), &[missing]).is_none());
        }
    }

    #[test]
    fn handoff_key_preserves_flags_and_rejects_other_codegen_modes() {
        let temp = TempDir::new().unwrap();
        let source = temp.path().join("lib.rs");
        fs::write(&source, "pub fn f() {}").unwrap();
        let arguments = |root: &str| -> Vec<OsString> {
            vec![
                "--crate-name".into(),
                "example".into(),
                "--crate-type".into(),
                "lib".into(),
                source.as_os_str().to_owned(),
                "--emit=dep-info,metadata,link".into(),
                "--out-dir".into(),
                temp.path().join(root).join("deps").into_os_string(),
                "-C".into(),
                "metadata=1234".into(),
            ]
        };
        let args = arguments("descriptor");
        let input = normalize_rustc_invocation(&args, &BTreeMap::new(), b"rustc").unwrap();
        assert_ne!(input.cargo_unit_id(), input.unit_id_with_codegen(true));
        let package = temp.path().canonicalize().unwrap();
        let key = |args: &[OsString], root: &str| {
            compile_key(
                args,
                &input,
                &temp.path().join(root),
                &package,
                OsStr::new("rustc"),
            )
        };
        let initial = key(&args, "descriptor").unwrap();
        assert_eq!(key(&arguments("final"), "final"), Some(initial.clone()));
        assert!(key(&args, "final").is_none());
        let with_flags = |flags: &[&str]| {
            let mut args = arguments("final");
            args.extend(flags.iter().map(OsString::from));
            key(&args, "final")
        };
        for width in [
            &["--diagnostic-width=120"][..],
            &["--diagnostic-width", "80"],
        ] {
            assert_eq!(with_flags(width).as_ref(), Some(&initial));
        }
        assert!(with_flags(&["--diagnostic-width=bad"]).is_none());
        assert!(with_flags(&["--diagnostic-width", "--unknown"]).is_none());
        assert!(with_flags(&["--diagnostic-width=80", "--diagnostic-width=90"]).is_none());
        let linker = with_flags(&["-C", "linker=cc", "-Clink-arg=-fuse-ld=lld"]).unwrap();
        assert_ne!(linker, initial);
        assert_eq!(
            with_flags(&["-Clinker=cc", "-C", "link-arg=-fuse-ld=lld"]).unwrap(),
            linker
        );
        assert_ne!(
            with_flags(&["-Clinker=cc", "-Clink-arg=-fuse-ld=mold"]).unwrap(),
            linker
        );
        assert_ne!(
            with_flags(&["-Clinker=clang", "-Clink-arg=-fuse-ld=lld"]).unwrap(),
            linker
        );
        // An optimized native rlib is usable only with the same flags.
        let optimized = with_flags(&["-Copt-level=3", "-Ccodegen-units=16"]).unwrap();
        assert_ne!(
            optimized,
            with_flags(&["-Copt-level=2", "-Ccodegen-units=16"]).unwrap()
        );
        assert_ne!(
            optimized,
            with_flags(&["-Copt-level=3", "-Ccodegen-units=8"]).unwrap()
        );
        for (arg, accepted) in [
            ("opt-level=s", true),
            ("opt-level=z", true),
            ("debug-assertions=off", true),
            ("debuginfo=line-tables-only", true),
            ("split-debuginfo=unpacked", cfg!(target_os = "macos")),
        ] {
            let changed = with_flags(&["-C", arg]);
            assert_eq!(changed.is_some(), accepted, "{arg}");
            assert_ne!(changed.as_ref(), Some(&initial), "{arg}");
        }
        for flag in ["metadata=abc", "extra-filename=-a"] {
            let mut changed = arguments("final");
            changed.push("-C".into());
            changed.push(flag.into());
            assert_ne!(key(&changed, "final"), Some(initial.clone()));
        }
        for arg in [
            "opt-level=4",
            "codegen-units=0",
            "codegen-units=auto",
            "linker-plugin-lto",
            "split-debuginfo=packed",
            "lto=thin",
            "incremental=dir",
            "target-cpu=native",
        ] {
            let mut changed = arguments("final");
            changed.push("-C".into());
            changed.push(arg.into());
            assert!(key(&changed, "final").is_none());
        }
        for arg in [
            "-Clto",
            "-Clinker=",
            "-Csave-temps=yes",
            "--extern=macros=/tmp/macros.so",
            "@response",
            "-Zsomething",
            "--unknown",
        ] {
            let mut changed = arguments("final");
            changed.push(arg.into());
            assert!(key(&changed, "final").is_none());
        }
        let outside = TempDir::new().unwrap();
        let mut escaped = args.clone();
        let path = outside.path().join("outside.rs");
        fs::write(&path, "pub fn f() {}").unwrap();
        escaped[4] = path.into_os_string();
        assert!(key(&escaped, "descriptor").is_none());
        fs::write(&source, "pub fn f() -> bool { cfg!(rsjs_final) }").unwrap();
        assert!(key(&args, "descriptor").is_none());
    }

    #[test]
    #[cfg(unix)]
    fn corrupted_artifact_never_publishes_and_valid_restore_breaks_hard_links() {
        let temp = TempDir::new().unwrap();
        let dir = temp.path();
        let out = dir.join("final project");
        fs::create_dir(&out).unwrap();
        let library = Library {
            directory: dir.into(),
            package: dir.into(),
            files: [
                out.join("a.d"),
                out.join("liba.rmeta"),
                out.join("liba.rlib"),
            ],
            invocation: String::new(),
        };
        let original = b"/old/a.d: /src/lib.rs\n/old/liba.rmeta: /src/lib.rs\n/old/liba.rlib: /src/lib.rs\n\n/src/lib.rs:\n";
        let bytes: [&[u8]; 3] = [original, b"metadata", b"library"];
        let receipt = Receipt {
            invocation: String::new(),
            out: "/old".into(),
            hashes: bytes.map(artifact_digest),
        };
        for (i, data) in bytes.iter().enumerate() {
            fs::write(dir.join(i.to_string()), data).unwrap();
        }
        fs::write(dir.join("2"), "damaged").unwrap();
        assert!(library.install(dir, &receipt, &[]).is_none());
        assert!(library.files.iter().all(|path| !path.exists()));
        fs::write(dir.join("2"), bytes[2]).unwrap();
        let other = dir.join("other");
        fs::write(&other, "old").unwrap();
        fs::hard_link(&other, &library.files[2]).unwrap();
        library.install(dir, &receipt, &[]).unwrap();
        assert_eq!(fs::read(&other).unwrap(), b"old");
        let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
        for file in &library.files {
            assert_eq!(mode(file), mode(&other));
        }
        assert_eq!(fs::read(&library.files[2]).unwrap(), b"library");
        assert_eq!(fs::read(&library.files[1]).unwrap(), b"metadata");
        let dep_info = fs::read_to_string(&library.files[0]).unwrap();
        assert_eq!(
            dep_info,
            std::str::from_utf8(original)
                .unwrap()
                .replace("/old", out.to_str().unwrap())
        );
        assert!(relocate_dep_info(
            b"/old/a.d: a\n/old/a.d: a\n/old/liba.rlib: a\n",
            Path::new("/old"),
            &out,
            &library.files
        )
        .is_none());
    }

    #[test]
    fn phase_inputs_and_missing_sources_do_not_qualify() {
        let temp = TempDir::new().unwrap();
        let source = temp.path().join("lib.rs");
        assert!(!independent_source(&source));
        for text in [
            "#[cfg(rsjs_final)] fn f() {}",
            r#"env!("RSJS_DESCRIPTOR_PHASE")"#,
        ] {
            fs::write(&source, text).unwrap();
            assert!(!independent_source(&source));
        }
        fs::write(&source, "pub fn f() {}").unwrap();
        assert!(independent_source(&source));
        let stamp = |path| marker(temp.path(), Path::new(path)).unwrap();
        assert_eq!(
            stamp("descriptor/liba.rlib"),
            stamp("descriptor/liba.rmeta")
        );
        assert_ne!(stamp("descriptor/liba.rmeta"), stamp("final/liba.rmeta"));
    }
}
