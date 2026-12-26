// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

import assert from 'node:assert/strict';
import { linkedTest } from './linked.mjs';

linkedTest('form-bindings', async ({ page, hydrate }) => {
    const read = id => page.locator('#' + id).textContent();
    assert.equal(await page.inputValue('#negative'), '-3');
    assert.equal(await page.inputValue('#wide'), '42');
    await page.fill('#qty', '9');
    await page.fill('#wide', '09007199254740993');
    assert.equal(await page.inputValue('#bio'), '\nfirst & last');
    assert.equal(await page.inputValue('#price'), '10.0');
    await hydrate();
    await page.click('#native');
    await page.evaluate(() => new Promise(resolve => setTimeout(resolve, 0)));
    assert.equal(await read('price-state'), '10.0');
    await page.fill('#price', '-0.0');
    assert.equal(await read('price-state'), '-0.0');
    await page.fill('#note', 'new');
    assert.equal(await page.inputValue('#echo'), 'new');
    assert.equal(await read('values'), '9|9007199254740993|-3|7|-8|23');
    assert.equal(await page.inputValue('#wide'), '09007199254740993');
    assert.equal(await page.inputValue('#choose'), '+023');
    await page.fill('#qty', '3.5');
    await page.fill('#wide', '18446744073709551616');
    await page.fill('#negative', '-');
    await page.fill('#inferred', '-1');
    await page.fill('#signed', '2147483648');
    assert.equal(await read('values'), '9|9007199254740993|-3|7|-8|23');
    await page.fill('#negative', '-9223372036854775808');
    await page.fill('#inferred', '18446744073709551615');
    await page.fill('#signed', '-2147483648');
    await page.selectOption('#choose', '01');
    await page.fill('#count', '2147483648');
    assert.equal(await read('count-state'), '7');
    await page.fill('#count', '12');
    await page.click('#increment');
    assert.equal(await read('count-state'), '13');
    assert.equal(await read('values'), '10|9007199254740994|-9223372036854775808|18446744073709551615|-2147483648|23');
    assert.equal(await page.inputValue('#choose'), '+023');
    assert.equal(await page.inputValue('#wide'), '9007199254740994');

    const original = 'true|one|1.5|2|false';
    const verify = async (profile, extras) => {
        assert.equal(await read('profile-state'), profile);
        assert.equal(await read('extras'), extras);
        assert.equal(await page.isChecked('#standard'), profile.startsWith('true|'));
        assert.equal(await page.isChecked('#premium'), extras.startsWith('true|'));
        assert.equal(await page.isChecked('#other'), true);
    };
    await page.check('#premium');
    await verify('false|one|1.5|2|false', 'true|original|true');
    await page.click('#pick');
    await verify(original, 'false|original|true');
    await page.check('#guest');
    await verify('false|one|1.5|2|false', 'false|original|true');

    for (const reset of ['#native', '#restore']) {
        await page.check('#premium');
        await page.fill('#label', 'two');
        await page.fill('#amount', '3.5');
        await page.fill('#bio', 'edited');
        await page.fill('#price', '11.5');
        await page.fill('#price', 'incomplete');
        assert.equal(await read('price-state'), '11.5');
        assert.equal(await read('bio-state'), 'edited');
        await page.fill('#seats', '12');
        await page.selectOption('#plan', '01');
        await page.check('#subscribed');
        await page.fill('#email', 'edit');
        await verify('false|two|3.5|12|true', 'true|edit|true');
        await page.locator('#profile').evaluate(form => {
            form.addEventListener('reset', event => event.preventDefault(), { once: true });
        });
        await page.click(reset);
        await page.evaluate(() => new Promise(resolve => setTimeout(resolve, 0)));
        await verify('false|two|3.5|12|true', 'true|edit|true');
        assert.equal(await read('plan-state'), '1');
        await page.click(reset);
        await page.waitForFunction(expected => document.querySelector('#profile-state').textContent === expected, original);
        await verify(original, 'false|original|true');
        assert.equal(await page.inputValue('#email'), 'original');
        assert.equal(await page.inputValue('#plan'), '+02');
        assert.equal(await read('plan-state'), '2');
        assert.equal(await read('price-state'), '10.0');
        assert.equal(await page.inputValue('#bio'), '\nfirst & last');
        assert.equal(await read('bio-state'), '\nfirst & last');
    }

    // A round trip back to the same value is still a post-reset edit.
    await page.fill('#seats', '9');
    await page.click('#replace');
    await page.evaluate(() => new Promise(resolve => setTimeout(resolve, 0)));
    await verify('true|one|1.5|9|false', 'false|original|true');
    assert.equal(await page.inputValue('#seats'), '9');

    // A hidden value reflects the content attribute. It has no separate
    // default for reset to restore before a pending mirror write runs.
    await page.click('#save');
    await page.evaluate(() => new Promise(resolve => setTimeout(resolve, 0)));
    assert.equal(await page.inputValue('#record'), 'new');

    // The explicit post-reset selection wins in either binding order.
    for (const order of [[0, 1, 2], [2, 1, 0]]) {
        const selected = await page.evaluate(async order => {
            const { bind_input, signal } = await import('/rsjs-runtime.js');
            const form = document.body.appendChild(document.createElement('form'));
            const cells = [signal(true), signal(false), signal(false)];
            const radios = cells.map((cell, i) => {
                const node = document.createElement('input');
                node.type = 'radio';
                node.name = 'choice';
                node.defaultChecked = i === 0;
                return form.appendChild(node);
            });
            const release = order.map(i => bind_input(radios[i], 'checked', cells[i]));
            radios[1].click();
            await Promise.resolve();
            form.reset();
            cells[2].set(true);
            await new Promise(resolve => setTimeout(resolve, 0));
            const result = cells.map((cell, i) => [cell.peek(), radios[i].checked]);
            for (const dispose of release) dispose();
            form.remove();
            return result;
        }, order);
        assert.deepEqual(selected, [[false, false], [false, false], [true, true]]);
    }

    // Public bindings can also mount from an inert template. Both controls
    // move into a shadow tree during the same synchronous mount.
    const grouped = await page.evaluate(async () => {
        const { bind_input, signal } = await import('/rsjs-runtime.js');
        const template = document.createElement('template');
        template.innerHTML = '<form><input name="x" type="radio"><input name="x" type="radio"></form>';
        const controls = template.content.cloneNode(true);
        const radios = Array.from(controls.querySelectorAll('input'));
        const cells = radios.map(() => signal(false));
        const dispose = radios.map((radio, i) => bind_input(radio, 'checked', cells[i]));
        const shadow = document.body.appendChild(document.createElement('div')).attachShadow({ mode: 'open' });
        shadow.appendChild(controls);
        await Promise.resolve();
        const read = () => radios.map((radio, i) => [radio.checked, cells[i].peek()]);
        cells[0].set(true);
        cells[1].set(true);
        await new Promise(resolve => setTimeout(resolve, 0));
        const first = read();
        radios[0].click();
        const second = read();
        radios[0].form.reset();
        await new Promise(resolve => setTimeout(resolve, 0));
        const third = read();
        for (const off of dispose) off();
        return [first, second, third];
    });
    assert.deepEqual(grouped, [
        [[false, false], [true, true]],
        [[true, true], [false, false]],
        [[false, false], [false, false]],
    ]);
});
