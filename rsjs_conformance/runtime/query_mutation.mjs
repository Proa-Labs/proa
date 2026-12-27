#!/usr/bin/env node
// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

import { assert, assetIdFromSnapshot, finish, importSnapshot, installDocument, makeElement } from "./harness.mjs";

const snapshotPath = "rsjs_conformance/snapshots/query/query_mutation_authoring.island.js";
const islandId = await assetIdFromSnapshot(snapshotPath);
const root = makeElement("rsjs-island", { id: islandId });
const section = makeElement("section");
const input = makeElement("input", {
  "data-rsjs-attr": "1",
  "data-rsjs-handler": "1",
});
const price = makeElement("span", { "data-rsjs-bind": "2" });
const status = makeElement("span", { "data-rsjs-bind": "3" });
const loaded = makeElement("span", { "data-rsjs-bind": "4" });
const total = makeElement("span", { "data-rsjs-bind": "5" });
const percent = makeElement("span", { "data-rsjs-bind": "6" });
const fetchCount = makeElement("span", { "data-rsjs-bind": "7" });
const feed = makeElement("span", { "data-rsjs-bind": "8" });
const mutationStatus = makeElement("span", { "data-rsjs-bind": "9" });
const pending = makeElement("span", { "data-rsjs-attr": "10" });
const button = makeElement("button", {
  type: "button",
  "data-rsjs-handler": "11",
});
const refetchButton = makeElement("button", {
  type: "button",
  "data-rsjs-handler": "12",
});
const invalidateButton = makeElement("button", {
  type: "button",
  "data-rsjs-handler": "13",
});
section.appendChild(input);
section.appendChild(price);
section.appendChild(status);
section.appendChild(loaded);
section.appendChild(total);
section.appendChild(percent);
section.appendChild(fetchCount);
section.appendChild(feed);
section.appendChild(mutationStatus);
section.appendChild(pending);
section.appendChild(button);
section.appendChild(refetchButton);
section.appendChild(invalidateButton);
root.appendChild(section);

const querySeed = makeElement("script", {
  type: "application/json",
  "data-rsjs-island-queries": islandId,
});
querySeed.textContent = JSON.stringify({
  0: { data: { value: 172.5, currency: "USD" }, data_updated_at: 0 },
  1: { data: "ready", data_updated_at: 0 },
});
root.nextElementSibling = querySeed;
installDocument(root, [querySeed]);

const calls = [];
let resolveMutation;
const queryBody = JSON.stringify({ value: 200.25, currency: "USD" });
const feedBody = "streamed feed";
globalThis.fetch = async (url, init = {}) => {
  calls.push({ url, init });
  if (init.method === "PATCH") {
    return await new Promise((resolve) => {
      resolveMutation = () =>
        resolve(makeResponse(""));
    });
  }
  if (url === "/api/feed") {
    return makeResponse(feedBody);
  }
  return makeResponse(queryBody);
};

await importSnapshot(
  snapshotPath,
  "query-mutation.mjs",
);

assert(price.textContent === "172.5", `query seed should hydrate price text, got ${JSON.stringify(price.textContent)}`);
assert(status.textContent === "success", `query seed should hydrate success status, got ${JSON.stringify(status.textContent)}`);
assert(loaded.textContent === "0", `download loaded should start at 0, got ${JSON.stringify(loaded.textContent)}`);
assert(total.textContent === "", `download total should start empty, got ${JSON.stringify(total.textContent)}`);
assert(percent.textContent === "0.0", `download percent should start at 0.0, got ${JSON.stringify(percent.textContent)}`);
assert(fetchCount.textContent === "1", `fetch count should include query seed, got ${JSON.stringify(fetchCount.textContent)}`);
assert(feed.textContent === "ready", `stream text query should hydrate seed, got ${JSON.stringify(feed.textContent)}`);
assert(mutationStatus.textContent === "idle", `mutation status should start idle, got ${JSON.stringify(mutationStatus.textContent)}`);
assert(pending.hasAttribute("hidden"), "mutation pending marker should start hidden");

