#!/usr/bin/env python3
# Copyright Proa Labs, Inc.
# SPDX-License-Identifier: Apache-2.0

"""Regression coverage for affected-package selection and Rust CI commands."""

import json
import os
import shutil
import subprocess
import sys
import tempfile
import unittest
from collections import Counter
from pathlib import Path
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parent))
import benchmark_rust_ci as bench
from rust_ci import ROOT, affected, commands, main, make_plan, source_timestamps


def package(name, folder, dependencies=(), kinds=("lib", "test")):
    return {
        "name": name,
        "manifest_path": f"/repo/{folder}/Cargo.toml",
        "dependencies": [
            {"name": d, "path": f"/repo/{d}", "kind": kind} for d, kind in dependencies
        ],
        "targets": [{"kind": [kind]} for kind in kinds],
    }


def metadata():
    return {
        "workspace_root": "/repo",
        "target_directory": "/repo/target",
        "build_directory": "/build",
        "packages": [
            package("proa_core", "proa_core"),
            package(
                "proa_macros",
                "proa_macros",
                [("proa_core", "dev")],
                ("proc-macro", "test"),
            ),
            package("proa_source_tools", "proa_source_tools"),
            package(
                "proa-cli",
                "proa_cli",
                [("proa_macros", "dev"), ("proa_source_tools", None)],
            ),
            package("proa_og", "proa_og"),
            package(
                "proa_framework_axum",
                "proa_framework/proa_framework_axum",
                [("proa_core", "build")],
            ),
            package(
                "mcp-incident-desk", "examples/mcp-incident-desk", [("proa_core", None)]
            ),
            package("proa_marketing", "proa_marketing", [("proa_core", None)]),
        ],
    }


