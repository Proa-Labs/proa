// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import vm from "node:vm";

const script = readFileSync(new URL("../src/theme.js", import.meta.url), "utf8");

test("open documents follow saved theme changes and fall back to the system preference", () => {
  const window = new EventTarget();
  const preference = Object.assign(new EventTarget(), { matches: false });
  window.matchMedia = () => preference;
  const storage = new Map([["theme", "dark"]]);
  let dark;
  const classList = {
    toggle(name, enabled) {
      assert.equal(name, "dark");
      dark = enabled;
    },
  };
  vm.runInNewContext(script, {
    window,
    localStorage: { getItem: key => storage.get(key) ?? null },
    document: { documentElement: { classList } },
  });
  assert.equal(dark, true);

  storage.set("theme", "light");
  window.dispatchEvent(Object.assign(new Event("storage"), { key: "theme" }));
  assert.equal(dark, false);

  preference.matches = true;
  preference.dispatchEvent(new Event("change"));
  assert.equal(dark, false);

  storage.clear();
  window.dispatchEvent(Object.assign(new Event("storage"), { key: null }));
  assert.equal(dark, true);

  preference.matches = false;
  preference.dispatchEvent(new Event("change"));
  assert.equal(dark, false);
});
