// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

// Start the independent host as described in examples/embedded-ui/README.md.
import assert from 'node:assert/strict';
import { chromium } from 'playwright';

const origin = new URL(process.argv[2] ?? 'http://127.0.0.1:5563').origin;
const browser = await chromium.launch();
try {
    const page = await browser.newPage();
    page.setDefaultTimeout(8000);
    const errors = [];
    page.on('pageerror', error => errors.push(error.message));
    page.on('requestfailed', request => errors.push(request.url()));
    page.on('response', response => {
        if (!response.ok()) errors.push(response.url());
    });

    await page.goto(origin);
    const sheet = await page.locator('link[rel="stylesheet"]').getAttribute('href');
    assert.match(sheet, /^\/_proa\/immutable\/styles\.[0-9a-f]+\.css$/);
    const css = await page.request.get(new URL(sheet, origin).href);
    assert.equal(css.status(), 200);
    assert.match(css.headers()['content-type'], /^text\/css/);
    assert.match(css.headers()['cache-control'], /immutable/);
    assert.equal(await page.locator('[data-counter]').evaluate(node => getComputedStyle(node).display), 'flex');

    const output = page.locator('output');
    assert.equal(await output.textContent(), '41');
    for (const next of ['42', '43']) {
        await page.getByRole('button').click();
        await output.filter({ hasText: next }).waitFor();
        assert.equal(await output.textContent(), next);
    }
    await page.reload();
    assert.equal(await output.textContent(), '41');
    assert.deepEqual(errors, []);

    const entry = await page.locator('script[type="module"][src]').first().getAttribute('src');
    const module = await page.request.get(new URL(entry + '?deferred', origin).href);
    assert.equal(module.status(), 200);
    assert.match(module.headers()['content-type'], /javascript/);
    for (const path of ['/manifest.json', '/index.html', '/public/styles.css', '/_proa/immutable/rsjs/missing.js']) {
        assert.equal((await page.request.get(origin + path)).status(), 404);
    }
} finally {
    await browser.close();
}
