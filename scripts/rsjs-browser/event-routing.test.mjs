// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

import assert from 'node:assert/strict';
import { linkedTest } from './linked.mjs';

linkedTest('event-routing', async ({ page, hydrate }) => {
    await hydrate();
    const read = id => page.locator('#' + id).textContent();
    await page.locator('#marked').click();
    assert.equal(await read('hovered'), 'true');
    assert.equal(await read('clicks'), '1');
    await page.locator('#both').click();
    assert.equal(await read('clicks'), '121');
    await page.locator('#stop').click();
    assert.equal(await read('clicks'), '1213');

    await page.locator('#child').focus();
    await page.locator('#group').focus();
    assert.equal(await read('focuses'), '1');
    assert.equal(await read('blurs'), '0');
    await page.locator('#child').focus();
    assert.equal(await read('focuses'), '1');
    assert.equal(await read('blurs'), '1');

    await page.locator('#child').hover();
    await page.locator('#marked').hover();
    assert.equal(await read('enters'), '1');
    assert.equal(await read('leaves'), '1');
    const scroll = async selector => {
        await page.locator(selector).evaluate(node => {
            node.addEventListener('scroll', () => { node.dataset.scrolled = 'yes'; }, { once: true });
            node.scrollTop = 10;
        });
        await page.waitForFunction(id => document.querySelector(id).dataset.scrolled, selector);
    };
    await scroll('#overflow');
    assert.equal(await read('scrolls'), '0');
    await scroll('#direct');
    assert.equal(await read('scrolls'), '1');

    await page.locator('summary').click();
    await page.waitForFunction(() => document.querySelector('#toggles').textContent === '1');
    await page.locator('#open').click();
    assert.equal(await read('before'), '1');

    await page.locator('#deferred').focus();
    assert.equal(await read('count'), '1');
    await page.locator('#child').focus();
    await page.locator('#deferred').focus();
    assert.equal(await read('count'), '2');
});
