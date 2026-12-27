# Copyright Proa Labs, Inc.
# SPDX-License-Identifier: Apache-2.0

"""The packaged logo bundle must match the individual downloads."""

import unittest
from pathlib import Path
from zipfile import ZipFile


BRAND = Path(__file__).resolve().parents[1] / "proa_marketing/public/brand"


class BrandAssetsTests(unittest.TestCase):
    def test_bundle_matches_public_files(self):
        files = [path for path in BRAND.iterdir() if path.suffix in {".svg", ".png"}]
        with ZipFile(BRAND / "proa-logos.zip") as bundle:
            self.assertCountEqual(bundle.namelist(), [path.name for path in files])
            for path in files:
                with self.subTest(filename=path.name):
                    self.assertTrue(
                        bundle.read(path.name) == path.read_bytes(),
                        "Run node scripts/export-brand-kit.mjs to refresh the ZIP",
                    )

    def test_dark_variants_keep_the_original_artwork(self):
        for name in ("proa-logo", "proa-sailboat"):
            with self.subTest(logo=name):
                light = (BRAND / f"{name}.svg").read_text(encoding="utf-8")
                dark = (BRAND / f"{name}-on-dark.svg").read_text(encoding="utf-8")
                self.assertIn("#0D0D0D", light)
                self.assertEqual(dark, light.replace("#0D0D0D", "#FFFFFF"))
