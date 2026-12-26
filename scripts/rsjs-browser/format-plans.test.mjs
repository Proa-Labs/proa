// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

import assert from 'node:assert/strict';
import { linkedTest } from './linked.mjs';

linkedTest('format-plans', async ({ page, hydrate }) => {
    const read = () => page.evaluate(() => [...document.querySelectorAll('section')].map(row => [
        row.querySelector('button').textContent,
        row.querySelector('p').textContent,
        row.querySelector('p').title,
        row.querySelector('span').textContent,
        row.querySelector('span').title,
    ]));
    const expected = n => {
        const label = 'Item ' + String(n).padStart(2, '0');
        return [label, label, label, 'Active: ' + Boolean(n % 2), 'Active: '];
    };
    assert.deepEqual(await read(), [expected(1), expected(1)]);
    await page.evaluate(() => {
        const parse = JSON.parse;
        window.planParses = 0;
        JSON.parse = function (text, ...args) {
            if (typeof text === 'string' && text.startsWith('[{') && text.includes('"arg":')) {
                window.planParses++;
            }
            return parse.call(this, text, ...args);
        };
    });
    await hydrate();
    assert.deepEqual(await read(), [expected(1), expected(1)]);
    await page.evaluate(async () => {
        const buttons = document.querySelectorAll('button');
        for (let i = 0; i < 21; i++) {
            buttons[i % 2].click();
            await Promise.resolve();
        }
    });
    assert.deepEqual(await read(), [expected(12), expected(11)]);
    assert.equal(await page.evaluate(() => window.planParses), 0);
});