input.value = "buy";
input.dispatchEvent({ type: "input", target: input });
await Promise.resolve();
assert(input.getAttribute("value") === "buy", `input attr should track draft signal, got ${JSON.stringify(input.getAttribute("value"))}`);

button.dispatchEvent({ type: "click", target: button });
await waitFor(() => calls.length === 1 && resolveMutation, "mutation POST should start");
assert(calls[0].url === "/api/cart", `mutation should PATCH cart URL, got ${calls[0].url}`);
assert(calls[0].init.method === "PATCH", `mutation method should be PATCH, got ${calls[0].init.method}`);
assert(calls[0].init.credentials === "omit", `mutation credentials should be omit, got ${calls[0].init.credentials}`);
assert(headerValue(calls[0].init.headers, "X-Mutate") === "1", "mutation should preserve static headers");
assert(headerValue(calls[0].init.headers, "Content-Type") === "application/json", "mutation fallback JSON body should set content type");
assert(calls[0].init.body === '"buy"', `mutation body should encode the draft string, got ${JSON.stringify(calls[0].init.body)}`);
assert(!pending.hasAttribute("hidden"), "pending marker should show while mutation is in flight");
assert(mutationStatus.textContent === "pending", `mutation status should show pending, got ${JSON.stringify(mutationStatus.textContent)}`);

resolveMutation();
await waitFor(() => calls.length === 3 && price.textContent === "200.25" && feed.textContent === feedBody, "mutation invalidation should refetch query data and stream text");
assert(calls[1].url === "/api/stocks/AAPL", `query should refetch stock URL, got ${calls[1].url}`);
assert(calls[1].init.method === "POST", `query refetch method should be POST, got ${calls[1].init.method}`);
assert(calls[1].init.credentials === "include", `query credentials should be include, got ${calls[1].init.credentials}`);
assert(headerValue(calls[1].init.headers, "Accept") === "application/json", "query should preserve Accept header");
assert(headerValue(calls[1].init.headers, "X-RSJS") === "1", "query should preserve custom header");
assert(headerValue(calls[1].init.headers, "Content-Type") === "application/json", "query JSON request body should set content type");
assert(calls[1].init.body === '{"symbol":"AAPL"}', `query refetch should use configured body, got ${JSON.stringify(calls[1].init.body)}`);
assert(status.textContent === "success", `query status should return to success, got ${JSON.stringify(status.textContent)}`);
assert(loaded.textContent === String(byteLength(queryBody)), `download loaded should track response bytes, got ${JSON.stringify(loaded.textContent)}`);
assert(total.textContent === String(byteLength(queryBody)), `download total should track response bytes, got ${JSON.stringify(total.textContent)}`);
assert(percent.textContent === "1.0", `download percent should complete at 1.0, got ${JSON.stringify(percent.textContent)}`);
assert(fetchCount.textContent === "2", `fetch count should increment after refetch, got ${JSON.stringify(fetchCount.textContent)}`);
assert(calls[2].url === "/api/feed", `stream query should refetch feed URL, got ${calls[2].url}`);
assert(calls[2].init.method === "GET", `stream query method should be GET, got ${calls[2].init.method}`);
assert(calls[2].init.credentials === "same-origin", `stream query credentials should default same-origin, got ${calls[2].init.credentials}`);
assert(headerValue(calls[2].init.headers, "Accept") === "text/plain", "stream query should preserve Accept header");
assert(feed.textContent === feedBody, `stream text query should update text, got ${JSON.stringify(feed.textContent)}`);
assert(mutationStatus.textContent === "success", `mutation status should finish success, got ${JSON.stringify(mutationStatus.textContent)}`);
assert(pending.hasAttribute("hidden"), "pending marker should hide after mutation settles");

refetchButton.dispatchEvent({ type: "click", target: refetchButton });
await waitFor(() => calls.length === 4 && fetchCount.textContent === "3", "manual query refetch should refetch stock data");
assert(calls[3].url === "/api/stocks/AAPL", `manual refetch should hit stock URL, got ${calls[3].url}`);

