// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

import assert from 'node:assert/strict';
import { linkedTest } from './linked.mjs';

linkedTest('timer-linking', async ({ page, hydrate }) => {
    await page.clock.install({ time: new Date('2026-01-01T00:00:00Z') });
    await page.clock.pauseAt(new Date('2026-01-01T00:01:00Z'));
    await page.evaluate(() => {
        // Track owner timers on the virtual clock. A detached binding alone
        // would hide a still-running interval from the rendered text checks.
        const live = new Set();
        window.activeTimers = () => live.size;
        const { setInterval, clearInterval, setTimeout, clearTimeout } = window;
        window.setInterval = (fn, ms, ...args) => {
            const id = setInterval(fn, ms, ...args);
            if (ms === 100) live.add(id);
            return id;
        };
        window.setTimeout = (fn, ms, ...args) => {
            if (ms !== 250) return setTimeout(fn, ms, ...args);
            const id = setTimeout(() => {
                live.delete(id);
                fn(...args);
            }, ms);
            live.add(id);
            return id;
        };
        window.clearInterval = id => { live.delete(id); clearInterval(id); };
        window.clearTimeout = id => { live.delete(id); clearTimeout(id); };
        const fetch = window.fetch;
        window.reads = 0;
        window.fetch = (url, options) => {
            if (new URL(url, location.href).pathname !== '/api/search') return fetch(url, options);
            window.reads++;
            return Promise.resolve(Response.json('updated'));
        };
    });
    const read = id => page.textContent('#' + id);
    const input = value => page.evaluate(value => {
        const node = document.querySelector('#search');
        node.value = value;
        node.dispatchEvent(new Event('input', { bubbles: true }));
        // A later DOM mutation must not change the event's snapshot.
        node.value = 'unrelated';
    }, value);
    assert.equal(await read('ticks'), '0');
    await hydrate();
    await page.evaluate(() => {
        document.querySelector('#files').dispatchEvent(new Event('change', { bubbles: true }));
        for (const button of document.querySelectorAll('.row')) {
            button.click();
            button.click();
        }
    });
    for (const value of ['c', 'ca', 'cat']) {
        await input(value);
        await page.clock.runFor(50);
    }
    await page.clock.runFor(199);
    assert.equal(await read('calls'), '0');
    assert.equal(await read('separate'), '2');
    assert.equal(await read('selected'), 'Second');
    assert.equal(await read('filename'), 'empty');
    assert.equal(await read('ticks'), '3');
    assert.equal(await page.evaluate(() => window.reads), 0);
    await page.clock.runFor(1);
    assert.equal(await read('calls'), '1');
    assert.equal(await read('text'), 'cat');
    assert.equal(await read('current'), 'search');
    assert.equal(await read('quote'), 'updated');
    assert.equal(await page.evaluate(() => window.reads), 1);
    assert.equal(await page.evaluate(() => window.activeTimers()), 1);
    // Disposing a row while the island remains mounted drops its pending call.
    await page.evaluate(() => {
        window.removedRow = document.querySelector('.row');
        window.removedRow.click();
        window.removedRow.remove();
    });
    await page.clock.runFor(250);
    assert.equal(await read('separate'), '2');
    await page.evaluate(() => document.querySelector('.row').after(window.removedRow));
    const beforeDispose = await read('ticks');
    await input('pending');
    await page.evaluate(() => {
        for (const button of document.querySelectorAll('.row')) button.click();
    });
    assert.equal(await page.evaluate(() => window.activeTimers()), 4);
    await page.evaluate(async () => {
        const { dispose_hydrated } = await import('/rsjs-runtime.js');
        dispose_hydrated();
    });
    assert.equal(await page.evaluate(() => window.activeTimers()), 0);
    await input('detached');
    assert.equal(await page.evaluate(() => window.activeTimers()), 0);
    await page.clock.runFor(1000);
    assert.equal(await page.evaluate(() => window.reads), 1);
    assert.equal(await read('ticks'), beforeDispose);
    assert.equal(await read('calls'), '1');
});
