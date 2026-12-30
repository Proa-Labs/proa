#!/usr/bin/env node
// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

import assert from "node:assert/strict";
import { checkAccessibility } from "./accessibility-smoke.mjs";
const { chromium } = await import(process.env.PLAYWRIGHT_MODULE || "playwright");
const base = process.argv[2] || "http://127.0.0.1:5000";
const browser = await chromium.launch({ headless: true });

// Each panel is named by the tab that opens it. Check the relationships
// after the linked client has applied its initial state.
// https://www.w3.org/WAI/ARIA/apg/patterns/tabs/#wai-ariaroles,states,andproperties
async function checkTravelPanels() {
  const travel = await browser.newPage();
  try {
    const origin = new URL(base).origin;
    await travel.route(url => url.origin !== origin, route => route.abort());
    await travel.goto(`${base}/showcase/airbnb/proa`, { waitUntil: "load" });
    for (const group of ["footer", "locale"]) {
      const tabs = travel.locator(`.air-parity-${group}-tabs [role="tab"]`);
      const pairs = await tabs.evaluateAll(items => items.map(tab => {
        const panel = document.getElementById(tab.getAttribute("aria-controls"));
        return !!tab.id && panel?.getAttribute("role") === "tabpanel" &&
          panel.getAttribute("aria-labelledby") === tab.id;
      }));
      assert.ok(pairs.length > 1 && pairs.every(Boolean), group);
    }
    const tab = travel.locator('.air-parity-footer-tabs [role="tab"]').nth(1);
    await tab.press("Enter");
    const name = (await tab.textContent()).trim();
    await travel.getByRole("tabpanel", { name, exact: true }).waitFor({ state: "visible" });
    assert.equal(await tab.getAttribute("aria-selected"), "true");
  } finally {
    await travel.close();
  }
}

// Keep the stretched link and favorite button independently operable
// without relying on third-party scripts or styles.
// WCAG 2.1.1 https://www.w3.org/TR/WCAG22/#keyboard
// WCAG 4.1.2 https://www.w3.org/TR/WCAG22/#name-role-value
async function checkListingCard() {
  const cards = await browser.newPage();
  try {
    const origin = new URL(base).origin;
    await cards.route(url => url.origin !== origin, route => route.abort());
    const search = `${base}/showcase/airbnb/proa/search`;
    const listing = `${base}/showcase/airbnb/proa/listing`;
    await cards.goto(search, { waitUntil: "domcontentloaded" });
    const card = cards.locator(".search-result-card").first();
    const favorite = card.getByRole("button", { name: "Save to favorites" });
    assert.equal(await favorite.getAttribute("aria-pressed"), "false");
    await favorite.click();
    assert.equal(cards.url(), search);
    assert.equal(await favorite.getAttribute("aria-pressed"), "true");
    await favorite.press("Space");
    assert.equal(await favorite.getAttribute("aria-pressed"), "false");
    await cards.keyboard.press("Tab");
    assert.ok(await card.getByRole("link").evaluate(el => el === document.activeElement));
    await cards.keyboard.press("Enter");
    await cards.waitForURL(listing);
    await cards.goto(search);
    // The lazy image can have zero height at window.load. Bring it into
    // view to start the request, then center it again at its loaded size.
    await card.evaluate(el => el.scrollIntoView({ block: "start", behavior: "instant" }));
    const photo = card.locator('.air-card-image img[data-air-image-state="loaded"]');
    await photo.waitFor({ state: "visible" });
    const { x, y, overLink } = await photo.evaluate(img => {
      img.scrollIntoView({ block: "center", behavior: "instant" });
      const box = img.getBoundingClientRect();
      const x = box.left + box.width / 2;
      const y = box.top + box.height / 2;
      const link = img.closest(".search-result-card").querySelector(".air-card-link");
      return { x, y, overLink: !!link && document.elementFromPoint(x, y) === link };
    });
    assert.ok(overLink, `The first listing link must cover the photo center at (${x}, ${y})`);
    await cards.mouse.click(x, y);
    await cards.waitForURL(listing);
  } finally {
    await cards.close();
  }
}