invalidateButton.dispatchEvent({ type: "click", target: invalidateButton });
await waitFor(() => calls.length === 5 && fetchCount.textContent === "4", "manual query invalidate should refetch observed stock data");
assert(calls[4].url === "/api/stocks/AAPL", `manual invalidate should refetch stock URL, got ${calls[4].url}`);

// The generated handlers discard the promise `refetch()` and `run(arg)`
// return. A failed request is recorded in query and mutation state, so the
// bindings show it and nothing may reach `unhandledRejection`.
const unhandled = [];
process.on("unhandledRejection", (reason) => {
  unhandled.push(reason);
});
const realSetTimeout = globalThis.setTimeout;
// Retry backoff starts at 250 ms; shorten it so the retry budget drains fast.
globalThis.setTimeout = (callback, delay, ...rest) =>
  realSetTimeout(callback, Math.min(Number(delay) || 0, 1), ...rest);
globalThis.fetch = async (url, init = {}) => {
  calls.push({ url, init });
  return makeFailure(init.method === "PATCH" ? 422 : 503);
};

refetchButton.dispatchEvent({ type: "click", target: refetchButton });
await waitFor(() => status.textContent === "error", "failed manual refetch should bind the error status");
assert(calls.length === 8, `failed refetch should spend its retry budget of three requests, got ${calls.length - 5}`);

button.dispatchEvent({ type: "click", target: button });
await waitFor(() => mutationStatus.textContent === "error", "failed mutation should bind the error status");
assert(calls.length === 10, `failed mutation should spend its retry budget of two requests, got ${calls.length - 8}`);
assert(pending.hasAttribute("hidden"), "pending marker should hide after the mutation fails");

await new Promise((resolve) => realSetTimeout(resolve, 0));
await new Promise((resolve) => realSetTimeout(resolve, 0));
globalThis.setTimeout = realSetTimeout;
assert(
  unhandled.length === 0,
  `failed requests from generated handlers should not be unhandled rejections, got ${unhandled.map((reason) => reason?.message ?? String(reason)).join(" | ")}`,
);

// The guard rounds the addition at f32, then widens the exact 0.7_f32
// (slightly below 0.7_f64) for div_f64. The request keeps the JSON number.
const floatPath = "rsjs_conformance/snapshots/query/optional_float_mutation.island.js";
const floatId = await assetIdFromSnapshot(floatPath);
const floatRoot = makeElement("rsjs-island", { "data-rsjs-island-root": floatId });
const floatButton = makeElement("button", { "data-rsjs-handler": "0" });
floatRoot.appendChild(floatButton);
const floatSeed = makeElement("script", { type: "application/json", "data-rsjs-island": floatId });
floatSeed.textContent = JSON.stringify({ signals: [0.7] });
const host = makeElement("body");
host.appendChild(floatRoot);
host.appendChild(floatSeed);
installDocument(floatRoot);
const storage = new Map();
const posts = [];
globalThis.window = { localStorage: { setItem: (key, value) => storage.set(key, value) } };
globalThis.fetch = async (url, init) => {
  posts.push({ url, body: init.body });
  return makeResponse("");
};
await importSnapshot(floatPath, "optional-float-mutation.mjs");
floatButton.dispatchEvent({ type: "click", target: floatButton });
await waitFor(() => posts.length === 1, "guarded f32 payload should reach the mutation");
assert(storage.get("amount") === "0.7", "the matched f32 local keeps its comparison width and storage digits");
assert(posts[0].url === "/api/amount" && posts[0].body === "0.7", "send the shortest f32 JSON number");
floatButton.dispatchEvent({ type: "click", target: floatButton });
await new Promise((resolve) => realSetTimeout(resolve, 0));
assert(posts.length === 1, "the cleared option stays absent on the next click");

