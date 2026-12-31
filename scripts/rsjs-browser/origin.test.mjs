// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

import assert from 'node:assert/strict';
import test from 'node:test';
import { fileURLToPath } from 'node:url';
import { chromium, firefox, webkit } from 'playwright';

const script = new URL('../../proa_cli/src/site_scaffold/templates/origin/public/origin.js', import.meta.url);

// Match the linked suite's browser selection without compiling a Cargo
// fixture. Here we exercise the script that ships in the offline template.
function starterTest(title, check) {
    for (const name of (process.env.RSJS_BROWSERS ?? 'chromium').split(',').map(s => s.trim())) {
        test(title + ' (' + name + ')', async t => {
            const browser = name === 'chrome'
                ? await chromium.launch({ channel: 'chrome' })
                : await ({ chromium, firefox, webkit })[name].launch();
            t.after(() => browser.close());
            await check(browser);
        });
    }
}

async function starter(browser, body) {
    const page = await browser.newPage();
    page.setDefaultTimeout(5000);
    const errors = [];
    page.on('pageerror', error => errors.push(error.message));
    await page.route('**/*', route => route.fulfill({
        contentType: 'text/html',
        body,
    }));
    await page.route('**/origin.js', route => route.fulfill({
        contentType: 'text/javascript', path: fileURLToPath(script),
    }));
    await page.goto('http://localhost/');
    return { page, errors };
}

starterTest('ORIGIN announces only the latest clipboard result for each control', async browser => {
    const { page, errors } = await starter(browser,
        '<div data-header-tools><button data-dialog-trigger>Open</button></div>' +
        '<span data-md-status></span><span data-command-status></span>');
    await page.evaluate(() => {
        // Never open the live feed or touch the system clipboard.
        window.WebSocket = undefined;
        window.writes = [];
        Object.defineProperty(navigator, 'clipboard', {
            configurable: true,
            value: {
                writeText: text => new Promise((resolve, reject) => writes.push({ text, resolve, reject })),
            },
        });
    });
    await page.addScriptTag({ type: 'module', url: '/origin.js' });

    // Dispatch the same events as the two RSJS islands. Simulate permission
    // prompts that resolve late, fail, and succeed after a retry.
    const status = () => page.locator('[data-md-status], [data-command-status]').allTextContents();
    const copy = (kind, detail) => page.evaluate(([kind, detail]) => {
        document.dispatchEvent(new CustomEvent('origin:copy-' + kind, { detail }));
    }, [kind, detail]);
    await copy('markdown', '# Title\n');
    await copy('command', 'curl example.org');
    assert.deepEqual(await status(), ['', '']);
    assert.deepEqual(await page.evaluate(() => writes.map(w => w.text)), ['# Title\n', 'curl example.org']);
    await page.evaluate(() => writes[1].reject(new Error('Denied')));
    assert.match((await status())[1], /failed/i);
    await copy('markdown', '# Retry\n');
    await page.evaluate(() => writes[2].resolve());
    await page.evaluate(() => writes[0].reject(new Error('Earlier request')));
    assert.match((await status())[0], /copied/i);
    assert.match((await status())[1], /failed/i);
    await page.locator('[data-dialog-trigger]').press('Enter');
    assert.equal((await status())[0], '');
    assert.match((await status())[1], /failed/i);
    await copy('command', 'curl example.org');
    assert.equal((await status())[1], '');
    await page.evaluate(() => writes[3].resolve());
    assert.match((await status())[1], /copied/i);
    // Insecure contexts can lack the API entirely. A double tap needs a
    // fresh live region update even when both attempts throw synchronously.
    await page.evaluate(() => {
        Object.defineProperty(navigator, 'clipboard', { value: undefined });
    });
    await copy('command', 'curl example.org');
    assert.match((await status())[1], /failed/i);
    const cleared = await page.evaluate(() => {
        for (let i = 0; i < 2; i++) {
            document.dispatchEvent(new CustomEvent('origin:copy-command', { detail: 'curl example.org' }));
        }
        return document.querySelector('[data-command-status]').textContent;
    });
    assert.equal(cleared, '');
    await page.waitForFunction(() => document.querySelector('[data-command-status]').textContent);
    assert.match((await status())[1], /failed/i);
    await page.evaluate(() => {
        Object.defineProperty(navigator, 'clipboard', {
            value: { writeText: () => new Promise(resolve => { window.finish = resolve; }) },
        });
    });
    await copy('markdown', '# Pending');
    await page.locator('[data-dialog-trigger]').click();
    await page.evaluate(() => finish());
    assert.equal((await status())[0], '');
    assert.deepEqual(errors, []);
});

