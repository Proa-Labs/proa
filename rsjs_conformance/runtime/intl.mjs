#!/usr/bin/env node
// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

// Exercises the nine rsjs::intl DeclaredRead templates at activation
// (including BigInt i64 fidelity past 2^53 and negative relative
// offsets), plus invalid-argument fallbacks and the missing-Intl
// floor, proven with valid inputs rather than stale text.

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
const slots = {};
function slot(name, bind) {
  slots[name] = makeElement("span", { "data-rsjs-bind": String(bind) });
  return slots[name];
}
const fallbacksButton = makeElement("button", { "data-rsjs-handler": "15" });
const noIntlButton = makeElement("button", { "data-rsjs-handler": "17" });
for (const child of [
  slot("date", 1),
  slot("styled_date", 2),
  slot("month", 3),
  slot("range", 4),
  slot("region", 5),
  slot("relative", 6),
  slot("yesterday", 7),
  slot("number", 8),
  slot("big_number", 9),
  slot("max_i64", 10),
  slot("compact", 11),
  slot("big_compact", 12),
  slot("currency", 13),
  slot("big_currency", 14),
  fallbacksButton,
  noIntlButton,
  slot("bad_date", 19),
  slot("bad_suffix", 20),
  slot("bad_style", 21),
  slot("bad_region", 22),
  slot("bad_relative", 23),
  slot("bad_currency", 24),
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
  slots.date.textContent === "Oct 12, 2025",
  `format_date should format the ISO date, got ${JSON.stringify(slots.date.textContent)}`,
);
assert(
  slots.styled_date.textContent === "October 15, 2025",
  `format_date_with_style should apply dateStyle, got ${JSON.stringify(slots.styled_date.textContent)}`,
);
assert(
  slots.month.textContent === "Oct 2025",
  `format_month_year should render month + year, got ${JSON.stringify(slots.month.textContent)}`,
);
assert(
  // ICU's formatRange pads the en dash with thin spaces (U+2009).
  slots.range.textContent === "Oct 12\u2009–\u2009Nov 2, 2025",
  `format_range should render the date range, got ${JSON.stringify(slots.range.textContent)}`,
);
assert(
  slots.region.textContent === "Brazil",
  `display_name should localize region code, got ${JSON.stringify(slots.region.textContent)}`,
);
assert(
  slots.relative.textContent === "in 3 days",
  `format_relative should coerce BigInt i64 and render relative offset, got ${JSON.stringify(slots.relative.textContent)}`,
);
assert(
  slots.yesterday.textContent === "yesterday",
  `format_relative with numeric: "auto" should format -1 day as yesterday, got ${JSON.stringify(slots.yesterday.textContent)}`,
);
assert(
  slots.number.textContent === "1,234",
  `format_number should group digits, got ${JSON.stringify(slots.number.textContent)}`,
);
assert(
  slots.big_number.textContent === "9,007,199,254,740,993",
  `format_number must keep BigInt i64 exact past 2^53, got ${JSON.stringify(slots.big_number.textContent)}`,
);
assert(
  slots.max_i64.textContent === "9,223,372,036,854,775,807",
  `format_number must keep i64::MAX exact, got ${JSON.stringify(slots.max_i64.textContent)}`,
);
assert(
  slots.compact.textContent === "1.2K",
  `format_compact should format compact notation, got ${JSON.stringify(slots.compact.textContent)}`,
);
assert(
  slots.big_compact.textContent === "1,234,568T",
  `format_compact must keep BigInt exact, got ${JSON.stringify(slots.big_compact.textContent)}`,
);
assert(
  slots.currency.textContent === "$19.99",
  `format_currency should format currency for locale, got ${JSON.stringify(slots.currency.textContent)}`,
);
assert(
  slots.big_currency.textContent === "$9,007,199,254,740,993.00",
  `format_currency must keep BigInt exact, got ${JSON.stringify(slots.big_currency.textContent)}`,
);
for (const name of [
  "bad_date",
  "bad_suffix",
  "bad_style",
  "bad_region",
  "bad_relative",
  "bad_currency",
]) {
  assert(
    slots[name].textContent === "",
    `${name} signal should seed empty before click, got ${JSON.stringify(slots[name].textContent)}`,
  );
}

fallbacksButton.dispatchEvent({ type: "click", target: fallbacksButton });
await Promise.resolve();

assert(
  slots.bad_date.textContent === "not-a-date",
  `an unparseable date must fall back to the raw input, got ${JSON.stringify(slots.bad_date.textContent)}`,
);
assert(
  slots.bad_suffix.textContent === "2025-10-12garbage",
  `a malformed date-time suffix must fall back to the raw input, got ${JSON.stringify(slots.bad_suffix.textContent)}`,
);
assert(
  slots.bad_style.textContent === "2025-10-15",
  `an invalid dateStyle must fall back to the raw ISO date, got ${JSON.stringify(slots.bad_style.textContent)}`,
);
assert(
  slots.bad_region.textContent === "ZZZ",
  `an invalid region code must fall back to the raw code, got ${JSON.stringify(slots.bad_region.textContent)}`,
);
assert(
  slots.bad_relative.textContent === "3 fortnight",
  `an invalid relative unit must fall back to "<value> <unit>", got ${JSON.stringify(slots.bad_relative.textContent)}`,
);
assert(
  slots.bad_currency.textContent === "NOTACURRENCY 19.99",
  `an invalid currency code must fall back to "<currency> <amount>", got ${JSON.stringify(slots.bad_currency.textContent)}`,
);

// Removing Intl must fall back in every constructor without throwing.
// The second handler feeds valid inputs, so each assertion below can
// only pass if the raw value was written after Intl disappeared.
delete globalThis.Intl;
noIntlButton.dispatchEvent({ type: "click", target: noIntlButton });
await Promise.resolve();

assert(
  slots.bad_date.textContent === "2025-12-25",
  `missing Intl must fall back for format_date, got ${JSON.stringify(slots.bad_date.textContent)}`,
);
assert(
  slots.bad_suffix.textContent === "2025-10-12T23:30:00",
  `missing Intl must fall back for a date-time input, got ${JSON.stringify(slots.bad_suffix.textContent)}`,
);
assert(
  slots.bad_style.textContent === "2025-12-25",
  `missing Intl must fall back for format_date_with_style, got ${JSON.stringify(slots.bad_style.textContent)}`,
);
assert(
  slots.bad_region.textContent === "BR",
  `missing Intl must fall back for display_name, got ${JSON.stringify(slots.bad_region.textContent)}`,
);
assert(
  slots.bad_relative.textContent === "7 day",
  `missing Intl must fall back for format_relative, got ${JSON.stringify(slots.bad_relative.textContent)}`,
);
assert(
  slots.bad_currency.textContent === "USD 19.99",
  `missing Intl must fall back for format_currency, got ${JSON.stringify(slots.bad_currency.textContent)}`,
);

finish("rsjs conformance runtime intl");
