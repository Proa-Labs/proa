#!/usr/bin/env python3
# Copyright Proa Labs, Inc.
# SPDX-License-Identifier: Apache-2.0

from __future__ import annotations

import hashlib
import io
import json
import os
import re
import shutil
import subprocess
import tarfile
import tempfile
import unittest
import zipfile
from pathlib import Path

from verify_cli_release_assets import (
    TARGETS,
    VerificationError,
    expected_archive_files,
    expected_archives,
    expected_published_assets,
    sha256_file,
    verify_distribution,
)


ROOT = Path(__file__).resolve().parents[1]
VERSION = "9.8.7"
MAX_DISTRIBUTION_VERSION_LENGTH = 64
FULL_COMMIT = "0" * 40
DISTRIBUTION_VERSION_PATTERN = re.compile(
    r"^[0-9]+\.[0-9]+\.[0-9]+(?:-[0-9A-Za-z.]+)?$"
)


def cli_manifest_version() -> str:
    in_package = False
    manifest = ROOT / "proa_cli" / "Cargo.toml"
    for line in manifest.read_text(encoding="utf-8").splitlines():
        stripped = line.strip()
        if stripped.startswith("["):
            in_package = stripped == "[package]"
            continue
        if in_package:
            match = re.fullmatch(r'version\s*=\s*"([^"]+)"(?:\s*#.*)?', stripped)
            if match:
                return match.group(1)
    raise AssertionError(f"could not read [package].version from {manifest}")


def main_snapshot_version(cli_version: str, commit: str = FULL_COMMIT) -> str:
    core, separator, prerelease = cli_version.partition("-")
    version = f"{core}-main.{commit}"
    return f"{version}.{prerelease}" if separator else version


def assert_distribution_version(test: unittest.TestCase, version: str) -> None:
    test.assertLessEqual(
        len(version),
        MAX_DISTRIBUTION_VERSION_LENGTH,
        f"{version!r} exceeds the download bridge's version limit",
    )
    test.assertRegex(
        version,
        DISTRIBUTION_VERSION_PATTERN,
        "proa-cli package versions must fit the release and download grammar",
    )


def add_tar_file(archive: tarfile.TarFile, name: str, *, executable: bool = False) -> None:
    payload = f"fixture:{name}\n".encode()
    info = tarfile.TarInfo(name)
    info.size = len(payload)
    info.mode = 0o755 if executable else 0o644
    archive.addfile(info, io.BytesIO(payload))


def make_archive(directory: Path, name: str) -> None:
    prefix = f"proa-cli-{VERSION}-"
    if name.endswith(".zip"):
        target = name[len(prefix) : -len(".zip")]
        with zipfile.ZipFile(directory / name, "w", compression=zipfile.ZIP_DEFLATED) as archive:
            for member in sorted(expected_archive_files(VERSION, target)):
                archive.writestr(member, f"fixture:{member}\n".encode())
    else:
        target = name[len(prefix) : -len(".tar.gz")]
        with tarfile.open(directory / name, "w:gz") as archive:
            for member in sorted(expected_archive_files(VERSION, target)):
                add_tar_file(
                    archive,
                    member,
                    executable=Path(member).name in {"proa", "cargo-proa"},
                )

    digest = sha256_file(directory / name)
    (directory / f"{name}.sha256").write_text(
        f"{digest}  {name}\n", encoding="utf-8", newline="\n"
    )


def make_distribution(directory: Path) -> None:
    for name in expected_archives(VERSION):
        make_archive(directory, name)


class ReleaseVersionContractTests(unittest.TestCase):
    def test_installers_distinguish_main_archive_identity_from_binary_version(self) -> None:
        # This is the release workflow's contract: its main archive identity
        # adds a commit SHA while Cargo.toml (and --version) stay unchanged.
        definitions = (ROOT / "scripts/install.sh").read_text().rsplit('\nmain "$@"', 1)[0]
        powershell = shutil.which("pwsh")
        with tempfile.TemporaryDirectory() as directory:
            harness = Path(directory) / "version.ps1"
            harness.write_text(r'''
param($Installer, $Distribution)
$tokens=$null; $errors=$null
$ast=[System.Management.Automation.Language.Parser]::ParseFile($Installer,[ref]$tokens,[ref]$errors)
$function=$ast.FindAll({param($node) $node -is [System.Management.Automation.Language.FunctionDefinitionAst] -and $node.Name -eq 'Get-BinaryVersionForDistribution'}, $true)[0]
Invoke-Expression $function.Extent.Text
Get-BinaryVersionForDistribution $Distribution
''')
            for binary_version in [cli_manifest_version(), "0.1.1-beta.1"]:
                distribution = main_snapshot_version(binary_version)
                unix = subprocess.run(["sh", "-c", definitions + '\nbinary_version_for_distribution "$1"', "--", distribution],
                                      capture_output=True, text=True, timeout=10)
                self.assertEqual(unix.returncode, 0, unix.stderr)
                self.assertEqual(unix.stdout.strip(), binary_version)
                if powershell:
                    windows = subprocess.run([powershell, "-NoProfile", "-File", str(harness), str(ROOT / "scripts/install.ps1"), distribution],
                                             capture_output=True, text=True, timeout=15)
                    self.assertEqual(windows.returncode, 0, windows.stderr)
                    self.assertEqual(windows.stdout.strip(), binary_version)

    def test_manifest_version_fits_stable_and_main_distribution_identities(self) -> None:
        version = cli_manifest_version()
        assert_distribution_version(self, version)
        assert_distribution_version(self, main_snapshot_version(version))

    def test_main_identity_length_budget_is_explicit(self) -> None:
        fits = main_snapshot_version("0.1.1-beta.1234567")
        too_long = main_snapshot_version("0.1.1-beta.12345678")
        self.assertEqual(len(fits), MAX_DISTRIBUTION_VERSION_LENGTH)
        assert_distribution_version(self, fits)
        self.assertGreater(len(too_long), MAX_DISTRIBUTION_VERSION_LENGTH)

    def test_distribution_grammar_rejects_unsupported_semver_forms(self) -> None:
        for version in ["0.1.1-alpha-beta", "0.1.1+build.1"]:
            self.assertIsNone(DISTRIBUTION_VERSION_PATTERN.fullmatch(version))


