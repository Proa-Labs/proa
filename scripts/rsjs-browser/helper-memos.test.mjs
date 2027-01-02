// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

import assert from 'node:assert/strict';
import { linkedTest } from './linked.mjs';

linkedTest('helper-memos', async ({ page, hydrate }) => {
    // The formatters start with the same layout. A float specialization
    // must never change the integer's spelling.
    const checkSelection = async (price, count) => {
        assert.equal(await page.locator('#selected').textContent(), price);
        assert.equal(await page.locator('#badge').textContent(), price ? '' : 'fallback');
        assert.equal(await page.locator('#has-choice').textContent(), price ? 'false' : 'true');
        assert.equal(await page.locator('#sold-out').textContent(), price ? 'false' : 'true');
        assert.equal(await page.locator('#nested-rate').textContent(), price ? '0.1' : '0.5');
        assert.equal(await page.locator('#mirrored-rate').textContent(), price ? '0.1' : '7.0');
        assert.equal(await page.locator('#computed-rate').textContent(), price ? '0.1' : '7.0');
        assert.equal(await page.locator('#fallback-rate').textContent(), price ? '0.1' : '0.5');
        assert.equal(await page.locator('#rate').getAttribute('title'), price ? '0.1' : null);
        assert.equal(await page.locator('#rate').textContent(), price ? '0.1' : '');
        assert.equal(await page.locator('#conditional').textContent(), price);
        assert.equal(await page.locator('#wrapped').textContent(), price);
        assert.equal(await page.locator('#encoded').textContent(), price ? 'Y2Fmw6k=' : 'YWJj');
        assert.equal(await page.locator('#decoded').textContent(), price ? 'café' : 'abc');
        assert.equal(await page.locator('#remaining').textContent(), price ? '9' : '0');
        assert.equal(await page.locator('#units').textContent(), price ? '9' : '0');
        const nextBatch = page.locator('#next-batch');
        assert.equal(await nextBatch.isVisible(), Boolean(price));
        assert.equal(await nextBatch.textContent(), price ? '9007199254740998' : '1');
        assert.equal(await page.locator('#rechecked').textContent(), price);
        assert.equal(await page.locator('#selected').getAttribute('title'), price ? 'Details' : null);
        const label = count === '5' ? 'shop' : 'cart';
        const quantity = count.padStart(2, '0');
        const summary = `<${label}> & "${price}" ${quantity} 0.1 ${Boolean(price)}`;
        assert.equal(await page.locator('#summary').textContent(), summary);
        assert.equal(await page.locator('#summary').getAttribute('title'), summary);
        assert.equal(await page.locator('#summary shop, #summary cart').count(), 0);
    };
    const check = async (price, count) => {
        await checkSelection(price, count);
        const label = count === '5' ? 'shop' : 'cart';
        assert.equal(await page.locator('#label').getAttribute('title'), label);
        assert.equal(await page.locator('#label').textContent(), `${label} / ${label}`);
        assert.equal(await page.locator('#mixed').textContent(), price);
        assert.equal(await page.locator('#plain').textContent(), price);
        assert.equal(await page.locator('#optional').textContent(), price);
        assert.equal(await page.locator('#price').textContent(), `value ${price}`);
        assert.equal(await page.locator('#price').getAttribute('title'), `value ${price}`);
        assert.equal(await page.locator('#items').textContent(), `value ${count}`);
        assert.equal(await page.locator('#has-note').textContent(), 'true');
        assert.equal(await page.locator('#has-code').textContent(), 'false');
        assert.equal(await page.locator('#available-empty').textContent(), 'false');
        assert.equal(await page.locator('#pending-empty').textContent(), 'true');
        assert.equal(await page.locator('#preset-empty').textContent(), 'false');
        assert.equal(await page.locator('#caption').textContent(), `${count} items`);
        assert.equal(await page.locator('#direct').textContent(), `value ${price}`);
    };
    await check('1e40', '5');
    await hydrate();
    await check('1e40', '5');
    await page.click('#toggle');
    assert.equal(await page.locator('#remaining').textContent(), '');
    await page.click('#toggle');
    await page.click('#change');
    await check('7.0', '7');
    await page.click('#toggle');
    await checkSelection('', '7');
    assert.equal(await page.locator('#mixed').textContent(), '7.0');
    await page.click('#toggle');
    await checkSelection('7.0', '7');
    // Each handler starts numbering locals at zero. The same local ID
    // carries a floating-point price in one handler and a count in the other.
    await page.click('#show-price');
    await page.click('#show-count');
    assert.equal(await page.locator('#price-label').textContent(), 'value 7.0');
    assert.equal(await page.locator('#count-label').textContent(), 'value 7');
});
