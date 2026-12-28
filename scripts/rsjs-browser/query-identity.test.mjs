// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

import assert from 'node:assert/strict';
import { linkedTest } from './linked.mjs';

linkedTest('query-identity', async ({ page, hydrate }) => {
    const checkStatus = async () => {
        assert.equal(await page.locator('#save-state').getAttribute('title'), 'idle');
        assert.equal(await page.locator('#save-state').textContent(), 'success');
        assert.equal(await page.locator('#has-saved').textContent(), 'false');
    };
    await checkStatus();
    const read = () => page.locator('p').allTextContents();
    const comparison = () => page.locator('strong').allTextContents();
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
    assert.deepEqual(await comparison(), ['true', 'false']);
    await hydrate();
    await checkStatus();
    assert.deepEqual(await read(), expected);
    assert.deepEqual(await comparison(), ['true', 'false']);
    await page.getByRole('button', { name: 'Switch row' }).click();
    assert.deepEqual(await read(), expected.with(4, 'odd'));
    assert.deepEqual(await comparison(), ['false', 'true']);
    await page.getByRole('button', { name: 'Restore small' }).click();
    assert.deepEqual(await read(), expected);
    assert.deepEqual(await comparison(), ['true', 'false']);
    await page.getByRole('button', { name: 'Switch row' }).click();
    await page.getByRole('button', { name: 'Select from list' }).click();
    assert.deepEqual(await read(), expected);
    assert.equal(await page.locator('em').textContent(), 'true');
    // The match literal and a JSON query result must both equal the inferred ID.
    await page.getByRole('button', { name: 'Select first' }).click();
    assert.deepEqual(await read(), expected.with(3, 'even'));
    await page.getByRole('button', { name: 'Select second' }).click();
    assert.deepEqual(await read(), expected);
    const input = page.getByRole('textbox');
    await input.fill('9007199254740992');
    assert.deepEqual(await read(), expected.with(3, 'even'));
    await page.getByRole('button', { name: 'Restore second' }).click();
    assert.deepEqual(await read(), expected);
    assert.equal(await input.inputValue(), '9007199254740993');
    await input.fill('9007199254740992');
    assert.deepEqual(await read(), expected.with(3, 'even'));
    await input.fill('9007199254740993');
    assert.deepEqual(await read(), expected);
    assert.deepEqual(await page.evaluate(() => requests), []);

    // Look up the generated mutations by their public JS keys. The first
    // uses a literal and the second uses server-evaluated metadata.
    await page.evaluate(async () => {
        const { rsjs } = await import('/rsjs-runtime-query.js');
        await rsjs.mutation(['save', 9007199254740993n]).run('update');
    });
    assert.equal(await page.locator('#save-state').getAttribute('title'), 'success');
    assert.equal(await page.locator('#has-saved').textContent(), 'true');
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
