// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

// Run `node scripts/export-brand-kit.mjs` after editing the two light-background
// SVGs. Only this export needs Playwright's Chromium and the zip command.
import { execFileSync } from "node:child_process";
import { copyFile, mkdtemp, readFile, rm, utimes, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { basename, join } from "node:path";
import { fileURLToPath } from "node:url";
import { chromium } from "playwright";

const output = fileURLToPath(new URL("../proa_marketing/public/brand/", import.meta.url));
const archive = "proa-logos.zip";
const originals = ["proa-logo.svg", "proa-sailboat.svg"];
const dir = await mkdtemp(join(tmpdir(), "proa-logos-"));
let browser;

try {
  browser = await chromium.launch();
  const page = await browser.newPage();
  const files = [];
  for (const original of originals) {
    const source = await readFile(join(output, original), "utf8");
    if (!source.includes("#0D0D0D")) throw new Error("Missing ink color in " + original);
    for (const dark of [false, true]) {
      const stem = basename(original, ".svg") + (dark ? "-on-dark" : "");
      const svg = dark ? source.replaceAll("#0D0D0D", "#FFFFFF") : source;
      const png = await page.evaluate(async (svg) => {
        const image = new Image();
        image.src = "data:image/svg+xml," + encodeURIComponent(svg);
        await image.decode();
        const canvas = document.createElement("canvas");
        canvas.height = 1024;
        canvas.width = Math.round(canvas.height * image.naturalWidth / image.naturalHeight);
        canvas.getContext("2d").drawImage(image, 0, 0, canvas.width, canvas.height);
        return canvas.toDataURL().split(",")[1];
      }, svg);

      await writeFile(join(dir, stem + ".svg"), svg);
      await writeFile(join(dir, stem + ".png"), Buffer.from(png, "base64"));
      files.push(stem + ".svg", stem + ".png");
    }
  }

  // Stable timestamps and no host-specific extra fields in the checked-in ZIP.
  for (const file of files) await utimes(join(dir, file), 946684800, 946684800);
  execFileSync("zip", ["-qX", archive, ...files], {
    cwd: dir,
    env: { ...process.env, TZ: "UTC" },
  });
  for (const file of [...files, archive]) {
    if (originals.includes(file)) continue;
    await copyFile(join(dir, file), join(output, file));
  }
} finally {
  await browser?.close();
  await rm(dir, { recursive: true, force: true });
}
