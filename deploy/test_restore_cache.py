# Copyright Proa Labs, Inc.
# SPDX-License-Identifier: Apache-2.0

import os
from pathlib import Path
import subprocess
import tempfile
import unittest


RESTORE = Path(__file__).resolve().parent / "marketing" / "restore-cache.sh"
ARCHIVE = "gs://test-cache/cache.tar.zst#123"


class CacheRestoreTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.cache = self.root / "cache"
        self.cache.mkdir()
        self.trees = ("source", "target", "cargo")
        for tree in self.trees:
            (self.root / tree).mkdir()
        (self.root / "source" / "app.rs").write_text("source fixture")
        (self.root / "target" / "artifact").write_bytes(os.urandom(400_000))
        tar = subprocess.check_output(["tar", "-cf", "-", *self.trees], cwd=self.root)
        self.archive = self.root / "cache.tar.zst"
        subprocess.run(["zstd", "-q", "-o", str(self.archive)], input=tar, check=True)

        gcloud = self.root / "gcloud"
        gcloud.write_text("""#!/bin/sh
set -eu
printf '%s\\n' "$*" >> calls
test ! -e cache/source
if [ "$(wc -l < calls)" -le "$INTERRUPTIONS" ]; then
    head -c 150000 cache.tar.zst
    exit 1
fi
cat cache.tar.zst
""")
        gcloud.chmod(0o755)

    def restore(self, interruptions):
        return subprocess.run(
            ["bash", str(RESTORE), ARCHIVE, str(self.cache)], cwd=self.root,
            env={**os.environ, "PATH": f"{self.root}{os.pathsep}{os.environ['PATH']}",
                 "INTERRUPTIONS": str(interruptions)},
            capture_output=True, text=True, timeout=20,
        )

    def assert_downloads(self, count):
        calls = (self.root / "calls").read_text().splitlines()
        self.assertEqual(calls, [f"storage cat {ARCHIVE}"] * count)

    def test_truncated_download_retries_the_pinned_generation(self):
        result = self.restore(interruptions=1)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assert_downloads(2)
        self.assertCountEqual([p.name for p in self.cache.iterdir()], self.trees)
        for path in ("source/app.rs", "target/artifact"):
            self.assertEqual((self.root / path).read_bytes(), (self.cache / path).read_bytes())

    def test_repeated_interruptions_leave_the_cache_empty(self):
        result = self.restore(interruptions=3)
        self.assertNotEqual(result.returncode, 0)
        self.assert_downloads(3)
        self.assertEqual(list(self.cache.iterdir()), [])

    def test_corrupt_complete_download_fails_on_first_attempt(self):
        self.archive.write_bytes(b"invalid archive")
        result = self.restore(interruptions=0)
        self.assertNotEqual(result.returncode, 0)
        self.assert_downloads(1)
        self.assertEqual(list(self.cache.iterdir()), [])