try {
  const page = await browser.newPage();
  const errors = [];
  const scripts = [];
  page.on("request", request => {
    if (request.resourceType() === "script") scripts.push(new URL(request.url()).pathname);
  });
  await page.addInitScript(() => {
    Object.defineProperty(document, "modelContext", { value: undefined });
    Object.defineProperty(navigator, "modelContext", { value: undefined });
  });
  page.on("pageerror", (error) => errors.push(error.message));
  await page.goto(base, { waitUntil: "networkidle" });
  const runtime = await page.locator('script[src*="/_proa/immutable/rsjs/runtime."]').evaluate(node => ({
    path: new URL(node.src).pathname, integrity: node.integrity,
  }));
  assert.match(runtime.path, /^\/_proa\/immutable\/rsjs\/runtime\.[0-9a-f]+\.js$/);
  assert.match(runtime.integrity, /^sha(256|384|512)-/);
  assert.equal(scripts.filter(path => path === runtime.path).length, 1);
  assert.ok(!scripts.some(path => path.startsWith("/rsjs") ||
    /\/(?:query(?:\.[0-9a-f]+)?\.js|agent-tools(?:\.[0-9a-f]+)?\.mjs)$/.test(path)), scripts.join(", "));
  const toolsPage = await browser.newPage();
  await toolsPage.addInitScript(() => {
    window.registered = [];
    Object.defineProperty(document, "modelContext", {
      value: { registerTool: tool => window.registered.push(tool.name) },
    });
  });
  await toolsPage.goto(base, { waitUntil: "networkidle" });
  assert.deepEqual(await toolsPage.evaluate(() => window.registered.sort()), ["get_doc", "search_docs"]);
  await toolsPage.close();
  assert.ok(await page.locator("[data-marketing-header-nav]").isVisible());
  assert.equal(await page.locator('[data-site-header] [popovertarget="site-mobile-navigation"]').isVisible(), false);
  const tabs = page.locator('[id^="benchmark-tab-"]');
  const labels = await tabs.allTextContents();
  assert.equal(labels.length, 3);
  assert.ok(labels.every(label => label.trim()));
  await page.locator("#benchmark-tab-http").click();
  await page.locator("#benchmark-panel-http").waitFor({ state: "visible" });
  assert.equal(await page.locator("#benchmark-tab-http").getAttribute("aria-selected"), "true");
  assert.equal(await page.locator("#benchmark-panel-render").isVisible(), false);
  const chartLink = page.getByRole("link", { name: "Open full-size SVG" });
  assert.equal(await chartLink.getAttribute("href"),
    await page.locator("#benchmark-panel-http img").getAttribute("src"));
  await page.locator("#benchmark-tab-http").press("Home");
  await page.locator("#benchmark-panel-render").waitFor({ state: "visible" });
  assert.equal(await chartLink.getAttribute("href"),
    await page.locator("#benchmark-panel-render img").getAttribute("src"));
  assert.deepEqual(await tabs.allTextContents(), labels);
  await page.locator("[data-search-open]:visible").first().click();
  await page.locator("#search-input").fill("streaming");
  await page.locator("[data-search-hit]").first().waitFor({ state: "visible" });

  await page.locator("#search-input").fill("Page router");
  const guide = "/docs/framework/page-router";
  await page.locator(`[data-search-hit][href="${guide}"]`).first().click();
  await page.waitForURL(`**${guide}`);
  const article = page.locator("[data-component=docs-article-actions]");
  assert.equal(await article.locator("[data-docs-copy-markdown]").getAttribute("data-docs-markdown-src"), `${guide}.md`);
  assert.equal(await article.locator(`a[href="${guide}.md"]`).count(), 1);

  // A second click on the same heading does not fire hashchange.
  let heading;
  for (let i = 0; i < 2; i++) {
    await page.locator("[data-search-open]:visible").first().click();
    await page.locator("#search-input").fill("streaming");
    const result = page.locator('[data-search-hit][href*="#"]').first();
    heading ??= await result.getAttribute("href");
    await page.locator(`[data-search-hit][href="${heading}"]`).first().click();
    await page.waitForURL(new URL(heading, base).href);
    await page.locator("#search-modal").waitFor({ state: "hidden" });
  }

  // A standalone page load cannot catch a document that refuses to be framed.
  // Submit inside the tutorial so both the demo and the receipt are covered.
  await page.goto(`${base}/docs/guides/tutorial`, { waitUntil: "networkidle" });
  const frame = page.locator('iframe[src="/demos/quantity-stepper"]');
  await frame.scrollIntoViewIfNeeded();
  const demo = frame.contentFrame();
  await demo.getByRole("button", { name: "Increase quantity" }).click();
  assert.equal(await demo.locator('input[name="qty"]').inputValue(), "2");
  await demo.locator('form button[type="submit"]').click();
  const receipt = demo.locator(".demo-receipt dd");
  await receipt.first().waitFor({ state: "visible" });
  assert.deepEqual(await receipt.allTextContents(), ["atlas-jacket", "2", "$496"]);

  await page.goto(`${base}/showcase/espn/proa`, { waitUntil: "networkidle" });
  const box = page.getByRole("button", { name: "Box Score", exact: true });
  await box.click();
  await page.locator('[data-panel="box-score"]').waitFor({ state: "visible" });
  assert.equal(await box.getAttribute("aria-pressed"), "true");
  assert.equal(await box.getAttribute("aria-selected"), null);
  assert.equal(await page.locator('[data-panel="gamecast"]').isVisible(), false);
  const gamecastView = page.getByRole("button", { name: "Gamecast", exact: true });
  await gamecastView.press("Enter");
  await page.locator('[data-panel="gamecast"]').waitFor({ state: "visible" });
  assert.equal(await page.locator('[data-panel="box-score"]').isVisible(), false);
  assert.equal(await gamecastView.getAttribute("aria-pressed"), "true");
  assert.equal(await box.getAttribute("aria-pressed"), "false");
  await checkTravelPanels();
  await checkListingCard();
  await page.goto(`${base}/showcase/airbnb/proa/listing`, { waitUntil: "domcontentloaded" });
  const dates = page.locator("[data-listing-date-picker]");
  const booking = page.locator("[data-airbnb-booking-root]");
  const popover = booking.locator("[data-booking-popover]");
  const day = (calendar, month, date) =>
    calendar.locator(`[data-month="${month}"] [data-calendar-day="${date}"]`);
  const displayedDate = (field) => booking.locator(`[data-booking-display="${field}"]`);
  const total = booking.locator("[data-booking-total-value]");
  assert.equal(await displayedDate("checkIn").innerText(), "Add date");
  await day(dates, 3, 27).click();
  await booking.locator('[data-booking-trigger="checkOut"]').click();
  await popover.waitFor({ state: "visible" });
  await day(popover, 4, 3).click();
  assert.equal(await displayedDate("checkIn").innerText(), "3/27/2026");
  assert.equal(await displayedDate("checkOut").innerText(), "4/3/2026");
  assert.equal(await day(dates, 4, 3).getAttribute("aria-pressed"), "true");
  assert.equal(await day(popover, 3, 28).getAttribute("data-in-range"), "true");
  assert.equal((await total.innerText()).replaceAll(",", ""), "$8214");

  await popover.locator('[data-booking-clear-field="checkOut"]').click();
  assert.equal(await displayedDate("checkIn").innerText(), "3/27/2026");
  assert.equal(await displayedDate("checkOut").innerText(), "Add date");
  assert.equal(await total.innerText(), "$0");
  await day(popover, 3, 25).click();
  await day(popover, 3, 26).click();
  assert.equal((await total.innerText()).replaceAll(",", ""), "$1962");
  await page.keyboard.press("Escape");
  await popover.waitFor({ state: "hidden" });
  await dates.locator("[data-booking-clear-all]").click();
  assert.equal(await popover.isVisible(), false, "Clearing dates in the listing calendar should keep the popover closed");
  assert.equal(await displayedDate("checkIn").innerText(), "Add date");
  assert.equal(await displayedDate("checkOut").innerText(), "Add date");
  assert.equal(await total.innerText(), "$0");

  const mobile = await browser.newPage({ viewport: { width: 390, height: 844 }, isMobile: true, hasTouch: true });
  mobile.on("pageerror", (error) => errors.push(error.message));
  await mobile.goto(`${base}/showcase/airbnb/proa/listing`, { waitUntil: "domcontentloaded" });
  await mobile.locator('[data-booking-trigger="checkIn"]').tap();
  const mobilePopover = mobile.locator("[data-booking-popover]");
  await mobilePopover.waitFor({ state: "visible" });
  const bounds = await mobilePopover.boundingBox();
  assert.ok(bounds.x >= 0 && bounds.y >= 0 && bounds.x + bounds.width <= 390 && bounds.y + bounds.height <= 844);
  await day(mobilePopover, 4, 14).tap();
  await day(mobilePopover, 4, 16).tap();
  assert.equal((await mobile.locator("[data-booking-total-value]").innerText()).replaceAll(",", ""), "$3004");
  await mobilePopover.locator("[data-booking-close]").tap();
  await mobilePopover.waitFor({ state: "hidden" });

  await mobile.goto(base, { waitUntil: "networkidle" });
  const header = mobile.locator("[data-site-header]");
  const marketingHeight = (await header.boundingBox()).height;
  assert.ok(await header.locator("[data-search-open]").isVisible());
  assert.equal(await header.locator("[data-marketing-header-nav]").isVisible(), false);
  assert.equal(await header.locator("[data-theme-toggle]").isVisible(), false);
  await header.locator('[popovertarget="site-mobile-navigation"]').tap();
  const drawer = mobile.locator("#site-mobile-navigation");
  await drawer.waitFor({ state: "visible" });
  assert.ok(await drawer.locator('a[href="/blog"]').isVisible());
  const theme = drawer.locator("[data-theme-toggle]");
  const social = drawer.locator('[data-component="social-link"]').first();
  assert.ok(await social.isVisible());
  assert.equal((await theme.boundingBox()).y, (await social.boundingBox()).y,
    "The theme toggle and social links should share a row");
  const isDark = () => mobile.evaluate(() => document.documentElement.classList.contains("dark"));
  const wasDark = await isDark();
  await theme.tap();
  await mobile.waitForFunction((dark) => document.documentElement.classList.contains("dark") !== dark, wasDark);
  await drawer.locator('a[href="/docs"]').tap();
  await mobile.waitForURL("**/docs");
  assert.equal((await header.boundingBox()).height, marketingHeight);
  assert.equal(await isDark(), !wasDark, "The drawer theme should persist across navigation");
  await header.locator('[popovertarget="docs-mobile-navigation"]').tap();
  await mobile.locator('#docs-mobile-navigation [data-component="docs-sidebar"]').waitFor({ state: "visible" });
  await mobile.keyboard.press("Escape");
  await mobile.locator("#docs-mobile-navigation").waitFor({ state: "hidden" });

  await assertDocsNavigation(page, mobile);
  assert.equal(await isDark(), !wasDark);

  // Deferred syntax spans must reserve the same height as visible code.
  await page.goto(`${base}/docs/framework/metadata-reference`, { waitUntil: "networkidle" });
  const example = page.locator("article [data-code-block]:not([data-code-lines]) pre code[data-code-line-count]").last();
  assert.equal(await example.evaluate(code => getComputedStyle(code).contentVisibility), "auto");
  const height = await page.evaluate(() => document.documentElement.scrollHeight);
  const forceVisible = await page.addStyleTag({
    content: "article pre code { content-visibility: visible !important }",
  });
  assert.ok(Math.abs(await page.evaluate(() => document.documentElement.scrollHeight) - height) <= 2);
  // A narrow fence must keep both ends of long lines reachable, even
  // after scrolling far enough for Chrome to skip the syntax spans.
  const viewport = page.viewportSize();
  await page.setViewportSize({ width: 390, height: 844 });
  const fence = await page.evaluateHandle(() => Array.from(document.querySelectorAll(
    "article [data-code-block]:not([data-code-lines]) pre",
  )).find(pre => pre.querySelector("code span") && pre.scrollWidth > pre.clientWidth + 100));
  assert.ok(fence.asElement(), "Expected a horizontally scrollable example");
  const fullWidth = await fence.evaluate(pre => pre.scrollWidth);
  await forceVisible.evaluate(style => style.remove());
  const showFence = async () => {
    await fence.evaluate(pre => pre.scrollIntoView({ behavior: "instant", block: "center" }));
    await page.waitForFunction(pre => pre.scrollWidth > pre.clientWidth, fence);
    assert.equal(await fence.evaluate(pre => pre.scrollWidth), fullWidth);
  };
  await showFence();
  await fence.evaluate(pre => { pre.scrollLeft = 47; });
  await page.evaluate(() => {
    window.scrollTo({ top: document.documentElement.scrollHeight, behavior: "instant" });
    return new Promise(done => requestAnimationFrame(() => requestAnimationFrame(() => done())));
  });
  await page.waitForFunction(pre => !pre.querySelector("code span").checkVisibility({
    contentVisibilityAuto: true,
  }), fence);
  await showFence();
  assert.equal(await fence.evaluate(pre => pre.scrollLeft), 47);
  await fence.dispose();
  await page.setViewportSize(viewport);
  await page.emulateMedia({ media: "print" });
  assert.equal(await example.evaluate(code => getComputedStyle(code).contentVisibility), "visible");
  await page.emulateMedia({ media: "screen" });
  await page.goto(`${base}/docs/framework/robots`);
  const highlighted = page.locator("article [data-highlighted-line]").first();
  assert.equal(await highlighted.evaluate(line => {
    const code = line.closest("code");
    return line.getBoundingClientRect().left < code.getBoundingClientRect().left &&
      getComputedStyle(code).contentVisibility === "visible";
  }), true, "Line highlights must be free to extend into the gutter");

  // The brand kit and blog share the editorial layout. Following a link
  // inside its persistent drawer must uncover the destination.
  await mobile.goto(`${base}/brand`);
  await header.locator('[popovertarget="site-mobile-navigation"]').tap();
  await drawer.locator('a[href="/blog"]').tap();
  await mobile.waitForURL("**/blog");
  await drawer.waitFor({ state: "hidden" });
  await mobile.locator('[data-site-main] h1').first().waitFor({ state: "visible" });

  await page.goto(`${base}/team`);
  await assertCoverAlignment(page);

  // At large text sizes the profile links and navigation still need to fit
  // the screen, even on a narrow phone.
  await mobile.setViewportSize({ width: 320, height: 720 });
  await mobile.goto(`${base}/team`);
  await assertCoverAlignment(mobile);
  const profileLinks = mobile.locator("[data-team-member] a");
  const heights = await profileLinks.evaluateAll(links => links.map(link => link.getBoundingClientRect().height));
  assert.ok(heights.length > 0 && heights.every(height => height >= 44), "Team links need full tap targets");
  const team = await mobile.evaluate(async () => {
    const root = document.documentElement;
    root.style.fontSize = "200%";
    await document.fonts.ready;
    const menu = document.querySelector('[popovertarget="site-mobile-navigation"]').getBoundingClientRect();
    const groups = [...document.querySelectorAll("[data-footer-links]")];
    return {
      menuVisible: menu.width >= 44 && menu.height >= 44 && menu.left >= 0 && menu.right <= root.clientWidth,
      footerFits: groups.length > 0 && groups.every(group => group.scrollWidth <= group.clientWidth),
    };
  });
  assert.ok(team.menuVisible, "The mobile menu button should remain in reach");
  assert.ok(team.footerFits, "Footer links should fit within their columns");
  await assertCoverAlignment(mobile);
  await header.locator('[popovertarget="site-mobile-navigation"]').tap();
  await drawer.waitFor({ state: "visible" });
  await mobile.close();

  await page.goto(`${base}/brand`);
  await assertCoverAlignment(page);

  // On a short screen the focused background picker must stay beside its label.
  await page.setViewportSize({ width: 390, height: 275 });
  await assertCoverAlignment(page);
  await page.locator('[download="proa-logos.zip"]').focus();
  await page.keyboard.press("Tab");
  await page.keyboard.press("ArrowRight");
  const dark = page.locator("#brand-dark");
  assert.ok(await dark.isChecked());
  const choice = await page.locator('label[for="brand-dark"]').boundingBox();
  assert.ok(choice.y >= marketingHeight && choice.y + choice.height <= page.viewportSize().height);
  const downloads = await page.locator('[data-component="brand-downloads"] [download]:visible')
    .evaluateAll(links => links.map(link => link.download));
  assert.equal(downloads.length, 4);
  assert.ok(downloads.every(file => file.includes("-on-dark.")));

  await page.evaluate(() => { document.documentElement.style.fontSize = "200%"; });
  for (const width of [320, 390, 640]) {
    await page.setViewportSize({ width, height: 844 });
    await assertCoverAlignment(page);
  }
  // Overlay scrollbars leave the full viewport available. Also exercise the
  // content width of a 320px window with a 15px reserved scrollbar gutter.
  if (await page.evaluate(() => document.body.clientWidth === window.innerWidth)) {
    await page.setViewportSize({ width: 305, height: 844 });
    await assertCoverAlignment(page);
  }

  assert.deepEqual(errors, [], "packaged RSJS assets must hydrate without runtime errors");
  await checkAccessibility(browser, base);
  console.log("Persistent docs navigation, search, embedded checkout, ESPN panels, Airbnb booking controls, team links, and brand downloads passed the browser smoke test.");
} finally {
  await browser.close();
}