// A widened f32 key would miss the existing page entry and start a fetch.
const keysPath = "rsjs_conformance/snapshots/query/live_float_keys.island.js";
const keysId = await assetIdFromSnapshot(keysPath);
for (const [level, initialSelection, initialText, levelText] of [
  [0.1, null, "", "0.1"],
  [0, 1, "1.0", "0.0"],
  [-325377.12, 325377.12, "325377.12", "-325377.12"],
]) {
  const saved = 0.7;
  const shown = level > 0 ? level * 2 : saved;
  const keysRoot = makeElement("rsjs-island", { "data-rsjs-island-root": keysId });
  const keysSection = makeElement("section");
  const direct = makeElement("p", { "data-rsjs-bind": "1" });
  const derived = makeElement("p", { "data-rsjs-bind": "2" });
  const pick = makeElement("button", { "data-rsjs-handler": "3" });
  const selected = makeElement("p", { "data-rsjs-bind": "4" });
  const quotient = makeElement("p", { "data-rsjs-bind": "5" });
  const stored = makeElement("p", { "data-rsjs-bind": "6" });
  const branch = makeElement("p", { "data-rsjs-bind": "7" });
  const bare = makeElement("p", { "data-rsjs-bind": "8" });
  const memo = makeElement("p", { "data-rsjs-bind": "9" });
  const price = makeElement("p", { "data-rsjs-bind": "10" });
  const barePrice = makeElement("p", { "data-rsjs-bind": "11" });
  const projected = makeElement("p", { "data-rsjs-bind": "12" });
  const choice = makeElement("p", { "data-rsjs-bind": "13" });
  const item = makeElement("p", { "data-rsjs-bind": "14" });
  const bareItem = makeElement("p", { "data-rsjs-bind": "15" });
  const scroll = makeElement("p", { "data-rsjs-bind": "16" });
  const divisions = makeElement("p", { "data-rsjs-bind": "17" });
  const local = makeElement("p", { "data-rsjs-bind": "18", "data-rsjs-attr": "18" });
  const picked = makeElement("p", { "data-rsjs-bind": "19" });
  for (const child of [
    direct, derived, pick, selected, quotient, stored, branch, bare, memo,
    price, barePrice, projected, choice, item, bareItem, scroll, divisions, local, picked,
  ]) {
    keysSection.appendChild(child);
  }
  keysRoot.appendChild(keysSection);
  const signals = makeElement("script", { type: "application/json", "data-rsjs-island": keysId });
  signals.textContent = JSON.stringify({
    signals: [level, saved, null, initialSelection, 0, [1], 1, level, level],
    f32: [1, 7],
  });
  const keysHost = makeElement("body");
  keysHost.appendChild(keysRoot);
  keysHost.appendChild(signals);
  const table = makeElement("script", { type: "application/json", id: "rsjs-query-seed-table" });
  table.textContent = JSON.stringify({ queries: [
    { key: ["current", level], state: { data: "seeded direct" } },
    { key: ["other", shown], state: { data: "seeded memo" } },
    { key: ["price", level], state: { data: Math.fround(level) } },
    { key: ["prices", level], state: { data: [Math.fround(saved)] } },
  ] });
  installDocument(keysRoot, [table]);
  const details = [];
  globalThis.document.dispatchEvent = (event) => {
    if (event.type === "level:changed") details.push(event.detail);
    return true;
  };
  const requests = [];
  globalThis.fetch = async (url) => {
    requests.push(url);
    return makeResponse('"refetched"');
  };
  await importSnapshot(keysPath, "live-float-keys.mjs");
  assert(local.textContent === levelText, "untyped local f32 text keeps the server spelling");
  assert(local.getAttribute("data-level") === (level < 0 ? "-325377.13" : String(level)), "untyped local f32 attributes use Rust Display");
  assert(local.getAttribute("data-wide") === String(level), "an identical f64 seed stays wide");
  assert(picked.textContent === levelText && local.getAttribute("data-picked") === local.getAttribute("data-level"),
    "a conditional preserves the selected signal's text and attribute spellings");
  assert(branch.textContent === (level > 0 ? "0.1" : "0.7"), "one f32 arm sets the direct binding width");
  assert(bare.textContent === (level > 0 ? "0.7" : levelText), "bare text! uses the f32 arm in either position");
  assert(selected.textContent === initialText, "an optional f32 keeps its initial digits");
  assert(divisions.textContent === "0.300000012|3.333333201|0.000000000|0.300000000", "div_f64 widens only after the f32 operations");
  assert(memo.textContent === String(shown), "a conditional memo keeps the f32 spelling");
  const jsonPrice = level === 0 ? "0.0" : String(Math.fround(level));
  assert(price.textContent === jsonPrice, "a query read retains the server's JSON number");
  assert(barePrice.textContent === jsonPrice, "bare text! preserves a query's JSON number");
  const jsonSaved = String(Math.fround(saved));
  assert(projected.textContent === jsonSaved, "a query projection preserves the JSON number");
  assert(choice.textContent === (level > 0 ? jsonPrice : jsonSaved), "conditional JSON reads keep their spelling");
  assert(item.textContent === "1" && bareItem.textContent === "1", "signal projections use ClientEncode digits");
  assert(scroll.textContent === "0.0", "a zero scroll offset is an f64");
  const expected = (Math.fround(level) / 3).toFixed(13);
  assert(quotient.textContent === expected, "div_f64 widens the f32 operand before division");
  pick.dispatchEvent({ type: "click", target: pick });
  await new Promise((resolve) => realSetTimeout(resolve, 0));
  assert(requests.length === 0, `live f32 keys must reuse the SSR seeds, requested ${requests}`);
  assert(direct.textContent === "seeded direct" && derived.textContent === "seeded memo", "both live keys resolve");
  assert(selected.textContent === levelText, "None differs from Some(0) and f32 copies use the seed spelling");
  assert(details.length === 1 && details[0] === level, "event details carry the original JSON number");
  assert(stored.textContent === expected, "a write to an f64 signal preserves the full quotient");
  assert(local.textContent === "325377.12" && local.getAttribute("data-level") === "325377.13",
    "an untyped f32 write has distinct bare and Display spellings");
  assert(storage.get("local") === "325377.13", "string APIs preserve the inferred f32 Display spelling");
  assert(picked.textContent === "0.7" && local.getAttribute("data-picked") === "0.7",
    "conditional text and attributes switch to the other inferred signal");
  assert(divisions.textContent === "0.150000006|6.666666402|0.000000000|0.150000000", "the updated numerator and denominator retain their widths");
  pick.dispatchEvent({ type: "click", target: pick });
  await Promise.resolve();
  assert(selected.textContent === "", "a conditional None write clears the selected number");
}