class RustSelectionTests(unittest.TestCase):
    def test_leaf_edit_does_not_select_unrelated_tests(self):
        self.assertEqual(affected(metadata(), ["proa_og/src/lib.rs"]), {"proa_og"})
        self.assertEqual(affected(metadata(), ["proa_cli/src/main.rs"]), {"proa-cli"})

    def test_build_dev_and_runtime_input_dependents_are_transitive(self):
        selected = affected(metadata(), ["proa_core/src/lib.rs"])
        self.assertEqual(
            selected, {p["name"] for p in metadata()["packages"]} - {"proa_og"}
        )
        for path in [
            "proa_macros/tests/content_coverage.rs",
            "examples/mcp-incident-desk/src/lib.rs",
        ]:
            self.assertTrue(
                {"proa_source_tools", "proa-cli"} <= affected(metadata(), [path])
            )

    def test_nested_builds_and_sibling_source_reads_select_their_test_consumers(self):
        graph = metadata()
        graph["packages"].extend(
            [
                package("rsjs", "rsjs"),
                package("rsjs_transport", "rsjs_transport"),
                package("proa_docs", "proa_docs/proa_docs"),
                package("proa_docs_build", "proa_docs/proa_docs_build"),
            ]
        )
        for path in (
            "proa_core/src/lib.rs",
            "proa_macros/src/lib.rs",
            "rsjs/src/lib.rs",
        ):
            self.assertIn("rsjs_transport", affected(graph, [path]))
        self.assertIn(
            "proa_docs_build", affected(graph, ["proa_docs/proa_docs/src/icons.rs"])
        )

    def test_nested_grouped_crate_and_non_rust_fixture_ownership(self):
        self.assertEqual(
            affected(
                metadata(),
                ["proa_framework/proa_framework_axum/tests/golden/home.html"],
            ),
            {"proa_framework_axum"},
        )
        self.assertIn(
            "proa_macros", affected(metadata(), ["proa_macros/tests/ui/fail.stderr"])
        )

    def test_unknown_shared_inputs_and_empty_listing_run_everything(self):
        for paths in [
            [],
            ["Cargo.lock"],
            ["proa_core/Cargo.toml"],
            ["rust-toolchain.toml"],
            [".github/workflows/ci.yml"],
            ["scripts/rust_ci.py"],
            ["docs/guide.md"],
            ["proa_og/../proa_core/src/lib.rs"],
            ["deleted_crate/src/lib.rs"],
            ["proa_og/src/lib.rs", "unknown/file"],
        ]:
            with self.subTest(paths=paths):
                self.assertIsNone(affected(metadata(), paths))

    def test_quickstart_document_also_selects_cli(self):
        self.assertEqual(
            affected(metadata(), ["proa_marketing/src/docs/index.mdx"]),
            {"proa_marketing", "proa-cli"},
        )

    def test_dependency_cycles_terminate(self):
        graph = metadata()
        graph["packages"][0]["dependencies"].append(
            {"name": "proa_macros", "path": "/repo/proa_macros", "kind": "dev"}
        )
        self.assertIn("proa_core", affected(graph, ["proa_macros/src/lib.rs"]))

    def test_api_failure_falls_back_to_full_validation(self):
        with tempfile.TemporaryDirectory() as raw:
            plan = Path(raw) / "plan.json"
            env = {
                "GITHUB_EVENT_NAME": "pull_request",
                "GITHUB_REPOSITORY": "test/proa",
                "PR_NUMBER": "1",
                "GITHUB_TOKEN": "fixture",
            }
            with (
                patch.dict(os.environ, env),
                patch("sys.argv", ["rust_ci.py", "plan", "--plan", str(plan)]),
                patch(
                    "rust_ci.changed_files", side_effect=RuntimeError("API unavailable")
                ),
                patch(
                    "rust_ci.subprocess.check_output",
                    return_value=json.dumps(metadata()).encode(),
                ),
            ):
                main()
            self.assertTrue(json.loads(plan.read_text())["full"])

    def test_selected_commands_keep_existing_exclusions_and_docs(self):
        plan = make_plan(metadata(), None)
        library = commands("libraries", plan)[0]
        integration = commands("integration", plan)
        self.assertEqual(library[library.index("proa_marketing") - 1], "--exclude")
        self.assertEqual(
            integration[0][integration[0].index("proa-cli") - 1], "--exclude"
        )
        self.assertIn("--workspace", library)
        self.assertIn("--doc", integration[1])
        default, all_features = commands("clippy", plan)
        self.assertEqual(default[-4:], ["--all-targets", "--", "-D", "warnings"])
        self.assertEqual(
            all_features, default[:-3] + ["--all-features", "--", "-D", "warnings"]
        )

    def test_leaf_selection_does_not_run_core_docs_or_feature_matrix(self):
        plan = make_plan(metadata(), ["proa_og/src/lib.rs"])
        self.assertEqual(commands("features", plan), [])
        self.assertEqual(len(commands("integration", plan)), 1)
        self.assertNotIn("--doc", commands("integration", plan)[0])
        self.assertNotIn("--features", commands("integration", plan)[0])
        for command in commands("clippy", plan):
            self.assertEqual(command.count("-p"), 1)
            self.assertEqual(command[command.index("-p") + 1], "proa_og")