async function assertDocsNavigation(page, mobile) {
  const email = "/docs/guides/transactional-email";
  const billing = "/docs/guides/billing";
  const article = (tab, path) => tab.locator(`article [data-docs-markdown-src="${path}.md"]`);
  // Back needs to recognize a shared URL even though its query is absent
  // from the sidebar's canonical link.
  await page.goto(base + email + "?ref=docs");
  assert.equal(await page.locator("script[data-proa-navigation]").count(), 1);
  const rail = page.locator("main .docs-sidebar-content");
  const link = rail.locator(`a[href="${billing}"]`);
  const probes = [];
  const billingReads = [];
  const watchProbe = request => {
    if (request.method() === "HEAD") probes.push(request.headers()["x-proa-path"]);
    if (request.url() === base + billing && request.headers()["x-proa-client"] === "layout") billingReads.push(request);
  };
  page.on("request", watchProbe);
  await link.scrollIntoViewIfNeeded();
  const original = await link.evaluateHandle(async link => {
    await document.fonts.ready;
    const rail = link.closest(".docs-sidebar-content");
    // Start away from the centered position used on a fresh document.
    rail.scrollTop += 17;
    window.scrollTo(0, 420);
    return { rail, link, top: rail.scrollTop, header: document.querySelector("[data-site-header]") };
  });
  async function check(path, y, outlines) {
    await article(page, path).waitFor();
    await page.waitForFunction(top => window.scrollY === top, y);
    assert.ok(await original.evaluate(({ rail, link, top, header }) =>
      rail.isConnected && link.isConnected && header.isConnected && rail.scrollTop === top
    ), "A guide switch must keep the header, sidebar, link and exact scroll position");
    assert.equal(await rail.locator('[aria-current="page"]').getAttribute("href"), path);
    assert.equal(await page.locator('meta[name="proa-route"]').getAttribute("content"), path);
    assert.equal(await page.locator('link[rel="canonical"]').evaluate(link => new URL(link.href).pathname), path);
    assert.equal(await page.title(), await page.locator("article h1").first().textContent());
    assert.equal(await page.locator("[data-article-outline]").count(), outlines);
  }
  const started = Date.now();
  const visit = page.waitForResponse(response => new URL(response.url()).pathname === billing &&
    response.request().headers()["x-proa-client"] === "layout");
  await link.click();
  assert.equal((await visit).headers()["x-proa-navigation"], "1");
  await check(billing, 0, 2);
  const revision = await page.locator("main[data-docs-root]").getAttribute("data-docs-revision");
  if (process.argv[3]) assert.equal(revision, process.argv[3]);
  if (revision) {
    assert.equal(await page.locator("main [data-proa-pages]").getAttribute("data-proa-pages"), revision);
    assert.ok(!probes.includes(billing), "A known sidebar link must skip the route probe");
    assert.equal((await visit).headers()["x-proa-cache"], revision);
    assert.equal(billingReads[0].headers()["x-proa-cache"], revision);
  }
  await page.goBack();
  await check(email, 420, 0);
  assert.equal(new URL(page.url()).search, "?ref=docs");
  await page.goForward();
  await check(billing, 0, 2);
  page.off("request", watchProbe);
  if (revision && Date.now() - started < 15000) {
    assert.equal(billingReads.length, 1, "Forward reuses the validated article in this tab");
  }
  // Clicking the selected guide can produce a replacement navigation.
  await link.dblclick();
  await page.waitForFunction(() => !navigation.transition);
  await check(billing, 0, 2);

  // Hold the article requests open, then press Stop. Even two overlapping
  // Back requests must leave all three history entries intact.
  const entries = () => page.evaluate(() => navigation.entries().map(({ key, url }) => ({ key, url })));
  async function stopBack(count) {
    // The interruption test needs a real GET even for a recently read article.
    await page.evaluate(() => document.dispatchEvent(new Event("proa:invalidate")));
    const before = await entries();
    const targets = before.slice(-count - 1, -1).reverse();
    let pending;
    for (const { key, url } of targets) {
      await page.route(url, () => {});
      const back = page.waitForRequest(url);
      await page.evaluate(key => {
        navigation.traverseTo(key).committed.catch(error => {
          if (error.name !== "AbortError") throw error;
        });
      }, key);
      pending = await back;
      assert.equal(pending.resourceType(), "fetch");
    }
    const stopped = page.waitForEvent("requestfailed", request => request === pending);
    await page.evaluate(() => window.stop());
    await stopped;
    for (const { url } of targets) await page.unroute(url);
    await page.waitForFunction(url => !navigation.transition && location.href === url, before.at(-1).url);
    assert.deepEqual(await entries(), before);
  }
  await stopBack(1);
  await check(billing, 0, 2);
  await page.goBack();
  await check(email, 420, 0);
  await page.goForward();
  await check(billing, 0, 2);
  const auth = "/docs/guides/authentication";
  await rail.locator(`a[href="${auth}"]`).click();
  await check(auth, 0, 2);
  await stopBack(2);
  await check(auth, 0, 2);
  await original.dispose();

  // Hold the first request open, then simulate the guide being removed.
  // Use one route throughout so request interception stays enabled.
  const slow = Promise.withResolvers();
  const attempts = [];
  await page.route(base + email, async route => {
    attempts.push(route.request().resourceType());
    if (attempts.length === 1) {
      await slow.promise;
      return route.continue();
    }
    return route.fulfill({
      status: 404, contentType: "text/html", body: "<main data-missing-guide></main>",
    });
  });
  const requested = page.waitForRequest(base + email);
  const emailLink = rail.locator(`a[href="${email}"]`);
  const router = "/docs/framework/page-router";
  try {
    await emailLink.evaluate(link => link.click());
    assert.equal((await requested).resourceType(), "fetch");
    await rail.locator(`a[href="${router}"]`).click();
    await article(page, router).waitFor();
  } finally {
    slow.resolve();
  }
  assert.equal(await rail.locator('[aria-current="page"]').getAttribute("href"), router);

  // Both the client fetch and the following document visit return 404.
  // Back must leave the error page.
  await emailLink.click();
  await page.locator("[data-missing-guide]").waitFor({ state: "attached" });
  assert.deepEqual(attempts, ["fetch", "fetch", "document"]);
  await page.unroute(base + email);
  await page.goBack();
  await article(page, router).waitFor();

  // A reload loses any in-memory record of the initial trailing slash.
  await page.goto(base + email + "/");
  await link.click();
  await article(page, billing).waitFor();
  await Promise.all([page.waitForEvent("load"), page.evaluate(() => location.reload())]);
  await page.goBack();
  await article(page, email).waitFor();
  // A trailing-slash alias can require a document visit. Its server-rendered
  // article is visible before the module listening for pageshow has run.
  await page.waitForLoadState("load");
  assert.equal(new URL(page.url()).pathname, email + "/");
  assert.equal(await rail.locator('[aria-current="page"]').getAttribute("href"), email);

  // Simulate restoring a frozen document that changed URL before its
  // article arrived. The reader must recover the URL's actual content.
  await page.evaluate(path => {
    history.replaceState(history.state, "", path);
    window.dispatchEvent(new PageTransitionEvent("pageshow", { persisted: true }));
  }, billing);
  await article(page, billing).waitFor();
  await page.waitForLoadState("load");

  // Start with a fresh document, then visit two different articles. The
  // second request can omit the shared layout even on its first visit.
  if (revision) {
    let key = "v1";
    for (const path of [email, billing]) {
      const received = page.waitForResponse(response => response.url() === base + path &&
        response.request().headers()["x-proa-client"] === "layout");
      await rail.locator(`a[href="${path}"]`).evaluate(node => node.click());
      const response = await received;
      assert.equal(response.request().headers()["x-proa-outlet"], key);
      assert.equal(response.headers()["content-type"], "application/vnd.proa.outlet.v1");
      const bytes = await response.body();
      const separator = bytes.indexOf(10);
      assert.ok(separator > 0);
      const frame = JSON.parse(bytes.subarray(0, separator));
      assert.equal(bytes.length - separator - 1, frame.bytes);
      if (key === "v1") {
        assert.equal(frame.layout.length, 2);
        assert.match(frame.key, /^v1\.[a-f0-9]{64}$/);
        key = frame.key;
      } else {
        assert.equal(frame.key, key);
        assert.equal(frame.layout, undefined);
      }
      await article(page, path).waitFor();
    }
  }

  // Another set of guides needs a new menu. The parent layout owns
  // the site header and search island, which survive the section change.
  const site = await page.evaluateHandle(() => ({
    header: document.querySelector("[data-site-header]"),
    search: document.querySelector("#search-modal"),
    previous: document.querySelector("main .docs-sidebar-content"),
  }));
  const menu = page.locator('main [data-component="docs-section-menu"]');
  await menu.locator("summary").click();
  await menu.locator('a[href="/docs/cli"]').click();
  await page.locator('main[data-docs-root="/docs/cli"] .docs-sidebar-content').waitFor();
  assert.ok(await site.evaluate(({ header, search, previous }) =>
    header.isConnected && search.isConnected && !previous.isConnected
  ), "A section switch must replace the docs menu and keep the parent layout");
  await site.dispose();
  // The persistent header must now skip to the new article.
  await page.locator('header a[href="#main-content"]').press("Enter");
  await page.locator('main[data-docs-root="/docs/cli"] article h1#main-content:focus').waitFor();

  const drawer = mobile.locator("#docs-mobile-navigation");
  await mobile.locator('[data-site-header] [popovertarget="docs-mobile-navigation"]').tap();
  await drawer.locator(`a[href="${email}"]`).tap();
  await article(mobile, email).waitFor();
  await drawer.waitFor({ state: "hidden" });
  assert.equal(await drawer.locator('[aria-current="page"]').getAttribute("href"), email);
}

