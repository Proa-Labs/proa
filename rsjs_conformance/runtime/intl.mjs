#!/usr/bin/env node
// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

// Exercises the nine rsjs::intl DeclaredRead templates at activation
// (including BigInt i64 coercion and negative relative offsets), plus
// invalid-argument and missing-Intl fallbacks across all four
// constructors.

import {
  assert,
  assetIdFromSnapshot,
  finish,
  importSnapshot,
  installDocument,
  makeElement,
} from "./harness.mjs";

const snapshotPath = "rsjs_conformance/snapshots/browser_api/intl.island.js";
const islandId = await assetIdFromSnapshot(snapshotPath);
const root = makeElement("rsjs-island", { id: islandId });
const panel = makeElement("div");
const dateSlot = makeElement("span", { "data-rsjs-bind": "1" });
const styledDateSlot = makeElement("span", { "data-rsjs-bind": "2" });
const monthSlot = makeElement("span", { "data-rsjs-bind": "3" });
const rangeSlot = makeElement("span", { "data-rsjs-bind": "4" });
const regionSlot = makeElement("span", { "data-rsjs-bind": "5" });
const relativeSlot = makeElement("span", { "data-rsjs-bind": "6" });
const yesterdaySlot = makeElement("span", { "data-rsjs-bind": "7" });
const numberSlot = makeElement("span", { "data-rsjs-bind": "8" });
const compactSlot = makeElement("span", { "data-rsjs-bind": "9" });
const currencySlot = makeElement("span", { "data-rsjs-bind": "10" });
const button = makeElement("button", { "data-rsjs-handler": "11" });
const badDateSlot = makeElement("span", { "data-rsjs-bind": "13" });
const badStyleSlot = makeElement("span", { "data-rsjs-bind": "14" });
const badRegionSlot = makeElement("span", { "data-rsjs-bind": "15" });
const badRelativeSlot = makeElement("span", { "data-rsjs-bind": "16" });
const badCurrencySlot = makeElement("span", { "data-rsjs-bind": "17" });
for (const child of [
  dateSlot,
  styledDateSlot,
  monthSlot,
  rangeSlot,
  regionSlot,
  relativeSlot,
  yesterdaySlot,
  numberSlot,
  compactSlot,
  currencySlot,
  button,
  badDateSlot,
  badStyleSlot,
  badRegionSlot,
  badRelativeSlot,
  badCurrencySlot,
]) {
  panel.appendChild(child);
}
root.appendChild(panel);
installDocument(root);

// Node ships full ICU, so a fixed locale produces a stable string.
await importSnapshot(
  snapshotPath,
  "intl.mjs",
);

assert(
  dateSlot.textContent === "Oct 12, 2025",
  `format_date should format the ISO date for the visitor locale, got ${JSON.stringify(dateSlot.textContent)}`,
);
assert(
  styledDateSlot.textContent === "October 15, 2025",
  `format_date_with_style should apply dateStyle, got ${JSON.stringify(styledDateSlot.textContent)}`,
);
assert(
  monthSlot.textContent === "Oct 2025",
  `format_month_year should render month + year, got ${JSON.stringify(monthSlot.textContent)}`,
);
assert(
  // ICU's formatRange pads the en dash with thin spaces (U+2009).
  rangeSlot.textContent === "Oct 12\u2009–\u2009Nov 2, 2025",
  `format_range should render the date range, got ${JSON.stringify(rangeSlot.textContent)}`,
);
assert(
  regionSlot.textContent === "Brazil",
  `display_name should localize region code, got ${JSON.stringify(regionSlot.textContent)}`,
);
assert(
  relativeSlot.textContent === "in 3 days",
  `format_relative should coerce BigInt i64 and render relative offset, got ${JSON.stringify(relativeSlot.textContent)}`,
);
assert(
  yesterdaySlot.textContent === "yesterday",
  `format_relative with numeric: "auto" should format -1 day as yesterday, got ${JSON.stringify(yesterdaySlot.textContent)}`,
);
assert(
  numberSlot.textContent === "1,234",
  `format_number should coerce BigInt i64 and group digits, got ${JSON.stringify(numberSlot.textContent)}`,
);
assert(
  compactSlot.textContent === "1.2K",
  `format_compact should format compact notation, got ${JSON.stringify(compactSlot.textContent)}`,
);
assert(
  currencySlot.textContent === "$19.99",
  `format_currency should format currency for locale, got ${JSON.stringify(currencySlot.textContent)}`,
);
for (const [name, slot] of [
  ["bad_date", badDateSlot],
  ["bad_style", badStyleSlot],
  ["bad_region", badRegionSlot],
  ["bad_relative", badRelativeSlot],
  ["bad_currency", badCurrencySlot],
]) {
  assert(
    slot.textContent === "",
    `${name} signal should seed empty before click, got ${JSON.stringify(slot.textContent)}`,
  );
}

button.dispatchEvent({ type: "click", target: button });
await Promise.resolve();

assert(
  badDateSlot.textContent === "not-a-date",
  `an unparseable date must fall back to the raw input, got ${JSON.stringify(badDateSlot.textContent)}`,
);
assert(
  badStyleSlot.textContent === "2025-10-15",
  `an invalid dateStyle must fall back to the raw ISO date, got ${JSON.stringify(badStyleSlot.textContent)}`,
);
assert(
  badRegionSlot.textContent === "ZZZ",
  `an invalid region code must fall back to the raw code, got ${JSON.stringify(badRegionSlot.textContent)}`,
);
assert(
  badRelativeSlot.textContent === "3 fortnight",
  `an invalid relative unit must fall back to "<value> <unit>", got ${JSON.stringify(badRelativeSlot.textContent)}`,
);
assert(
  badCurrencySlot.textContent === "NOTACURRENCY 19.99",
  `an invalid currency code must fall back to "<currency> <amount>", got ${JSON.stringify(badCurrencySlot.textContent)}`,
);

// Removing Intl must hit the typeof guard in every constructor without throwing.
delete globalThis.Intl;
button.dispatchEvent({ type: "click", target: button });
await Promise.resolve();

assert(
  badDateSlot.textContent === "not-a-date",
  `undefined Intl global must fall back for format_date, got ${JSON.stringify(badDateSlot.textContent)}`,
);
assert(
  badStyleSlot.textContent === "2025-10-15",
  `undefined Intl global must fall back for format_date_with_style, got ${JSON.stringify(badStyleSlot.textContent)}`,
);
assert(
  badRegionSlot.textContent === "ZZZ",
  `undefined Intl global must fall back for display_name, got ${JSON.stringify(badRegionSlot.textContent)}`,
);
assert(
  badRelativeSlot.textContent === "3 fortnight",
  `undefined Intl global must fall back for format_relative, got ${JSON.stringify(badRelativeSlot.textContent)}`,
);
assert(
  badCurrencySlot.textContent === "NOTACURRENCY 19.99",
  `undefined Intl global must fall back for format_currency, got ${JSON.stringify(badCurrencySlot.textContent)}`,
);

finish("rsjs conformance runtime intl");
