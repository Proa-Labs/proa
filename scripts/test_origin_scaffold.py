#!/usr/bin/env python3
# Copyright Proa Labs, Inc.
# SPDX-License-Identifier: Apache-2.0

import os
from pathlib import Path
import tomllib
import unittest
from unittest.mock import DEFAULT, patch

from check_origin_scaffold import first_island_acceptance, main, origin_acceptance, workspace_manifest


class ScaffoldSelectionTests(unittest.TestCase):
    def test_direct_invocation_runs_all_starters_and_shards_run_one(self):
        for args, expected in (
            ([], ["origin", "marketing", "first-island"]),
            (["--app", "origin", "--dev-bundle"], ["origin"]),
            (["--app", "origin"], ["origin"]),
            (["--app", "origin", "--origin-only", "bundle"], ["origin"]),
            (["--app", "origin", "--origin-only", "tests"], ["origin"]),
            (["--app", "marketing"], ["marketing"]),
            (["--app", "first-island"], ["first-island"]),
        ):
            with (
                self.subTest(args=args),
                patch("check_origin_scaffold.subprocess.check_output", return_value='{"packages": []}'),
                patch.multiple("check_origin_scaffold", origin_acceptance=DEFAULT,
                               marketing_acceptance=DEFAULT, first_island_acceptance=DEFAULT) as checks,
            ):
                main(["--cli", "proa", *args])
                for name, check in checks.items():
                    app = name.removesuffix("_acceptance").replace("_", "-")
                    self.assertEqual(check.call_count, int(app in expected))
                if "origin" in expected:
                    options = checks["origin_acceptance"].call_args.kwargs
                    self.assertEqual(options["dev_bundle"], "--dev-bundle" in args)
                    self.assertEqual(options["origin_only"],
                                     args[-1] if "--origin-only" in args else None)

    def test_origin_split_covers_the_same_tests_and_optimized_export_once(self):
        def operations(part):
            events = []

            def record(command, *_):
                if command[1] == "test":
                    events.append(command)

            def export(*args, dev_bundle):
                events.append(("export", dev_bundle))

            with (
                patch("check_origin_scaffold.run", side_effect=record),
                patch("check_origin_scaffold.use_workspace"),
                patch("check_origin_scaffold.shutil.copy2"),
                patch("check_origin_scaffold.shutil.copytree"),
                patch("check_origin_scaffold.generate_additions"),
                patch("check_origin_scaffold.bundle_acceptance", side_effect=export),
            ):
                origin_acceptance("proa", Path("work"), {}, {}, {},
                                  dev_bundle=False, origin_only=part)
            return events

        complete = operations(None)
        tests = operations("tests")
        bundle = operations("bundle")
        self.assertEqual(bundle, [("export", False)])
        self.assertEqual(tests, [
            ["cargo", "test", "--locked", "--lib"],
            ["proa", "test", "--root", Path("work/origin-atlas"), "--locked", "--test", "atlas"],
        ])
        self.assertEqual(complete, [tests[0], *bundle, tests[1]])


class FirstIslandTests(unittest.TestCase):
    def test_binary_gets_its_own_descriptor_snapshot_before_integration_tests(self):
        work = Path("work")
        project = work / "first-island"
        artifact = work / ("first-island-server.exe" if os.name == "nt" else "first-island-server")
        with (
            patch("check_origin_scaffold.use_workspace"),
            patch("check_origin_scaffold.inject_first_island"),
            patch("check_origin_scaffold.smoke_http") as smoke,
            patch("check_origin_scaffold.run") as run,
        ):
            first_island_acceptance("proa", work, {}, {}, {})

        smoke.assert_called_once_with(artifact, project, {}, "app", generated_routes=False)
        commands = [call.args[0] for call in run.call_args_list if call.args[1] == project]
        self.assertEqual(commands, [
            ["cargo", "tree", "--offline", "--depth", "0"],
            ["proa", "check", "--root", project, "--locked"],
            ["proa", "build", "--root", project, "--locked", "--profile", "dev",
             "--artifact-out", artifact],
            ["proa", "test", "--root", project, "--locked"],
        ])


class WorkspaceManifestTests(unittest.TestCase):
    def test_repeated_dependencies_keep_each_sections_options(self):
        source = '''[package]
name = "example"
version = "0.1.0"
[dependencies]
proa_core = { version = "0.4.0", features = ["html-to-markdown"] }
reqwest = { version = "0.12", features = ["json"] }
[build-dependencies]
proa_core = { version = "0.4.0", default-features = false }
[dev-dependencies]
proa_core = { version = "0.4.0", features = ["fragment-ast"] }
reqwest = { version = "0.12", features = ["blocking"] }
'''
        package_path = Path("/workspace/proa_core")
        manifest = tomllib.loads(workspace_manifest(
            source,
            {"proa_core": package_path},
            {"reqwest": {"version": "0.12.24", "default-features": False,
                         "features": ["rustls-tls"]}},
        ))
        self.assertEqual(manifest["dependencies"]["proa_core"],
                         {"path": str(package_path), "features": ["html-to-markdown"]})
        self.assertEqual(manifest["build-dependencies"]["proa_core"],
                         {"path": str(package_path), "default-features": False})
        self.assertEqual(manifest["dev-dependencies"]["proa_core"],
                         {"path": str(package_path), "features": ["fragment-ast"]})
        self.assertEqual(manifest["dependencies"]["reqwest"],
                         {"version": "0.12.24", "default-features": False,
                          "features": ["json", "rustls-tls"]})
        self.assertEqual(manifest["dev-dependencies"]["reqwest"],
                         {"version": "0.12.24", "default-features": False,
                          "features": ["blocking", "rustls-tls"]})


if __name__ == "__main__":
    unittest.main()