starterTest('ORIGIN keeps existing rows and pauses all live readings together', async browser => {
    const { page, errors } = await starter(browser, `
        <span data-feed-status></span><span data-feed-dot></span><span data-clock></span>
        <span data-rate-announce></span><div data-spark></div>
        <template data-event-template><div>
            <span data-headline></span><span data-explanation></span>
            <span data-raw></span><span data-time></span>
        </div></template>
        <div data-events></div><table><tbody data-tape></tbody></table>
        <span data-lab-server></span><div data-lab-verdict hidden></div>
        <div data-flood-table hidden><table><tbody data-flood-rows></tbody></table></div>`);
    await page.clock.install();
    await page.evaluate(() => {
        window.measurements = [];
        window.fetch = () => new Promise(resolve => measurements.push(millis =>
            resolve({ json: () => ({ millis, profile: 'release' }) })));
        window.WebSocket = class {
            constructor() { window.feed = this; }
        };
    });
    await page.addScriptTag({ type: 'module', url: '/origin.js' });
    const send = async i => {
        await page.clock.fastForward(4000);
        await page.evaluate(i => {
            const prefix = '192.0.2.' + i + '/32';
            const data = i % 2 ? { announcements: [{ prefixes: [prefix] }] } : { withdrawals: [prefix] };
            feed.onmessage({ data: JSON.stringify({ type: 'ris_message', data }) });
        }, i);
    };
    const dispatch = (event, detail) => page.evaluate(([event, detail]) => {
        document.dispatchEvent(new CustomEvent('origin:' + event, { detail }));
    }, [event, detail]);
    await send(1);
    const original = await page.locator('[data-tape] tr').elementHandle();
    await send(2);
    assert.ok(await original.evaluate(row => row.isConnected));
    await dispatch('pause');
    const snapshot = () => page.locator('body').innerHTML();
    const paused = await snapshot();
    await send(3);
    assert.equal(await snapshot(), paused);
    await dispatch('pause');
    await dispatch('filter', 'removed');
    for (let i = 4; i <= 35; i++) await send(i);
    const prefixes = () => page.locator('[data-tape] td:nth-child(3)').allTextContents();
    const all = Array.from({ length: 30 }, (_, i) => '192.0.2.' + (35 - i) + '/32');
    assert.deepEqual(await prefixes(), all.filter((_, i) => i % 2));
    await dispatch('filter', 'all');
    assert.deepEqual(await prefixes(), all);
    assert.equal(await page.locator('[data-events] > *').count(), 9);

    // The render lab temporarily stops sampling. A minute with no samples
    // must not be counted as a minute of zero traffic.
    await dispatch('flood', '1000');
    assert.equal(await page.locator('[data-flood-rows] tr').count(), 1000);
    await page.clock.fastForward(65000);
    await dispatch('flood', '0');
    await send(36);
    await page.clock.fastForward(1500);
    assert.equal(await page.locator('[data-rate-announce]').textContent(), '—');

    // A stale server response must not be paired with a newer table.
    await dispatch('flood', '1000');
    await page.evaluate(() => measurements[1](25));
    await page.evaluate(() => measurements[0](50));
    assert.equal(await page.locator('[data-lab-server]').textContent(), '25.0 ms');
    await dispatch('flood', '0');
    assert.ok(await page.locator('[data-flood-table]').isHidden());
    assert.deepEqual(errors, []);
});