class RunnerBenchmarkTests(unittest.TestCase):
    def test_inventory_includes_binary_and_ignored_status_but_not_trybuild_output(self):
        binaries = {ROOT / "one": "a", ROOT / "two": "b"}
        log = """     Running unittests src/lib.rs (one)
test tests/ui/pass.rs ... ok
test shared - should panic ... ok
test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out;
     Running unittests src/lib.rs (two)
test shared ... ignored, needs a fixture
test result: ok. 0 passed; 0 failed; 1 ignored; 0 measured; 0 filtered out;
"""
        with tempfile.TemporaryDirectory() as temp:
            report = Path(temp) / "results.xml"
            report.write_text(
                '<testsuites tests="2" failures="0" errors="0">'
                '<testsuite name="b"><testcase name="shared"><skipped/></testcase></testsuite>'
                '<testsuite name="a"><testcase name="shared"/></testsuite></testsuites>'
            )
            expected = Counter(
                {("a", "shared", "ok"): 1, ("b", "shared", "ignored"): 1}
            )
            self.assertEqual(bench.cargo_cases(log, binaries), expected)
            self.assertEqual(bench.nextest_cases(report), expected)
            with self.assertRaises(ValueError):
                bench.cargo_cases(log.replace("1 passed", "2 passed"), binaries)
            with self.assertRaises(ValueError):
                bench.cargo_cases(log.rsplit("test result:", 1)[0], binaries)
            report.write_text(report.read_text().replace('tests="2"', 'tests="3"'))
            with self.assertRaises(ValueError):
                bench.nextest_cases(report)

    def test_nextest_preserves_ci_graph_and_times_standalone_and_doc_commands(self):
        plan = make_plan(metadata(), None)
        phases = bench.phases(plan)
        integration, docs = commands("integration", plan)
        binaries = {
            ROOT / "latency": "proa_og::bench_latency",
            ROOT / "render": "proa_og::render_test",
        }

        def timed(command, log, threads):
            self.assertEqual(threads, 8)
            if command[:3] == ["cargo", "nextest", "run"]:
                start = command.index("--locked")
                self.assertEqual(
                    command[start : command.index("--filterset")], integration[2:]
                )
                self.assertEqual(command[command.index("--test-threads") + 1], "8")
                self.assertEqual(command[command.index("--retries") + 1], "0")
                for name in binaries.values():
                    self.assertIn(name, command[-1])
                log.with_suffix(".xml").write_text(
                    '<testsuites tests="1" failures="0" errors="0">'
                    '<testsuite name="a::b"><testcase name="c"/></testsuite></testsuites>'
                )
                return 7
            if command == docs:
                log.write_text(
                    "   Doc-tests proa_core\ntest src/lib.rs (line 1) ... ok\n"
                    "test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out;\n"
                )
                return 2
            self.assertEqual(
                command,
                integration[:-2] + ["--test", "bench_latency", "--test", "render_test"],
            )
            log.write_text(
                "Running tests/bench_latency.rs (latency)\nRunning tests/render_test.rs (render)\n"
            )
            return 3

        with tempfile.TemporaryDirectory() as temp, patch.object(bench, "timed", timed):
            cases, seconds = bench.run_phase(
                Path(temp), "integration", phases["integration"], binaries, "nextest", 8
            )
            self.assertEqual(seconds, 10)
            self.assertEqual(cases.total(), 3)
            for name in binaries.values():
                self.assertEqual(cases[name, "main", "exit-0"], 1)
            _, seconds = bench.run_phase(
                Path(temp), "doctests", phases["doctests"], {}, "nextest", 8
            )
            self.assertEqual(seconds, 2)

    def test_different_test_with_same_count_rejects_the_sample(self):
        def phase(folder, *args):
            name = "original" if folder.name == "warmup" else "replacement"
            return Counter({("a", name, "ok"): 1}), 1

        with (
            tempfile.TemporaryDirectory() as temp,
            patch.object(bench, "capture", return_value=json.dumps(metadata())),
            patch.object(bench, "discover", return_value={}),
            patch.object(bench, "run_phase", phase),
        ):
            output = Path(temp) / "benchmark"
            with self.assertRaisesRegex(ValueError, "coverage mismatch"):
                bench.benchmark(output, [4], 1)
            self.assertFalse((output / "samples.json").exists())

    def test_every_thread_count_gets_a_paired_reversed_second_round(self):
        matrix = list(bench.schedule([4, 8, 12], 2))
        first = [(r, n) for i, r, n in matrix if i == 1]
        self.assertCountEqual(
            first, [(r, n) for n in (4, 8, 12) for r in ("cargo", "nextest")]
        )
        self.assertEqual(first[::-1], [(r, n) for i, r, n in matrix if i == 2])

    def test_records_resolved_paths_and_only_selected_build_settings(self):
        settings = {
            "RUSTC_WRAPPER": "sccache",
            "RUSTFLAGS": "-C opt-level=1",
            "CARGO_TARGET_DIR": "target",
            "RUSTC_WORKSPACE_WRAPPER": "/bin/example",
        }
        with (
            tempfile.TemporaryDirectory() as temp,
            patch.dict(os.environ, settings | {"UNRELATED": "private"}, clear=True),
            patch.object(bench, "capture", return_value=json.dumps(metadata())),
            patch.object(bench, "discover", return_value={}),
            patch.object(
                bench, "run_phase", return_value=(Counter({("a", "case", "ok"): 1}), 1)
            ),
        ):
            output = Path(temp) / "results"
            bench.benchmark(output, [4], 1)
            data = json.loads((output / "environment.json").read_text())
            self.assertEqual(data["target_directory"], "/repo/target")
            self.assertEqual(data["build_directory"], "/build")
            self.assertEqual({k: v for k, v in data["env"].items() if v}, settings)


