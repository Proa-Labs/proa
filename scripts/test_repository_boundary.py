#!/usr/bin/env python3
# Copyright Proa Labs, Inc.
# SPDX-License-Identifier: Apache-2.0

"""Exercise the public/private boundary with isolated Git repositories."""

from __future__ import annotations

import contextlib
import io
import json
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))

from scripts import check_repository_boundary as boundary  # noqa: E402


class RepositoryBoundary(unittest.TestCase):
    def setUp(self) -> None:
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name).resolve()
        self.git("init", "--quiet")
        self.write(".gitignore", ".local/\n")
        self.write("docs/README.md", "[Guide](guide.md)\n")
        self.write("docs/guide.md", "# Current guide\n")
        self.write(".local/knowledge-base/notes.md", "Private fixture contents\n")
        self.git("add", "--", ".gitignore", "docs")
        self.root_patch = patch.object(boundary, "REPO_ROOT", self.root)
        self.root_patch.start()
        self.addCleanup(self.root_patch.stop)

    def git(self, *args: str) -> None:
        subprocess.run(
            ["git", *args], cwd=self.root, check=True, capture_output=True
        )

    def write(self, relative: str, contents: str | bytes) -> None:
        path = self.root / relative
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(contents.encode() if isinstance(contents, str) else contents)

    def check(self) -> tuple[int, str]:
        output = io.StringIO()
        with contextlib.redirect_stdout(output), contextlib.redirect_stderr(output):
            status = boundary.main()
        return status, output.getvalue()

    def test_ignored_notes_do_not_enter_public_inventory(self) -> None:
        self.assertFalse(any(boundary.is_local_only(p) for p in boundary.candidate_files()))
        status, output = self.check()
        self.assertEqual(status, 0, output)

    def test_forced_git_add_of_binary_private_file_is_rejected(self) -> None:
        self.write(".local/knowledge-base/attachment.bin", b"\x00private payload")
        self.git("add", "--force", "--", ".local/knowledge-base/attachment.bin")
        status, output = self.check()
        self.assertEqual(status, 1)
        self.assertIn("local-only content must not be tracked", output)
        self.assertNotIn("private payload", output)

    def test_public_symlinks_to_private_content_are_rejected(self) -> None:
        for target in ("notes.md", "missing.md"):
            with self.subTest(target=target):
                link = self.root / "docs/leak.md"
                link.symlink_to(f"../.local/knowledge-base/{target}")
                status, output = self.check()
                self.assertEqual(status, 1)
                self.assertIn("symlink targets local-only content", output)
                link.unlink()

    def test_rust_cannot_embed_ignored_notes(self) -> None:
        self.write(
            "src/lib.rs",
            'const NOTES: &[u8] = include_bytes!("../.local/knowledge-base/notes.md");\n',
        )
        status, output = self.check()
        self.assertEqual(status, 1)
        self.assertIn("include path", output)
        self.assertIn("targets local-only content", output)

    def test_generated_rust_includes_resolve_in_the_generated_project(self) -> None:
        self.write(
            "src/lib.rs",
            'const GENERATED: &str = r#"\n'
            'const SVG: &str = include_str!("public/icon.svg");\n'
            '"#;\n'
            'const GUIDE: &str = include_str!("../docs/missing.md");\n',
        )
        status, output = self.check()
        self.assertEqual(status, 1, output)
        self.assertIn("src/lib.rs:4: include path '../docs/missing.md' is missing", output)
        self.assertNotIn("public/icon.svg", output)

    def test_public_markdown_cannot_link_to_private_notes(self) -> None:
        self.write("docs/guide.md", "[Notes](../.local/knowledge-base/notes.md)\n")
        status, output = self.check()
        self.assertEqual(status, 1)
        self.assertIn("local documentation link", output)
        self.assertIn("targets local-only content", output)

    def test_marketing_articles_resolve_public_assets_from_the_app_root(self) -> None:
        self.write("proa_marketing/public/images/chart.svg", "<svg/>")
        self.write("proa_marketing/public/blog/demo.mp4", b"\x00video")
        self.write(
            "proa_marketing/src/docs/framework/guide.mdx",
            "![Chart](public/images/chart.svg?size=large#results)\n[More](more.md)\n",
        )
        self.write("proa_marketing/src/docs/framework/more.md", "# More\n")
        self.write("proa_marketing/src/blog/post.mdx", "[Watch](public/blog/demo.mp4)\n")
        status, output = self.check()
        self.assertEqual(status, 0, output)

    def test_marketing_public_links_still_require_a_published_file(self) -> None:
        self.write("proa_marketing/public/diagram.svg", "<svg/>")
        self.write("proa_marketing/src/blog/public/missing.svg", "<svg/>")
        self.write(
            "proa_marketing/src/blog/post.mdx",
            "![Missing](public/missing.svg)\n[Outside](public/../src/blog/post.mdx)\n",
        )
        self.write("docs/guide.md", "![Unrelated](public/diagram.svg)\n")
        status, output = self.check()
        self.assertEqual(status, 1, output)
        self.assertIn(
            "post.mdx:1: local documentation link 'public/missing.svg' is missing", output
        )
        self.assertIn(
            "post.mdx:2: local documentation link 'public/../src/blog/post.mdx' escapes",
            output,
        )
        self.assertIn(
            "docs/guide.md:1: local documentation link 'public/diagram.svg' is missing",
            output,
        )

    def test_cargo_cannot_depend_on_local_only_paths(self) -> None:
        self.write(
            "Cargo.toml",
            '[workspace]\nmembers = [".local/private-crate"]\n'
            '[workspace.dependencies]\nprivate = { path = ".local/private-crate" }\n',
        )
        status, output = self.check()
        self.assertEqual(status, 1)
        self.assertIn("dependency 'private' targets local-only content", output)
        self.assertIn("workspace member targets local-only content", output)

    def node_project(self, **overrides: object) -> None:
        manifest = {"private": True, "packageManager": "pnpm@9.15.2"} | overrides
        self.write("apps/demo/package.json", json.dumps(manifest))
        self.write("apps/demo/pnpm-lock.yaml", "lockfileVersion: '9.0'\n")

    def test_nested_pnpm_project_is_allowed(self) -> None:
        self.node_project(scripts={"test": "pnpm exec node --test"})
        status, output = self.check()
        self.assertEqual(status, 0, output)

    def test_nested_projects_require_pinned_pnpm_and_a_lockfile(self) -> None:
        self.node_project(packageManager="pnpm@latest")
        (self.root / "apps/demo/pnpm-lock.yaml").unlink()
        status, output = self.check()
        self.assertEqual(status, 1)
        self.assertIn("packageManager must pin an exact pnpm version", output)
        self.assertIn("require a checked-in pnpm-lock.yaml", output)

    def test_nested_projects_cannot_use_another_package_manager(self) -> None:
        for manager in ("npm@10.9.9", "yarn@4.0.0", "bun@1.3.10"):
            with self.subTest(manager=manager):
                self.node_project(packageManager=manager)
                status, output = self.check()
                self.assertEqual(status, 1)
                self.assertIn("packageManager must pin an exact pnpm version", output)

    def test_competing_lockfiles_are_rejected_in_nested_projects(self) -> None:
        self.node_project()
        for name in ("package-lock.json", "npm-shrinkwrap.json", "yarn.lock", "bun.lockb", "bun.lock"):
            with self.subTest(name=name):
                self.write(f"apps/demo/{name}", "fixture")
                status, output = self.check()
                self.assertEqual(status, 1)
                self.assertIn(f"apps/demo/{name}: JavaScript projects use pnpm", output)
                (self.root / f"apps/demo/{name}").unlink()

    def test_package_scripts_cannot_bypass_pnpm(self) -> None:
        for command in ("npm ci", "npx playwright test", "yarn test"):
            with self.subTest(command=command):
                self.node_project(scripts={"test": command})
                status, output = self.check()
                self.assertEqual(status, 1)
                self.assertIn("script 'test' must use pnpm", output)

    def test_nested_package_can_share_a_pnpm_workspace_lock(self) -> None:
        self.node_project()
        (self.root / "apps/demo/pnpm-lock.yaml").unlink()
        self.write("pnpm-workspace.yaml", "packages: ['apps/*']\n")
        self.write("pnpm-lock.yaml", "lockfileVersion: '9.0'\n")
        status, output = self.check()
        self.assertEqual(status, 0, output)


if __name__ == "__main__":
    unittest.main()