class ReleaseAssetVerificationTests(unittest.TestCase):
    def test_expected_contract_has_linux_macos_and_windows_archives_and_checksum(self) -> None:
        archives = expected_archives(VERSION)
        self.assertEqual(len(archives), 6)
        self.assertEqual(
            TARGETS,
            (
                "aarch64-apple-darwin",
                "aarch64-pc-windows-msvc",
                "aarch64-unknown-linux-gnu",
                "x86_64-apple-darwin",
                "x86_64-pc-windows-msvc",
                "x86_64-unknown-linux-gnu",
            ),
        )
        self.assertEqual(
            expected_published_assets(VERSION),
            (
                "proa-cli-9.8.7-SHA256SUMS",
                "proa-cli-9.8.7-aarch64-apple-darwin.tar.gz",
                "proa-cli-9.8.7-aarch64-pc-windows-msvc.zip",
                "proa-cli-9.8.7-aarch64-unknown-linux-gnu.tar.gz",
                "proa-cli-9.8.7-x86_64-apple-darwin.tar.gz",
                "proa-cli-9.8.7-x86_64-pc-windows-msvc.zip",
                "proa-cli-9.8.7-x86_64-unknown-linux-gnu.tar.gz",
            ),
        )

    def test_verifier_checks_archives_and_assembles_sorted_checksums(self) -> None:
        with tempfile.TemporaryDirectory() as raw:
            directory = Path(raw)
            make_distribution(directory)

            sums = verify_distribution(directory, VERSION)

            lines = sums.read_text(encoding="utf-8").splitlines()
            self.assertEqual([line.split("  ", 1)[1] for line in lines], list(expected_archives(VERSION)))
            for line in lines:
                digest, name = line.split("  ", 1)
                self.assertEqual(digest, hashlib.sha256((directory / name).read_bytes()).hexdigest())

    def test_verifier_rejects_a_missing_target(self) -> None:
        with tempfile.TemporaryDirectory() as raw:
            directory = Path(raw)
            make_distribution(directory)
            (directory / expected_archives(VERSION)[0]).unlink()

            with self.assertRaisesRegex(VerificationError, "release archives differ"):
                verify_distribution(directory, VERSION)

    def test_verifier_rejects_a_sidecar_checksum_mismatch(self) -> None:
        with tempfile.TemporaryDirectory() as raw:
            directory = Path(raw)
            make_distribution(directory)
            archive = expected_archives(VERSION)[0]
            (directory / f"{archive}.sha256").write_text(
                f"{'0' * 64}  {archive}\n", encoding="utf-8"
            )

            with self.assertRaisesRegex(VerificationError, "checksum mismatch"):
                verify_distribution(directory, VERSION)

    def test_verifier_rejects_an_unexpected_archive_member(self) -> None:
        with tempfile.TemporaryDirectory() as raw:
            directory = Path(raw)
            make_distribution(directory)
            archive_name = next(name for name in expected_archives(VERSION) if name.endswith(".tar.gz"))
            archive_path = directory / archive_name
            target = archive_name.removeprefix(f"proa-cli-{VERSION}-").removesuffix(".tar.gz")
            with tarfile.open(archive_path, "w:gz") as archive:
                for member in sorted(expected_archive_files(VERSION, target)):
                    add_tar_file(
                        archive,
                        member,
                        executable=Path(member).name in {"proa", "cargo-proa"},
                    )
                add_tar_file(archive, "../escape")
            digest = sha256_file(archive_path)
            (directory / f"{archive_name}.sha256").write_text(
                f"{digest}  {archive_name}\n", encoding="utf-8"
            )

            with self.assertRaisesRegex(VerificationError, "unsafe member"):
                verify_distribution(directory, VERSION)

    def test_verifier_rejects_unsafe_zip_members(self) -> None:
        for bad_member in ("proa-cli-9.8.7-x86_64-pc-windows-msvc\\proa.exe", "../escape.exe"):
            with self.subTest(bad_member=bad_member), tempfile.TemporaryDirectory() as raw:
                directory = Path(raw)
                make_distribution(directory)
                archive_name = f"proa-cli-{VERSION}-x86_64-pc-windows-msvc.zip"
                archive_path = directory / archive_name
                with zipfile.ZipFile(archive_path, "w", compression=zipfile.ZIP_DEFLATED) as archive:
                    for member in sorted(expected_archive_files(VERSION, "x86_64-pc-windows-msvc")):
                        archive.writestr(member, f"fixture:{member}\n".encode())
                    archive.writestr(bad_member, b"bad\n")
                digest = sha256_file(archive_path)
                (directory / f"{archive_name}.sha256").write_text(
                    f"{digest}  {archive_name}\n", encoding="utf-8", newline="\n"
                )

                with self.assertRaisesRegex(VerificationError, "unsafe member"):
                    verify_distribution(directory, VERSION)


