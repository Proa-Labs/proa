// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

import assert from 'node:assert/strict';
import { linkedTest } from './linked.mjs';

linkedTest('settled-queries', async ({ page, hydrate }) => {
    // Record requests synchronously, including any request immediately abandoned.
    await page.evaluate(() => {
        const fetch = window.fetch;
        window.reads = [];
        window.fetch = (url, options) => {
            if (new URL(url, location.href).pathname !== '/api/quote') return fetch(url, options);
            window.reads.push(options.method);
            return Promise.resolve(Response.json('updated'));
        };
    });
    await hydrate();
    assert.deepEqual(await page.evaluate(() => window.reads), []);
    await page.click('#change');
    await page.waitForFunction(() => document.querySelector('#quote').textContent === 'updated');
    assert.equal(await page.textContent('#total'), '12');
    const result = await page.evaluate(async () => {
        const { get_entry } = await import('/rsjs-runtime-query.js');
        return {
            reads: window.reads,
            mixed: !!get_entry(['quote', 3, 4]),
            current: get_entry(['quote', 3, 12])?.data,
        };
    });
    assert.deepEqual(result, { reads: ['GET'], mixed: false, current: 'updated' });

    // Switching back reuses the server seed. The mixed key must never exist.
    await page.click('#reset');
    assert.equal(await page.textContent('#quote'), 'initial');
    assert.deepEqual(await page.evaluate(() => window.reads), ['GET']);
});
