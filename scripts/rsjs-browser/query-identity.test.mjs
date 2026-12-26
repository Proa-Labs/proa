// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

import assert from 'node:assert/strict';
import { linkedTest } from './linked.mjs';

linkedTest('query-identity', async ({ page, hydrate }) => {
    const read = () => page.locator('p').allTextContents();
    const expected = ['even', 'odd', 'café', 'odd', 'small', 'signed', 'penultimate', 'last', 'optional'];
    assert.deepEqual(await read(), expected);
    await page.evaluate(() => {
        globalThis.requests = [];
        globalThis.fetch = (url, init) => {
            requests.push([init?.method, String(url)]);
            if (init?.method === 'POST') return Promise.resolve(Response.json({}));
            return new Promise(() => {});
        };
    });
    await hydrate();
    assert.deepEqual(await read(), expected);
    await page.getByRole('button', { name: 'Select first' }).click();
    assert.deepEqual(await read(), expected.with(3, 'even'));
    await page.getByRole('button', { name: 'Select second' }).click();
    assert.deepEqual(await read(), expected);
    assert.deepEqual(await page.evaluate(() => requests), []);

    // Look up the generated mutations by their public JS keys. The first
    // uses a literal and the second uses server-evaluated metadata.
    await page.evaluate(async () => {
        const { rsjs } = await import('/rsjs-runtime-query.js');
        await rsjs.mutation(['save', 9007199254740993n]).run('update');
    });
    const afterSave = expected.with(1, '').with(3, '');
    assert.deepEqual(await read(), afterSave);
    await page.evaluate(async () => {
        const { rsjs } = await import('/rsjs-runtime-query.js');
        await rsjs.mutation(['save', 18446744073709551615n]).run('update');
    });
    assert.deepEqual(await read(), afterSave.with(7, ''));
    assert.deepEqual(await page.evaluate(() => requests), [
        ['POST', '/api/save'], ['POST', '/api/save-last'],
    ]);
});