class InstallerContractTests(unittest.TestCase):
    def test_unix_log_redaction_and_exclusive_creation(self) -> None:
        definitions = (ROOT / "scripts/install.sh").read_text().rsplit('\nmain "$@"', 1)[0]
        harness = r'''
set_defaults
setup_colors
setup_glyphs
init_log --download-base "$PROA_DOWNLOAD_BASE" "--download-base=$PROA_DOWNLOAD_BASE"
log_inputs
printf '%s\n' "$LOG_FILE"
create_default_log
'''
        with tempfile.TemporaryDirectory() as home:
            result = subprocess.run(
                ["sh"], input=definitions + harness, capture_output=True, text=True,
                env={"HOME": home, "PATH": os.environ["PATH"],
                     "PROA_DOWNLOAD_BASE": "https://sample:private@example.test/a@b"},
                timeout=10, check=True,
            )
            paths = [Path(line) for line in result.stdout.splitlines()]
            self.assertEqual(len(paths), 2)
            for path in paths:
                self.assertRegex(str(path), r"^/tmp/proa-install\.[a-zA-Z0-9]+$")
            try:
                self.assertEqual(len(set(paths)), 2)
                for path in paths:
                    self.assertEqual(path.stat().st_mode & 0o777, 0o600)
                log = paths[0].read_text()
                self.assertNotIn("sample:private", log + result.stderr)
                self.assertIn("https://<redacted>@example.test/a@b", log)
            finally:
                for path in paths:
                    path.unlink(missing_ok=True)

    def test_unix_profile_treats_install_directory_as_literal_data(self) -> None:
        definitions = (ROOT / "scripts/install.sh").read_text().rsplit('\nmain "$@"', 1)[0]
        harness = r'''
set_defaults
setup_colors
setup_glyphs
resolve_bin_dir
update_path
update_path
. "$HOME/.profile"
test "${PATH%%:*}" = "$BIN_DIR"
'''
        with tempfile.TemporaryDirectory() as home:
            profile = Path(home) / ".profile"
            profile.touch()
            fish_config = Path(home) / ".config/fish/config.fish"
            fish_config.parent.mkdir(parents=True)
            fish_config.touch()
            directory = Path(home) / 'bin "$HOME" \\ `echo test` $(echo test)'
            result = subprocess.run(
                ["sh"], input=definitions + harness, capture_output=True, text=True,
                env={"HOME": home, "PATH": os.environ["PATH"], "PROA_INSTALL_DIR": str(directory)},
                timeout=10,
            )
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertEqual(profile.read_text().count("export PATH="), 1)
            fish_line = fish_config.read_text()
            self.assertEqual(fish_line.count("set -gx PATH"), 1)
            self.assertIn("`echo test`", fish_line)
            self.assertIn(r"\$(echo test)", fish_line)

    def test_unix_profile_rejects_line_breaks_in_install_directory(self) -> None:
        definitions = (ROOT / "scripts/install.sh").read_text().rsplit('\nmain "$@"', 1)[0]
        with tempfile.TemporaryDirectory() as home:
            for suffix in ("\n", "\r"):
                directory = Path(home) / ("bin" + suffix)
                directory.mkdir()
                result = subprocess.run(
                    ["sh"], input=definitions + "\nset_defaults\nsetup_colors\nsetup_glyphs\nresolve_bin_dir\n",
                    capture_output=True, text=True, timeout=10,
                    env={"HOME": home, "PATH": os.environ["PATH"], "PROA_INSTALL_DIR": str(directory)},
                )
                self.assertNotEqual(result.returncode, 0)
                self.assertIn("installation directory must not contain", result.stderr)

    def test_unix_partial_download_does_not_start_installation(self) -> None:
        lines = (ROOT / "scripts/install.sh").read_text().rstrip().splitlines()
        self.assertEqual(lines[-1], 'main "$@"')
        shell = shutil.which("sh")
        self.assertIsNotNone(shell)
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            result = subprocess.run(
                [shell, "-s", "--", "--help"],
                input="\n".join(lines[:-1]),
                cwd=root,
                env={"HOME": directory, "PATH": str(root / "no-commands")},
                capture_output=True, text=True, timeout=10,
            )
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertEqual(result.stdout, "")
            self.assertEqual(result.stderr, "")
            self.assertEqual(list(root.iterdir()), [])

    def test_unix_help_documents_fail_closed_ci_mode(self) -> None:
        result = subprocess.run(
            ["sh", str(ROOT / "scripts/install.sh"), "--help"],
            check=True,
            capture_output=True,
            text=True,
            timeout=10,
            env={**os.environ, "PROA_LOG": "off"},
        )
        self.assertIn("--prebuilt-only", result.stdout)
        self.assertIn("PROA_PREBUILT_ONLY", result.stdout)

    def test_unix_tailwind_defaults_keep_the_terminal_prompt(self) -> None:
        definitions = (ROOT / "scripts/install.sh").read_text().rsplit('\nmain "$@"', 1)[0]
        harness = r'''
install_tailwind() { printf '%s\n' install; }
step_ok() { :; }
step_run() { :; }
is_interactive() { [ -n "${FIXTURE_TTY:-}" ]; }
prompt_yes_no() { printf '%s\n' prompt; [ "$FIXTURE_TTY" = yes ]; }
set_defaults
parse_args "$@"
maybe_install_tailwind
'''
        cases = [
            (None, [], {}, "install"),
            (None, [], {"FIXTURE_TTY": "yes"}, "prompt\ninstall"),
            (None, [], {"FIXTURE_TTY": "no"}, "prompt"),
            (None, ["--yes"], {"FIXTURE_TTY": "no"}, "install"),
            ("4.2.0", [], {}, ""),
            ("4.2.0", [], {"FIXTURE_TTY": "no"}, ""),
            ("3.4.17", [], {}, "install"),
            (None, ["--no-tailwind"], {}, ""),
            (None, [], {"PROA_TAILWIND": "skip"}, ""),
            (None, [], {"PROA_TAILWIND": "ask"}, ""),
            ("4.2.0", ["--with-tailwind"], {}, "install"),
        ]
        shell = shutil.which("sh")
        self.assertIsNotNone(shell)
        for version, flags, settings, expected in cases:
            with self.subTest(version=version, flags=flags, settings=settings):
                with tempfile.TemporaryDirectory() as directory:
                    if version:
                        tailwind = Path(directory) / "tailwindcss"
                        tailwind.write_text(f"#!/bin/sh\nprintf '%s\\n' 'tailwindcss v{version}'\n")
                        tailwind.chmod(0o755)
                    result = subprocess.run(
                        [shell, "-c", definitions + harness, "--", *flags],
                        env={"HOME": directory, "PATH": directory, **settings},
                        capture_output=True, text=True, timeout=10,
                    )
                self.assertEqual(result.returncode, 0, result.stderr)
                self.assertEqual(result.stdout.strip(), expected)

    def test_unix_source_install_needs_no_private_cargo_index(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            binaries = root / "bin"
            binaries.mkdir()
            cargo = binaries / "cargo"
            cargo.write_text("""#!/bin/sh
if [ "$1" = --version ]; then echo 'cargo 1.98.0'; exit 0; fi
[ "$*" = 'install --locked proa-cli --registry crates-io' ] || exit 91
[ -z "${CARGO_REGISTRIES_PROA_INDEX+x}" ] || exit 92
mkdir -p "$CARGO_HOME/bin"
printf '#!/bin/sh\\necho proa 0.1.1\\n' > "$CARGO_HOME/bin/proa"
cp "$CARGO_HOME/bin/proa" "$CARGO_HOME/bin/cargo-proa"
chmod +x "$CARGO_HOME/bin/proa" "$CARGO_HOME/bin/cargo-proa"
""")
            cargo.chmod(0o755)
            environment = {key: value for key, value in os.environ.items()
                           if not key.startswith(("CARGO_REGISTRIES_", "PROA_"))}
            environment.update(CARGO_HOME=str(root / "cargo-home"),
                               PATH=str(binaries) + os.pathsep + os.environ["PATH"],
                               PROA_HOME=str(root / "proa-home"), PROA_LOG="off",
                               NO_COLOR="1")
            result = subprocess.run(
                ["sh", str(ROOT / "scripts/install.sh"), "--build-from-source",
                 "--no-modify-path", "--no-tailwind", "--yes"],
                cwd=root, env=environment, capture_output=True, text=True, timeout=30,
            )
            self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
            self.assertTrue((root / "cargo-home/bin/proa").is_file())

    def test_unix_source_install_honors_cargo_install_root(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            binaries = root / "bin"
            binaries.mkdir()
            install_root = root / "custom-cargo-root"
            cargo = binaries / "cargo"
            cargo.write_text("""#!/bin/sh
if [ "$1" = --version ]; then echo 'cargo 1.98.0'; exit 0; fi
mkdir -p "$CARGO_INSTALL_ROOT/bin"
printf '#!/bin/sh\\necho proa 0.2.0\\n' > "$CARGO_INSTALL_ROOT/bin/proa"
cp "$CARGO_INSTALL_ROOT/bin/proa" "$CARGO_INSTALL_ROOT/bin/cargo-proa"
chmod +x "$CARGO_INSTALL_ROOT/bin/proa" "$CARGO_INSTALL_ROOT/bin/cargo-proa"
""")
            cargo.chmod(0o755)
            environment = {key: value for key, value in os.environ.items()
                           if not key.startswith(("CARGO_", "PROA_"))}
            environment.update(
                CARGO_HOME=str(root / "cargo-home"),
                CARGO_INSTALL_ROOT=str(install_root),
                PATH=str(binaries) + os.pathsep + os.environ["PATH"],
                PROA_HOME=str(root / "proa-home"),
                PROA_LOG="off",
                NO_COLOR="1",
            )
            result = subprocess.run(
                ["sh", str(ROOT / "scripts/install.sh"), "--build-from-source",
                 "--no-modify-path", "--no-tailwind", "--yes"],
                cwd=root, env=environment, capture_output=True, text=True, timeout=30,
            )
            self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
            self.assertTrue((install_root / "bin/proa").is_file())

    def test_unix_source_install_honors_explicit_to_directory(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            binaries = root / "bin"
            binaries.mkdir()
            custom_dir = root / "custom-tools"
            root_file = root / "cargo-root"
            cargo = binaries / "cargo"
            cargo.write_text("""#!/bin/sh
if [ "$1" = --version ]; then echo 'cargo 1.98.0'; exit 0; fi
root=""
prev=""
for arg in "$@"; do
    if [ "$prev" = --root ]; then root="$arg"; fi
    prev="$arg"
done
[ -n "$root" ] || exit 93
printf '%s\\n' "$root" > "$FIXTURE_ROOT"
mkdir -p "$root/bin"
printf '#!/bin/sh\\nif [ "$1" = --version ]; then echo proa 0.2.0; exit 0; fi\\nexit 1\\n' > "$root/bin/proa"
cp "$root/bin/proa" "$root/bin/cargo-proa"
chmod +x "$root/bin/proa" "$root/bin/cargo-proa"
""")
            cargo.chmod(0o755)
            environment = {key: value for key, value in os.environ.items()
                           if not key.startswith(("CARGO_", "PROA_"))}
            environment.update(
                CARGO_HOME=str(root / "cargo-home"),
                PATH=str(binaries) + os.pathsep + os.environ["PATH"],
                PROA_HOME=str(root / "proa-home"),
                PROA_LOG="off",
                NO_COLOR="1",
                FIXTURE_ROOT=str(root_file),
            )
            result = subprocess.run(
                ["sh", str(ROOT / "scripts/install.sh"), "--build-from-source",
                 "--to", str(custom_dir), "--no-modify-path", "--no-tailwind", "--yes"],
                cwd=root, env=environment, capture_output=True, text=True, timeout=30,
            )
            self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
            self.assertTrue((custom_dir / "proa").is_file())
            self.assertTrue((custom_dir / "cargo-proa").is_file())
            self.assertFalse((root / "cargo-home/bin/proa").exists())
            # The staged binaries run before publication, so they are built on
            # the destination's filesystem rather than a possibly noexec /tmp.
            staged_root = Path(root_file.read_text().strip())
            self.assertEqual(staged_root.parent, Path(f"{custom_dir}.proa"))
            self.assertFalse(staged_root.exists())

    def test_unix_source_install_reuses_existing_cargo_root_for_explicit_to(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            binaries = root / "bin"
            binaries.mkdir()
            existing_cargo_root = root / "existing-cargo-root"
            existing_cargo_root.mkdir()
            (existing_cargo_root / ".crates.toml").write_text("[v1]\n", encoding="utf-8")
            cargo = binaries / "cargo"
            cargo.write_text("""#!/bin/sh
if [ "$1" = --version ]; then echo 'cargo 1.98.0'; exit 0; fi
printf '%s\\n' "$@" > "$FIXTURE_ARGS"
root=""
prev=""
for arg in "$@"; do
    if [ "$prev" = --root ]; then root="$arg"; fi
    prev="$arg"
done
[ -n "$root" ] || exit 94
mkdir -p "$root/bin"
printf '#!/bin/sh\\necho proa 0.2.0\\n' > "$root/bin/proa"
cp "$root/bin/proa" "$root/bin/cargo-proa"
chmod +x "$root/bin/proa" "$root/bin/cargo-proa"
""")
            cargo.chmod(0o755)
            args_file = root / "cargo-args"
            environment = {key: value for key, value in os.environ.items()
                           if not key.startswith(("CARGO_", "PROA_"))}
            environment.update(
                CARGO_HOME=str(root / "cargo-home"),
                PATH=str(binaries) + os.pathsep + os.environ["PATH"],
                PROA_HOME=str(root / "proa-home"),
                PROA_LOG="off",
                NO_COLOR="1",
                FIXTURE_ARGS=str(args_file),
            )
            result = subprocess.run(
                ["sh", str(ROOT / "scripts/install.sh"), "--build-from-source",
                 "--to", str(existing_cargo_root / "bin"), "--no-modify-path", "--no-tailwind", "--yes"],
                cwd=root, env=environment, capture_output=True, text=True, timeout=30,
            )
            self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
            self.assertTrue((existing_cargo_root / "bin/proa").is_file())
            self.assertEqual(
                args_file.read_text().splitlines(),
                ["install", "--locked", "proa-cli", "--registry", "crates-io",
                 "--root", str(existing_cargo_root)],
            )

    def run_unix_fallback(self, arguments: list[str], *, latest: str = "",
                          cargo_status: int = 0, architecture: str = "x86_64") -> tuple[subprocess.CompletedProcess[str], list[str]]:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            binaries = root / "bin"
            binaries.mkdir()
            fixtures = {
                "cargo": """#!/bin/sh
if [ "$1" = --version ]; then echo 'cargo 1.98.0'; exit 0; fi
printf '%s\\n' "$@" >> "$FIXTURE_ARGUMENTS"
[ "$FIXTURE_CARGO_STATUS" = 0 ] || exit "$FIXTURE_CARGO_STATUS"
mkdir -p "$CARGO_HOME/bin"
printf '#!/bin/sh\\necho proa 9.8.7\\n' > "$CARGO_HOME/bin/proa"
cp "$CARGO_HOME/bin/proa" "$CARGO_HOME/bin/cargo-proa"
chmod +x "$CARGO_HOME/bin/proa" "$CARGO_HOME/bin/cargo-proa"
""",
                "rustc": "#!/bin/sh\necho 'rustc 1.98.0'\n",
                "uname": "#!/bin/sh\ncase \"$1\" in -s) echo Linux ;; -m) echo \"$FIXTURE_ARCH\" ;; *) echo Linux ;; esac\n",
                "curl": """#!/usr/bin/env python3
import json, os, pathlib, sys
if sys.argv[1:] == ['--version']:
    print('curl fixture'); sys.exit(0)
if sys.argv[-1].endswith('/latest.json') and os.environ['FIXTURE_LATEST']:
    pathlib.Path(sys.argv[sys.argv.index('--output') + 1]).write_text(
        json.dumps({'version': os.environ['FIXTURE_LATEST']}))
    print('200 100'); sys.exit(0)
print('404 0'); sys.exit(22)
""",
            }
            for name, source in fixtures.items():
                path = binaries / name
                path.write_text(source)
                path.chmod(0o755)
            environment = {key: value for key, value in os.environ.items()
                           if not key.startswith(("CARGO_", "PROA_"))}
            environment.update(CARGO_HOME=str(root / "cargo-home"),
                               PATH=str(binaries) + os.pathsep + os.environ["PATH"],
                               PROA_HOME=str(root / "proa-home"), PROA_LOG="off", NO_COLOR="1",
                               FIXTURE_ARGUMENTS=str(root / "arguments"), FIXTURE_LATEST=latest,
                               FIXTURE_CARGO_STATUS=str(cargo_status), FIXTURE_ARCH=architecture)
            result = subprocess.run(
                ["sh", str(ROOT / "scripts/install.sh"), "--no-modify-path",
                 "--no-tailwind", "--yes", *arguments], cwd=root, env=environment,
                capture_output=True, text=True, timeout=30)
            path = root / "arguments"
            return result, path.read_text().splitlines() if path.exists() else []

    def test_missing_archive_preserves_selected_release(self) -> None:
        for arguments, latest in [(["--version", VERSION], ""), ([], VERSION),
                                  (["--build-from-source", "--version", VERSION], "")]:
            with self.subTest(arguments=arguments):
                result, actual = self.run_unix_fallback(arguments, latest=latest)
                self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
                self.assertEqual(actual, ["install", "--locked", "proa-cli", "--registry",
                                          "crates-io", "--version", "=" + VERSION])

    def test_unsupported_architecture_resolves_channel_version_before_source_build(self) -> None:
        result, actual = self.run_unix_fallback([], latest=VERSION, architecture="s390x")
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        self.assertEqual(actual, ["install", "--locked", "proa-cli", "--registry",
                                  "crates-io", "--version", "=" + VERSION])

    def test_missing_metadata_uses_latest_registry_release(self) -> None:
        result, actual = self.run_unix_fallback([])
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        self.assertEqual(actual, ["install", "--locked", "proa-cli", "--registry", "crates-io"])

    def test_main_snapshots_require_a_prebuilt_archive(self) -> None:
        for version in [main_snapshot_version("0.1.1-beta.1"), "0.1.1-main.short"]:
            for flags in [[], ["--build-from-source"]]:
                with self.subTest(version=version, flags=flags):
                    result, actual = self.run_unix_fallback(["--version", version, *flags])
                    self.assertNotEqual(result.returncode, 0)
                    self.assertEqual(actual, [])
                    self.assertIn("main snapshots require a prebuilt archive", result.stdout + result.stderr)

    def test_git_repository_override_is_rejected(self) -> None:
        result, actual = self.run_unix_fallback(["--version", VERSION, "--repo", "example/proa"])
        self.assertNotEqual(result.returncode, 0)
        self.assertEqual(actual, [])
        self.assertIn("unknown", (result.stdout + result.stderr).lower())

    def test_failed_selected_release_never_changes_version(self) -> None:
        result, actual = self.run_unix_fallback(["--version", VERSION], cargo_status=91)
        self.assertNotEqual(result.returncode, 0)
        self.assertEqual(actual.count("install"), 1)
        self.assertNotIn("--git", actual)
        self.assertIn("cargo install failed", result.stdout + result.stderr)

    def test_prebuilt_only_never_invokes_cargo_on_missing_archive(self) -> None:
        result, actual = self.run_unix_fallback(["--version", VERSION, "--prebuilt-only"])
        self.assertNotEqual(result.returncode, 0)
        self.assertEqual(actual, [])

    def require_sh_without_home(self, environment: dict[str, str]) -> None:
        # zsh fills in HOME from the password database when it is unset. Under
        # such a shell these runs would be ordinary installs that edit the
        # profiles in the real home directory, so they are skipped instead.
        probe = subprocess.run(["sh", "-c", 'printf %s "${HOME-}"'], env=environment,
                               capture_output=True, text=True, timeout=10)
        if probe.returncode != 0 or probe.stdout:
            self.skipTest("this sh sets HOME itself, so a run without HOME cannot be staged")

    def run_unix_without_home(self, root: Path, settings: dict[str, str],
                              arguments: list[str]) -> tuple[subprocess.CompletedProcess[str], list[str]]:
        """Runs a prebuilt install with HOME unset and every download served from disk."""
        binaries = root / "bin"
        downloads = root / "downloads"
        binaries.mkdir()
        downloads.mkdir()
        target = "x86_64-unknown-linux-gnu"
        archive = f"proa-cli-{VERSION}-{target}.tar.gz"
        # These answer --version and nothing else, so the installer takes the
        # copy path that needs no bundle helper.
        binary = f"#!/bin/sh\n[ \"$1\" = --version ] || exit 1\necho 'proa {VERSION}'\n".encode()
        with tarfile.open(downloads / archive, "w:gz") as bundle:
            for name in ("proa", "cargo-proa"):
                info = tarfile.TarInfo(f"proa-cli-{VERSION}-{target}/{name}")
                info.size = len(binary)
                info.mode = 0o755
                bundle.addfile(info, io.BytesIO(binary))
        (downloads / f"proa-cli-{VERSION}-SHA256SUMS").write_text(
            f"{sha256_file(downloads / archive)}  {archive}\n", encoding="utf-8")
        (downloads / "latest.json").write_text(json.dumps({"version": VERSION}), encoding="utf-8")
        fixtures = {
            "cargo": "#!/bin/sh\necho 'cargo 1.98.0'\n",
            "rustc": "#!/bin/sh\necho 'rustc 1.98.0'\n",
            # Exercise the default install with an available Tailwind v4, independent of the host.
            "tailwindcss": "#!/bin/sh\nprintf '%s\\n' 'tailwindcss v4.2.0'\n",
            "uname": "#!/bin/sh\ncase \"$1\" in -s) echo Linux ;; -m) echo x86_64 ;; *) echo Linux ;; esac\n",
            "curl": """#!/usr/bin/env python3
import os, pathlib, shutil, sys
if sys.argv[1:] == ['--version']:
    print('curl fixture'); sys.exit(0)
name = sys.argv[-1].rsplit('/', 1)[-1]
with open(os.environ['FIXTURE_REQUESTS'], 'a') as requests:
    requests.write(name + '\\n')
source = pathlib.Path(os.environ['FIXTURE_DOWNLOADS']) / name
if not source.is_file():
    print('404 0'); sys.exit(22)
shutil.copyfile(source, sys.argv[sys.argv.index('--output') + 1])
print(f'200 {source.stat().st_size}')
""",
        }
        for name, source in fixtures.items():
            path = binaries / name
            path.write_text(source)
            path.chmod(0o755)
        requests = root / "requests"
        # The whole environment, as `env -i` would leave it: no HOME.
        environment = {"PATH": str(binaries) + os.pathsep + os.environ["PATH"],
                       "PROA_LOG": "off", "NO_COLOR": "1",
                       "FIXTURE_DOWNLOADS": str(downloads), "FIXTURE_REQUESTS": str(requests),
                       **settings}
        self.require_sh_without_home(environment)
        result = subprocess.run(
            ["sh", str(ROOT / "scripts/install.sh"), *arguments],
            cwd=root, env=environment, capture_output=True, text=True, timeout=30)
        return result, requests.read_text().splitlines() if requests.exists() else []

    def test_unix_install_into_a_named_directory_needs_no_home(self) -> None:
        cases = [
            ("PROA_INSTALL_DIR", lambda root: ({"PROA_INSTALL_DIR": str(root / "tools")}, [], root / "tools")),
            ("--to", lambda root: ({}, ["--to", str(root / "tools")], root / "tools")),
            ("PROA_HOME", lambda root: ({"PROA_HOME": str(root / "proa-home")}, [], root / "proa-home/bin")),
        ]
        for label, case in cases:
            with self.subTest(named_by=label), tempfile.TemporaryDirectory() as directory:
                root = Path(directory).resolve()
                settings, arguments, install_dir = case(root)
                result, _ = self.run_unix_without_home(root, settings, arguments)
                output = result.stdout + result.stderr
                self.assertEqual(result.returncode, 0, output)
                for name in ("proa", "cargo-proa"):
                    self.assertTrue((install_dir / name).is_file(), output)
                # No HOME means no shell profile to edit, so the run says so and
                # prints the line to add instead of writing below "/".
                self.assertIn("HOME is not set", output)
                self.assertIn(f'export PATH="{install_dir}:$PATH"', output)
                self.assertNotIn("parameter not set", output)
                self.assertNotIn("unbound variable", output)

    def test_unix_source_install_without_home_stages_into_the_named_directory(self) -> None:
        cases = [
            ("--to", lambda root: ({}, ["--to", str(root / "tools")], root / "tools")),
            ("PROA_HOME", lambda root: ({"PROA_HOME": str(root / "proa-home")}, [], root / "proa-home/bin")),
        ]
        for label, case in cases:
            with self.subTest(named_by=label), tempfile.TemporaryDirectory() as directory:
                root = Path(directory).resolve()
                settings, arguments, install_dir = case(root)
                binaries = root / "bin"
                binaries.mkdir()
                # Without HOME or CARGO_HOME the installer cannot know cargo's
                # own bin directory, so the build must be given a --root.
                fixtures = {
                    "cargo": """#!/bin/sh
if [ "$1" = --version ]; then echo 'cargo 1.98.0'; exit 0; fi
root=""
prev=""
for arg in "$@"; do
    if [ "$prev" = --root ]; then root="$arg"; fi
    prev="$arg"
done
[ -n "$root" ] || exit 95
mkdir -p "$root/bin"
printf '#!/bin/sh\\nif [ "$1" = --version ]; then echo proa 0.2.0; exit 0; fi\\nexit 1\\n' > "$root/bin/proa"
cp "$root/bin/proa" "$root/bin/cargo-proa"
chmod +x "$root/bin/proa" "$root/bin/cargo-proa"
""",
                    "rustc": "#!/bin/sh\necho 'rustc 1.98.0'\n",
                }
                for name, source in fixtures.items():
                    path = binaries / name
                    path.write_text(source)
                    path.chmod(0o755)
                environment = {"PATH": str(binaries) + os.pathsep + os.environ["PATH"],
                               "PROA_LOG": "off", "NO_COLOR": "1", **settings}
                self.require_sh_without_home(environment)
                result = subprocess.run(
                    ["sh", str(ROOT / "scripts/install.sh"), "--build-from-source",
                     "--no-tailwind", "--yes", *arguments],
                    cwd=root, env=environment, capture_output=True, text=True, timeout=30)
                output = result.stdout + result.stderr
                self.assertEqual(result.returncode, 0, output)
                for name in ("proa", "cargo-proa"):
                    self.assertTrue((install_dir / name).is_file(), output)
                self.assertIn("HOME is not set", output)

    def test_unix_install_without_home_or_a_named_directory_stops_before_downloading(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory).resolve()
            result, requests = self.run_unix_without_home(root, {}, [])
            output = result.stdout + result.stderr
            self.assertEqual(result.returncode, 1, output)
            self.assertIn("HOME is not set, cannot pick an install directory", output)
            self.assertIn("PROA_INSTALL_DIR", output)
            self.assertEqual(requests, [])

    def test_unix_help_needs_no_home(self) -> None:
        result = subprocess.run(
            ["sh", str(ROOT / "scripts/install.sh"), "--help"],
            env={"PATH": os.environ["PATH"], "PROA_LOG": "off"},
            capture_output=True, text=True, timeout=10)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("PROA_INSTALL_DIR", result.stdout)

    def test_both_installers_advertise_checked_redirects_to_the_cli(self) -> None:
        for name in ("install.sh", "install.ps1"):
            self.assertIn("# PROA_PINNED_REDIRECTS_V1", (ROOT / "scripts" / name).read_text())

    def test_unix_release_redirects_are_checked_before_each_request(self) -> None:
        definitions = (ROOT / "scripts/install.sh").read_text().rsplit('\nmain "$@"', 1)[0]
        harness = r'''
IS_TTY=
WGET_STRICT_TLS=yes
WGET_PROGRESS=
log_info() { :; }
log_debug() { :; }
log_warn() { :; }
request() {
    printf '%s\n' "$1" >> requests
    case "$1" in
        */start|*/start[?]old) code=302; location="$target" ;;
        */middle) code=307; location=https://release-assets.githubusercontent.com/file ;;
        */loop) code=301; location="$1" ;;
        *) code=200; location=""; printf archive > file ;;
    esac
}
curl() {
    [ "$1" = -q ] || return 2
    case " $* " in *" --location "*) return 2 ;; esac
    for url_arg in "$@"; do :; done
    request "$url_arg"
    printf '%s 7 %s' "$code" "$location"
}
wget() {
    case " $* " in *" --max-redirect=0 "*) ;; *) return 2 ;; esac
    for url_arg in "$@"; do
        case "$url_arg" in --output-file=*) header=${url_arg#*=} ;; esac
    done
    request "$url_arg"
    printf '  HTTP/1.1 %s\n  Location: %s\n' "$code" "$location" > "$header"
    [ "$code" = 200 ] || return 8
}
check_download() {
    target="$2"
    : > requests
    if download_to "$1" file; then result=ok; else result=refused; fi
    if [ "$result" != "$3" ] || [ "$(wc -l < requests)" -ne "$4" ]; then
        echo "$DOWNLOADER $target produced $result" >&2
        cat requests >&2
        exit 1
    fi
}
bridge=https://proa.so/downloads/cli/start
for DOWNLOADER in curl wget; do
    if [ "$DOWNLOADER" = wget ]; then
        check_download 'https://mirror.example/releases/start?old' '?version=1' ok 2
        [ "$(tail -n 1 requests)" = 'https://mirror.example/releases/start?version=1' ]
        check_download https://mirror.example/releases/start file ok 2
        [ "$(tail -n 1 requests)" = https://mirror.example/releases/file ]
    fi
    check_download "$bridge" https://github.com/middle ok 3
    check_download "$bridge" https://PROA.so:443/file ok 2
    check_download "$bridge" https://proa.so/loop refused 5
    check_download https://mirror.example:8443/start https://mirror.example:8443/file ok 2
    check_download https://mirror.example/start https://github.com/file refused 1
    for destination in '' http://proa.so/file https://github.com.example/file \
        https://proa.so:8443/file https://user@github.com/file; do
        check_download "$bridge" "$destination" refused 1
    done
done
'''
        with tempfile.TemporaryDirectory() as directory:
            result = subprocess.run(["sh"], input=definitions + harness, cwd=directory,
                                    capture_output=True, text=True, timeout=20)
            self.assertEqual(result.returncode, 0, result.stderr)

    @unittest.skipUnless(shutil.which("pwsh"), "requires PowerShell")
    def test_windows_release_redirects_for_metadata_and_archives(self) -> None:
        source = (ROOT / "scripts/install.ps1").read_text()
        definitions = source[source.index("function Test-ReleaseRedirect "):
                             source.index("function Get-ResponseStatusText ")]
        harness = r'''
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
function Open-ReleaseResponse {
    param($Uri, $TimeoutSec, $Metadata)
    $script:requests++
    $location = switch ($Uri.AbsolutePath) {
        '/downloads/cli/start' { $script:target }
        '/middle' { 'https://release-assets.githubusercontent.com/file' }
        '/loop' { '/loop' }
        default { '' }
    }
    $code = if ($Uri.AbsolutePath -eq '/file') { 200 } else { 302 }
    $response = [pscustomobject]@{StatusCode=$code; Headers=@{Location=$location}}
    $response | Add-Member ScriptMethod Dispose { $script:closed++ }
    $response | Add-Member ScriptMethod GetResponseStream {
        return [IO.MemoryStream]::new([Text.Encoding]::UTF8.GetBytes('content'))
    }
    return $response
}
function Check-Download($Start, $Destination, $Expected, $Count, $File = '') {
    $script:target = $Destination
    $script:requests = $script:closed = 0
    $ok = $false
    try {
        $response = Invoke-ReleaseRequest $Start 30 $File
        if ($File) { $ok = [IO.File]::ReadAllText($File) -eq 'content' }
        else { $ok = $response.Content -eq 'content' }
    } catch {
        if ($Expected -or $_.Exception.Message -notmatch 'release redirect') { throw }
    }
    if ($Expected -ne $ok -or $Count -ne $script:requests -or $Count -ne $script:closed) {
        throw "Unexpected result for $Destination after $script:requests requests"
    }
}
$bridge = 'https://proa.so/downloads/cli/start'
Check-Download $bridge 'https://github.com/middle' $true 3
Check-Download $bridge '/file' $true 2 (Join-Path $PSScriptRoot 'archive')
Check-Download $bridge '/loop' $false 5
Check-Download 'https://mirror.example:8443/downloads/cli/start' '/file' $true 2
Check-Download 'https://mirror.example/downloads/cli/start' 'https://github.com/file' $false 1
foreach ($target in @('', 'http://proa.so/file', 'https://github.com.example/file',
                      'https://proa.so:8443/file', 'https://user@github.com/file')) {
    Check-Download $bridge $target $false 1
}
'''
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "test.ps1"
            path.write_text(definitions + harness)
            result = subprocess.run(["pwsh", "-NoProfile", "-File", str(path)],
                                    capture_output=True, text=True, timeout=20)
            self.assertEqual(result.returncode, 0, result.stderr)

    @unittest.skipUnless(shutil.which("pwsh"), "requires PowerShell")
    def test_windows_source_install_uses_published_crates(self) -> None:
        # Load the real functions through the parser without running Invoke-Main;
        # Windows PATH/registry operations need not run to exercise Cargo calls.
        harness = r"""
param([string]$Installer)
$tokens = $null; $errors = $null
$ast = [System.Management.Automation.Language.Parser]::ParseFile($Installer, [ref]$tokens, [ref]$errors)
if ($errors.Count) { throw ($errors | Out-String) }
foreach ($name in @('Get-SourceInstallArguments', 'Assert-DedicatedInstallDirectory', 'Install-FromSource')) {
    $definition = $ast.Find({ param($node)
        $node -is [System.Management.Automation.Language.FunctionDefinitionAst] -and $node.Name -eq $name
    }, $true)
    Invoke-Expression $definition.Extent.Text
}
function Get-CargoBinDir { return '/tmp/cargo/bin' }
function Test-CommandExists { return $true }
function Test-EnvFlag { return $false }
function Set-PreviousVersion {}
function Write-LogSection {}
function Write-StepStart {}
function Write-Blank {}
function Write-LogLine {}
function Write-StepOk {}
function Write-KeyValue {}
function Get-DisplayPath { param($Path); return $Path }
function Stop-Install { param($Message); throw $Message }
function Invoke-NativeCommand { param($Program, $Arguments)
    $script:Captured = @($Program) + $Arguments; return 0
}
foreach ($version in @('9.8.7', '')) {
    $null = Install-FromSource '/tmp/cargo/bin' $false $version
    ConvertTo-Json -Compress -InputObject $script:Captured
}
foreach ($version in @(('0.1.1-main.' + ('0' * 40) + '.beta.1'), '0.1.1-main.short')) {
    $script:Captured = $null
    try {
        $null = Install-FromSource '/tmp/cargo/bin' $false $version
        throw 'snapshot source build accepted'
    } catch {
        if ($_.Exception.Message -ne 'main snapshots require a prebuilt archive; choose a published -Version to build from crates.io') { throw }
    }
    if ($null -ne $script:Captured) { throw 'snapshot invoked cargo' }
}
"""
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "test.ps1"
            path.write_text(harness)
            result = subprocess.run(["pwsh", "-NoLogo", "-NoProfile", "-File", str(path),
                                     str(ROOT / "scripts/install.ps1")],
                                    capture_output=True, text=True, timeout=30)
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        actual = [json.loads(line) for line in result.stdout.splitlines()]
        base = ["cargo", "install", "--locked", "proa-cli"]
        self.assertEqual(actual, [
            base + ["--registry", "crates-io", "--version", "=9.8.7"],
            base + ["--registry", "crates-io"],
        ])

    def run_windows_source_install(self, root: Path, target_dir: Path) -> subprocess.CompletedProcess[str]:
        harness = r"""
param([string]$Installer, [string]$TargetDir)
$tokens = $null; $errors = $null
$ast = [System.Management.Automation.Language.Parser]::ParseFile($Installer, [ref]$tokens, [ref]$errors)
if ($errors.Count) { throw ($errors | Out-String) }
foreach ($name in @('Get-SourceInstallArguments', 'Assert-DedicatedInstallDirectory', 'Install-FromSource')) {
    $definition = $ast.Find({ param($node)
        $node -is [System.Management.Automation.Language.FunctionDefinitionAst] -and $node.Name -eq $name
    }, $true)
    Invoke-Expression $definition.Extent.Text
}
function Get-CargoBinDir { return '/tmp/cargo/bin' }
function Test-CommandExists { return $true }
function Test-EnvFlag { return $false }
function Set-PreviousVersion {}
function Write-LogSection {}
function Write-StepStart {}
function Write-Blank {}
function Write-LogLine {}
function Write-StepOk {}
function Write-KeyValue {}
function Get-DisplayPath { param($Path); return $Path }
function Remove-TempDirectory { param($Path); if (Test-Path -LiteralPath $Path) { Remove-Item -Recurse -Force -LiteralPath $Path } }
function Stop-Install { param($Message); throw $Message }
function Publish-ProaBundle { return $false }
function Copy-Binary { param($Source, $Destination); Copy-Item -LiteralPath $Source -Destination $Destination -Force }
function Invoke-NativeCommand { param($Program, $Arguments)
    [Console]::Error.WriteLine('cargo invoked')
    $rootIndex = [Array]::IndexOf($Arguments, '--root')
    if ($rootIndex -lt 0) { throw 'expected --root for explicit -To' }
    $stagedBin = Join-Path $Arguments[$rootIndex + 1] 'bin'
    New-Item -ItemType Directory -Path $stagedBin -Force | Out-Null
    Set-Content -LiteralPath (Join-Path $stagedBin 'proa.exe') -Value 'proa'
    Set-Content -LiteralPath (Join-Path $stagedBin 'cargo-proa.exe') -Value 'cargo-proa'
    return 0
}
$installed = Install-FromSource $TargetDir $true '9.8.7'
Write-Output $installed
"""
        path = root / "test-to.ps1"
        path.write_text(harness)
        return subprocess.run(
            ["pwsh", "-NoLogo", "-NoProfile", "-File", str(path),
             str(ROOT / "scripts/install.ps1"), str(target_dir)],
            capture_output=True, text=True, timeout=30,
        )

    @unittest.skipUnless(shutil.which("pwsh"), "requires PowerShell")
    def test_windows_source_install_honors_explicit_to_directory(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            target_dir = root / "custom-bin"
            result = self.run_windows_source_install(root, target_dir)
            self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
            self.assertEqual(result.stdout.strip(), str(target_dir / "proa.exe"))
            self.assertTrue((target_dir / "proa.exe").is_file())
            self.assertTrue((target_dir / "cargo-proa.exe").is_file())

    @unittest.skipUnless(shutil.which("pwsh"), "requires PowerShell")
    def test_windows_source_install_refuses_shared_to_directory_before_building(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            target_dir = root / "tools"
            target_dir.mkdir()
            (target_dir / "other-tool.exe").write_text("other")
            result = self.run_windows_source_install(root, target_dir)
            self.assertNotEqual(result.returncode, 0, result.stdout + result.stderr)
            self.assertIn("use a dedicated Proa install directory", result.stderr)
            self.assertNotIn("cargo invoked", result.stderr)
            self.assertFalse((target_dir / "proa.exe").exists())

    def test_unix_installer_rejects_opposing_source_modes(self) -> None:
        result = subprocess.run(
            [
                "sh",
                str(ROOT / "scripts/install.sh"),
                "--build-from-source",
                "--prebuilt-only",
            ],
            check=False,
            capture_output=True,
            text=True,
            timeout=10,
            env={**os.environ, "PROA_LOG": "off", "NO_COLOR": "1"},
        )
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("--build-from-source and --prebuilt-only cannot be combined", result.stderr)

    @unittest.skipUnless(shutil.which("pwsh"), "PowerShell is not installed")
    def test_windows_help_documents_fail_closed_ci_mode(self) -> None:
        result = subprocess.run(
            [
                "pwsh",
                "-NoLogo",
                "-NoProfile",
                "-File",
                str(ROOT / "scripts/install.ps1"),
                "-Help",
            ],
            check=True,
            capture_output=True,
            text=True,
            timeout=20,
            env={**os.environ, "PROA_LOG": "off"},
        )
        self.assertIn("-PrebuiltOnly", result.stdout)
        self.assertIn("PROA_PREBUILT_ONLY", result.stdout)

    @unittest.skipUnless(
        shutil.which("pwsh") and os.name == "nt", "requires Windows PowerShell"
    )
    def test_windows_installer_rejects_opposing_source_modes(self) -> None:
        result = subprocess.run(
            [
                "pwsh",
                "-NoLogo",
                "-NoProfile",
                "-File",
                str(ROOT / "scripts/install.ps1"),
                "-BuildFromSource",
                "-PrebuiltOnly",
            ],
            check=False,
            capture_output=True,
            text=True,
            timeout=20,
            env={**os.environ, "PROA_LOG": "off", "NO_COLOR": "1"},
        )
        self.assertNotEqual(result.returncode, 0)
        self.assertIn(
            "-BuildFromSource and -PrebuiltOnly cannot be combined",
            result.stdout + result.stderr,
        )


if __name__ == "__main__":
    unittest.main()