class CargoFreshnessTests(unittest.TestCase):
    def test_unchanged_sources_stay_fresh_but_dependency_edits_rebuild(self):
        with tempfile.TemporaryDirectory() as raw:
            root = Path(raw)
            shutil.copy2(ROOT / "rust-toolchain.toml", root / "rust-toolchain.toml")
            (root / "Cargo.toml").write_text(
                '[workspace]\nmembers = ["dep", "app"]\nresolver = "2"\n'
            )
            (root / ".gitignore").write_text("/target/\n")
            for name in ("dep", "app"):
                (root / name / "src").mkdir(parents=True)
                manifest = (
                    f'[package]\nname = "{name}"\nversion = "0.1.0"\nedition = "2021"\n'
                )
                if name == "app":
                    manifest += '[dependencies]\ndep = { path = "../dep" }\n'
                (root / name / "Cargo.toml").write_text(manifest)
            source = root / "dep/src/lib.rs"
            source.write_text("pub fn value() -> u32 { 1 }\n")
            (root / "app/src/main.rs").write_text(
                'fn main() { println!("{}", dep::value()); }\n'
            )
            environment = dict(
                os.environ, CARGO_TARGET_DIR=str(root / "target"), CARGO_INCREMENTAL="0"
            )

            def build():
                result = subprocess.run(
                    ["cargo", "build", "--offline", "--message-format=json"],
                    cwd=root,
                    env=environment,
                    capture_output=True,
                    text=True,
                    check=True,
                )
                messages = [json.loads(line) for line in result.stdout.splitlines()]
                return {
                    message["target"]["name"]: message["fresh"]
                    for message in messages
                    if message["reason"] == "compiler-artifact"
                }

            self.assertFalse(build()["dep"])
            subprocess.run(["git", "init", "--quiet"], cwd=root, check=True)
            subprocess.run(["git", "add", "."], cwd=root, check=True)
            state = root / "target/source-state.json"
            with patch("rust_ci.ROOT", root):
                source_timestamps(state, restore=False)
                before = source.stat().st_mtime_ns
                os.utime(source, ns=(before + 2_000_000_000, before + 2_000_000_000))
                source_timestamps(state, restore=True)
                self.assertEqual(source.stat().st_mtime_ns, before)
                self.assertTrue(
                    all(build().values()),
                    "unchanged dependencies and app must stay fresh",
                )
                source.write_text("pub fn value() -> u32 { 2 }\n")
                changed = source.stat().st_mtime_ns
                source_timestamps(state, restore=True)
                self.assertEqual(source.stat().st_mtime_ns, changed)
                self.assertFalse(build()["dep"], "changed dependencies must rebuild")
                binary = root / "target/debug/app"
                self.assertEqual(
                    subprocess.check_output([str(binary)], text=True).strip(), "2"
                )
                source_timestamps(state, restore=False)
                # Simulate another checkout plus a newly tracked source. Even
                # unchanged files must retain fresh mtimes in this case.
                before = source.stat().st_mtime_ns
                os.utime(source, ns=(before + 2_000_000_000, before + 2_000_000_000))
                (root / "dep/src/new.rs").write_text("// new module-resolution input\n")
                subprocess.run(["git", "add", "."], cwd=root, check=True)
                source_timestamps(state, restore=True)
                self.assertNotEqual(source.stat().st_mtime_ns, before)


if __name__ == "__main__":
    unittest.main()
