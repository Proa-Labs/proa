// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

import assert from 'node:assert/strict';
import { linkedTest } from './linked.mjs';

linkedTest('effect-isolation', async ({ page, hydrate }) => {
    await page.evaluate(() => {
        globalThis.failures = [];
        globalThis.requests = [];
        globalThis.fetch = url => {
            requests.push(url);
            return new Promise(() => {});
        };
        window.addEventListener('error', event => {
            failures.push(event.error?.message ?? event.message);
            event.preventDefault();
        });
    });
    await hydrate();
    const read = () => page.locator('#answer, #saved, #selected, #count span').allTextContents();
    const clickTogether = (...ids) => page.evaluate(ids => {
        // Native clicks in one task put both owners in the same microtask.
        for (const id of ids) document.getElementById(id).click();
    }, ids);
    assert.equal(await page.locator('rsjs-island').count(), 2);
    assert.deepEqual(await read(), ['4', '1', 'first', '0']);
    await clickTogether('fail', 'count');
    assert.deepEqual(await read(), ['4', '2', 'first', '1']);
    await clickTogether('repair');
    assert.deepEqual(await read(), ['2', '2', 'first', '1']);
    await clickTogether('count', 'fail');
    assert.deepEqual(await read(), ['2', '3', 'first', '2']);

    // A query depending on the failed memo must stay on its prior key.
    // Recovery to the same quotient still needs to apply the new row.
    await clickTogether('fail-memo', 'count');
    assert.deepEqual(await read(), ['2', '3', 'first', '3']);
    await clickTogether('repair-memo');
    assert.deepEqual(await read(), ['2', '3', 'second', '3']);
    const { failures, requests } = await page.evaluate(() => ({
        failures: globalThis.failures, requests: globalThis.requests,
    }));
    assert.equal(failures.length, 3);
    for (const failure of failures) assert.match(failure, /zero/i);
    assert.deepEqual(requests, []);
});