async function assertCoverAlignment(page) {
  const { title, tagline, rootSize, fits, overhang } = await page.locator(".editorial-cover").evaluate(async cover => {
    await document.fonts.ready;
    const root = document.documentElement;
    const range = document.createRange();
    range.selectNodeContents(cover);
    const right = cover.getBoundingClientRect().right - parseFloat(getComputedStyle(cover).paddingRight);
    const rightmost = Math.max(...Array.from(range.getClientRects(), rect => rect.right));

    // Matching boxes can still leave several pixels before a large capital letter.
    const ctx = document.createElement("canvas").getContext("2d");
    const leftEdge = element => {
      range.selectNodeContents(element);
      const style = getComputedStyle(element);
      ctx.font = `${style.fontWeight} ${style.fontSize} ${style.fontFamily}`;
      const glyph = ctx.measureText(element.textContent.trim()[0]);
      return {
        box: element.getBoundingClientRect().left,
        ink: range.getClientRects()[0].left - glyph.actualBoundingBoxLeft,
      };
    };
    return {
      title: leftEdge(cover.querySelector("h1")),
      tagline: leftEdge(document.querySelector(".site-footer-brand + p")),
      rootSize: parseFloat(getComputedStyle(root).fontSize),
      fits: root.scrollWidth <= root.clientWidth,
      overhang: rightmost - right,
    };
  });
  const at = `${page.url()} at ${page.viewportSize().width}px with ${rootSize}px root text`;
  assert.ok(fits, `${at} overflows the viewport`);
  assert.ok(overhang <= 0.5, `${at} extends ${overhang}px into the right padding`);
  assert.ok(Math.abs(title.box - tagline.box) < 0.5, `${at} has left edges at ${title.box} and ${tagline.box}px`);
  assert.ok(Math.abs(title.ink - tagline.ink) <= 2 * (rootSize / 16),
    `${at} has visible text starting at ${title.ink} and ${tagline.ink}px`);
}
