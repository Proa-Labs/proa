// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

// Scan the packaged site with its generated CSS. axe runs in Playwright
// only. Keep inconclusive nodes separate from violations for manual review.
import assert from "node:assert/strict";
import { createRequire } from "node:module";

const axe = createRequire(import.meta.url)("axe-core");
const settings = [
  { width: 1440, height: 960, colorScheme: "light" },
  { width: 1440, height: 960, colorScheme: "dark" },
  { width: 390, height: 844, colorScheme: "light" },
  { width: 320, height: 680, colorScheme: "dark" },
];

async function scan(page, view, failures) {
  const { violations, incomplete } = await page.evaluate(async () => {
    const result = await window.axe.run(document, {
      runOnly: { type: "tag", values: ["wcag2a", "wcag2aa", "wcag21a", "wcag21aa", "wcag22a", "wcag22aa"] },
    });
    return {
      violations: result.violations.flatMap(({ id, nodes }) =>
        nodes.map(({ target, failureSummary }) => ({ id, target, failureSummary }))),
      incomplete: result.incomplete.map(({ id, nodes }) => [id, nodes.length]),
    };
  });
  if (violations.length) failures.push({ view, violations });
  if (incomplete.length) console.log("Review manually", view, incomplete);
}

// WCAG 2.4.1 https://www.w3.org/TR/WCAG22/#bypass-blocks
// Start with a real Tab. Calling focus() could hide a broken tab order.
async function checkSkipLink(page, view, docs) {
  await page.keyboard.press("Tab");
  const skip = page.locator('header a[href="#main-content"]');
  assert.ok(await skip.evaluate(link => {
    const box = link.getBoundingClientRect();
    return link === document.activeElement && box.width > 1 && box.height > 1 &&
      box.left >= 0 && box.right <= innerWidth &&
      document.elementFromPoint(box.x + box.width / 2, box.y + box.height / 2) === link;
  }), view);
  // The docs close open menus on hashchange. Wait for the actual event
  // before opening search, even when fragment focus lands one frame earlier.
  const visit = await page.evaluateHandle(() => {
    const state = {};
    window.addEventListener("hashchange", () => { state.hash = location.hash; }, { once: true });
    return state;
  });
  await page.keyboard.press("Enter");
  await page.waitForFunction(state => state.hash === "#main-content", visit);
  await visit.dispose();
  assert.equal(await page.locator("#main-content").count(), 1, view);
  if (docs) {
    // The sticky header must leave the article title in view.
    const title = page.locator("article h1#main-content:focus");
    assert.ok(await title.evaluate(heading => {
      const top = heading.getBoundingClientRect().top;
      return top >= document.querySelector("[data-site-header]").getBoundingClientRect().bottom - 1 &&
        top < innerHeight;
    }), view);
    await page.keyboard.press("Tab");
    assert.equal(await page.locator("article .docs-article-actions :focus").count(), 1, view);
  } else {
    await page.locator("main#main-content:focus").waitFor();
  }
}

async function checkTabs(page, view, failures) {
  // Hidden panels are absent from the initial scan.
  // WCAG 2.1.1 https://www.w3.org/TR/WCAG22/#keyboard
  // WCAG 1.4.3 https://www.w3.org/TR/WCAG22/#contrast-minimum
  for (const group of ["hero", "benchmark"]) {
    const tabs = page.locator(`[id^="${group}-tab-"][role=tab]`);
    await tabs.first().focus();
    const count = await tabs.count();
    assert.ok(count > 1, group);
    for (let i = 1; i < count; i++) {
      await page.keyboard.press("ArrowRight");
      const tab = tabs.nth(i);
      const id = await tab.getAttribute("aria-controls");
      await page.locator(`#${id}:visible`).waitFor();
      assert.equal(await tab.getAttribute("aria-selected"), "true", id);
      assert.ok(await tab.evaluate(el => el === document.activeElement), id);
      await scan(page, `${view} #${id}`, failures);
    }
    await page.keyboard.press("Home");
    assert.ok(await tabs.first().evaluate(el => el === document.activeElement), group);
  }
}

