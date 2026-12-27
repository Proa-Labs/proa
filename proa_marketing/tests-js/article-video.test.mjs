// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import vm from "node:vm";

const script = readFileSync(new URL("../public/docs.js", import.meta.url), "utf8");

test("article videos autoplay once on entry and leave manual playback to the reader", () => {
  const motion = Object.assign(new EventTarget(), { matches: false });
  const video = Object.assign(new EventTarget(), {
    paused: true,
    played: { length: 0 },
    play() { this.paused = false; return Promise.resolve(); },
    pause() { this.paused = true; this.dispatchEvent(new Event("pause")); },
  });
  const document = Object.assign(new EventTarget(), {
    readyState: "complete",
    getElementById: () => null,
    querySelector: () => null,
    querySelectorAll: selector => selector === 'video[data-autoplay="visible"]' ? [video] : [],
  });
  const observed = new Set();
  let intersect;
  class IntersectionObserver {
    constructor(callback) { intersect = ratio => callback([{ target: video, intersectionRatio: ratio }]); }
    observe(target) { observed.add(target); }
    unobserve(target) { observed.delete(target); }
    disconnect() { observed.clear(); }
  }
  const window = Object.assign(new EventTarget(), { IntersectionObserver, matchMedia: () => motion });
  vm.runInNewContext(script, { document, window, IntersectionObserver });

  function allowMotion(allowed) {
    motion.matches = allowed;
    motion.dispatchEvent(new Event("change"));
  }

  assert.equal(observed.size, 0);
  allowMotion(true);
  assert.ok(observed.has(video));
  intersect(0.25);
  assert.ok(video.paused);
  intersect(0.75);
  assert.equal(video.paused, false);
  assert.equal(observed.size, 0);
  allowMotion(false);
  assert.ok(video.paused);

  video.play();
  allowMotion(true);
  allowMotion(false);
  assert.equal(video.paused, false);
  video.pause();
  allowMotion(true);
  assert.equal(observed.size, 0);

  // Page replacement must stop autoplay and release the old observer.
  document.dispatchEvent(new Event("proa:before-render"));
  document.dispatchEvent(new CustomEvent("proa:render", { detail: {} }));
  assert.ok(observed.has(video));
  intersect(0.75);
  assert.equal(video.paused, false);
  document.dispatchEvent(new Event("proa:before-render"));
  assert.equal(video.paused, true);
  assert.equal(observed.size, 0);
});