finish("rsjs conformance runtime query mutation");

async function waitFor(predicate, message) {
  for (let i = 0; i < 30; i += 1) {
    if (predicate()) {
      return;
    }
    await new Promise((resolve) => setTimeout(resolve, 0));
  }
  assert(false, message);
}

function makeResponse(body) {
  const bytes = new TextEncoder().encode(body);
  return {
    ok: true,
    status: 200,
    headers: {
      get(name) {
        return String(name).toLowerCase() === "content-length" ? String(bytes.byteLength) : null;
      },
    },
    async text() {
      return body;
    },
    async arrayBuffer() {
      return bytes.buffer.slice(bytes.byteOffset, bytes.byteOffset + bytes.byteLength);
    },
  };
}

function makeFailure(status) {
  return {
    ok: false,
    status,
    headers: {
      get() {
        return null;
      },
    },
    async text() {
      return "";
    },
  };
}

function byteLength(value) {
  return new TextEncoder().encode(value).byteLength;
}

function headerValue(headers, name) {
  const needle = String(name).toLowerCase();
  if (Array.isArray(headers)) {
    const found = headers.find((entry) => String(entry[0]).toLowerCase() === needle);
    return found?.[1] ?? null;
  }
  for (const [key, value] of Object.entries(headers ?? {})) {
    if (key.toLowerCase() === needle) {
      return value;
    }
  }
  return null;
}
