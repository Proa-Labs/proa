#!/usr/bin/env python3
# Copyright Proa Labs, Inc.
# SPDX-License-Identifier: Apache-2.0

from contextlib import chdir, redirect_stderr, redirect_stdout
import io
import os
from pathlib import Path
import subprocess
import tempfile
import tomllib
import unittest
from unittest.mock import call, patch

from check_registry_install import generate_additions, main, registry_environment, registry_metadata


class RegistryEnvironmentTests(unittest.TestCase):
    def test_external_project_uses_checkout_toolchain(self):
        pin = Path(__file__).resolve().parents[1] / "rust-toolchain.toml"
        expected = tomllib.loads(pin.read_text())["toolchain"]["channel"]
        with tempfile.TemporaryDirectory() as directory, patch.dict(os.environ, clear=True):
            work = Path(directory)
            (work / "rust-toolchain.toml").write_text('[toolchain]\nchannel = "1.95.0"\n')
            with chdir(work):
                self.assertEqual(registry_environment(work)["RUSTUP_TOOLCHAIN"], expected)

    def test_explicit_toolchain_is_preserved(self):
        with tempfile.TemporaryDirectory() as directory, patch.dict(os.environ, RUSTUP_TOOLCHAIN="nightly"):
            self.assertEqual(registry_environment(Path(directory))["RUSTUP_TOOLCHAIN"], "nightly")


class SnapshotStarterTests(unittest.TestCase):
    def test_check_only_compiles_all_unmodified_starters_from_the_registry(self):
        package = {"name": "proa", "source": "registry+https://github.com/rust-lang/crates.io-index"}
        with (
            tempfile.TemporaryDirectory() as directory,
            patch("sys.argv", ["check_registry_install.py", "--cli", "proa",
                               "--work-dir", directory, "--check-only"]),
            patch("check_registry_install.registry_metadata", return_value={"packages": [package]}),
            patch("check_registry_install.run") as run,
            patch("check_registry_install.generate_additions") as additions,
            patch("check_registry_install.inject_first_island") as island,
            redirect_stdout(io.StringIO()),
        ):
            main()
        additions.assert_not_called()
        island.assert_not_called()
        projects = [args[1].name for args, _ in run.call_args_list
                    if args[0] == ["cargo", "check", "--locked", "--all-targets"]]
        self.assertCountEqual(projects, [f"registry-smoke-{name}" for name in
                                         ("minimal", "app", "marketing", "docs", "origin")])


class GeneratedProjectTests(unittest.TestCase):
    def test_acceptance_uses_the_selected_cli_router(self):
        with tempfile.TemporaryDirectory() as directory, patch("check_registry_install.run") as run:
            project = Path(directory)

            def commands(template):
                run.reset_mock()
                generate_additions(Path("proa"), project, {}, template)
                return [args[0][2:-2] for args, _ in run.call_args_list
                        if args[0][2] in ("page", "endpoint")]

            # Older ORIGIN used a custom router. The other old starters
            # have page generation but no app layout or endpoint mounting.
            self.assertEqual(commands("origin"), [])
            self.assertEqual(commands("minimal"), [["page", "/generated"]])

            (project / "src/app").mkdir(parents=True)
            (project / "src/app/mod.rs").touch()
            additions = commands("origin")
            self.assertIn(["page", "/generated", "--layout", "generated-section"], additions)
            self.assertIn(["endpoint", "/api/generated", "--method", "post", "--response", "json"],
                          additions)


class RegistryMetadataTests(unittest.TestCase):
    def setUp(self):
        self.run = self.enterContext(patch("check_registry_install.subprocess.run"))
        self.sleep = self.enterContext(patch("check_registry_install.time.sleep"))
        self.enterContext(redirect_stderr(io.StringIO()))
        self.enterContext(redirect_stdout(io.StringIO()))

    def test_missing_proa_versions_retry_only_dependency_resolution(self):
        for message in (
            'error: failed to select a version for the requirement `proa = "^0.4.0"`',
            'error: no matching package named `proa` found',
            'error: failed to select a version for the requirement `proa_core = "^0.4.0"`',
            'error: no matching package named `proa_html_policy` found',
            'error: no matching package named `rsjs` found',
        ):
            with self.subTest(message=message):
                self.run.reset_mock()
                self.sleep.reset_mock()
                self.run.side_effect = [
                    subprocess.CompletedProcess([], 101, "", message),
                    subprocess.CompletedProcess([], 0, '{"packages": []}', ""),
                ]
                self.assertEqual(registry_metadata(Path("site"), {}), {"packages": []})
                self.assertEqual(self.run.call_count, 2)
                self.assertEqual(self.run.call_args.args[0],
                                 ["cargo", "metadata", "--format-version", "1"])
                self.sleep.assert_called_once_with(5)

    def test_unavailable_version_stops_after_three_attempts(self):
        self.run.return_value = subprocess.CompletedProcess(
            [], 101, "", 'error: no matching package named `proa_core` found')
        with self.assertRaises(subprocess.CalledProcessError):
            registry_metadata(Path("site"), {})
        self.assertEqual(self.run.call_count, 3)
        self.assertEqual(self.sleep.call_args_list, [call(5), call(10)])

    def test_other_resolution_failures_stop_without_retrying(self):
        for message in (
            'error: failed to select a version for `proa_core`: feature does not exist',
            'error: no matching package named `unrelated_dependency` found',
            'error: no matching package named `proactive` found',
            'error: failed to download from the registry',
        ):
            with self.subTest(message=message):
                self.run.reset_mock()
                self.run.return_value = subprocess.CompletedProcess([], 101, "", message)
                with self.assertRaises(subprocess.CalledProcessError):
                    registry_metadata(Path("site"), {})
                self.run.assert_called_once()
                self.sleep.assert_not_called()


if __name__ == "__main__":
    unittest.main()