async function checkSearch(page, view, failures) {
  // Follow focus into the dialog and back.
  // WCAG 2.1.1 https://www.w3.org/TR/WCAG22/#keyboard
  // WCAG 2.1.2 https://www.w3.org/TR/WCAG22/#no-keyboard-trap
  // WCAG 2.4.3 https://www.w3.org/TR/WCAG22/#focus-order
  const trigger = page.locator("[data-search-open]:visible").first();
  assert.match(await trigger.ariaSnapshot(), /button "Search"/, view);
  await trigger.press("Enter");
  const input = page.locator("#search-input:focus");
  await input.fill("layout");
  await page.locator("#search-results [role=option]").first().waitFor();
  await page.keyboard.press("ArrowDown");
  const selected = await input.getAttribute("aria-activedescendant");
  assert.ok(selected && await page.locator("#search-results [aria-selected=true]")
    .evaluate(el => el.id) === selected, view);
  await scan(page, `${view} search results`, failures);
  await page.keyboard.press("Escape");
  await page.locator("#search-modal").waitFor({ state: "hidden" });
  assert.ok(await trigger.evaluate(el => el === document.activeElement), view);
}

// WCAG 1.4.12 https://www.w3.org/TR/WCAG22/#text-spacing
// A long source path used to disappear behind an ellipsis as spacing grew.
async function checkTextSpacing(page, base) {
  const response = await page.goto(new URL("/docs/guides/forms-actions", base).href);
  assert.equal(response?.status(), 200);
  await page.addStyleTag({
    content: "*{line-height:1.5!important;letter-spacing:.12em!important;word-spacing:.16em!important}p{margin-block-end:2em!important}",
  });
  await page.evaluate(() => document.fonts.ready.then(() => true));
  const paths = page.locator("[data-code-filename]:visible");
  assert.ok(await paths.count() > 0, "Expected filenames on the forms guide");
  assert.ok(await paths.evaluateAll(elements => elements.every(el =>
    parseFloat(getComputedStyle(el).letterSpacing) > 0 &&
    el.scrollWidth <= el.clientWidth + 1 && el.scrollHeight <= el.clientHeight + 1
  )), "Keep code filenames readable with custom text spacing");
  assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth),
    "Custom spacing must not introduce horizontal page scrolling");
}

export async function checkAccessibility(browser, base) {
  const failures = [];
  for (const { width, height, colorScheme } of settings) {
    const context = await browser.newContext({
      viewport: { width, height }, colorScheme, reducedMotion: "reduce",
    });
    try {
      const page = await context.newPage();
      for (const path of ["/", "/docs/guides/accessibility", "/blog", "/team", "/brand"]) {
        const view = `${path} ${width}px ${colorScheme}`;
        const response = await page.goto(new URL(path, base).href);
        assert.equal(response?.status(), 200, view);
        await page.evaluate(() => document.fonts.ready.then(() => true));
        await page.evaluate(axe.source);
        await scan(page, view, failures);
        await checkSkipLink(page, view, path === "/docs/guides/accessibility");
        if (path === "/") {
          await checkTabs(page, view, failures);
          // A 200% text-size regression can push the header out of reach
          // even at desktop widths. WCAG 1.4.4 https://www.w3.org/TR/WCAG22/#resize-text
          await page.evaluate(() => { document.documentElement.style.fontSize = "200%"; });
          assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth), view);
          await page.locator('[data-site-header] [popovertarget="site-mobile-navigation"]').press("Enter");
          await page.locator("#site-mobile-navigation:popover-open").waitFor();
          await page.keyboard.press("Escape");
        }
        if (path === "/docs/guides/accessibility") await checkSearch(page, view, failures);
      }
      if (width === 320) await checkTextSpacing(page, base);
    } finally {
      await context.close();
    }
  }
  assert.deepEqual(failures, [], "WCAG A/AA violations in the packaged site");
  console.log("Accessibility scans, keyboard navigation, enlarged header and text spacing passed.");
}
