// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

import assert from 'node:assert/strict';
import { linkedTest } from './linked.mjs';

linkedTest('keyed-moves', async ({ page, hydrate }) => {
    await page.evaluate(() => {
        const list = document.querySelector('#queue');
        window.rows = Array.from(list.children);
        window.moves = [];
        for (const name of ['moveBefore', 'insertBefore']) {
            const move = list[name];
            if (move) list[name] = function (node, ref) {
                window.moves.push([name, window.rows.indexOf(node)]);
                return move.call(this, node, ref);
            };
        }
        window.rows[1].focus();
    });
    await hydrate();
    const check = async (button, focus, fallback) => page.evaluate(({button, focus, fallback}) => {
        const { rows, moves } = window;
        const list = document.querySelector('#queue');
        if (fallback) list.moveBefore = undefined;
        if (focus != null) rows[focus].focus();
        if (button) document.querySelector('#' + button).click();
        return new Promise(resolve => queueMicrotask(() => resolve({
            focus: rows.indexOf(document.activeElement),
            order: Array.from(list.children, node => rows.indexOf(node)),
            moved: moves.splice(0),
        })));
    }, {button, focus, fallback});
    const method = await page.evaluate(() =>
        typeof document.querySelector('#queue').moveBefore === 'function' ? 'moveBefore' : 'insertBefore');
    assert.deepEqual(await check(null), { focus: 1, order: [0, 1, 2, 3], moved: [] });
    assert.deepEqual(await check('rotate'), { focus: 1, order: [1, 2, 3, 0], moved: [[method, 0]] });
    assert.deepEqual(await check('restore', 0), { focus: 0, order: [0, 1, 2, 3], moved: [[method, 0]] });
    assert.deepEqual(await check('rotate', 0, true), {
        focus: 0, order: [1, 2, 3, 0], moved: [['insertBefore', 0]],
    });

    // Supply a text control in a real row to exercise the compatibility
    // path even on browsers that implement atomic moveBefore.
    const edit = await page.evaluate(async () => {
        const field = document.createElement('input');
        field.value = 'still editing';
        window.rows[0].append(field);
        field.focus();
        field.setSelectionRange(3, 8, 'backward');
        document.querySelector('#restore').click();
        await Promise.resolve();
        return [document.activeElement === field, field.selectionStart, field.selectionEnd, field.selectionDirection];
    });
    assert.deepEqual(edit, [true, 3, 8, 'backward']);

    const cleanup = await page.evaluate(async () => {
        const { hydrate, dispose_hydrated } = await import('/rsjs-runtime.js');
        const owner = document.createElement('rsjs-island');
        owner.dataset.rsjsIslandRoot = 'row-child';
        window.rows[0].append(owner);
        let disposed = 0;
        const unregister = hydrate('row-child', () => () => { disposed++; });
        document.querySelector('#rotate').click();
        // Let detached-root observation run after the fallback move.
        await new Promise(resolve => setTimeout(resolve, 0));
        const afterMove = disposed;
        const explicit = dispose_hydrated('row-child', owner);
        unregister();
        return [afterMove, explicit, disposed];
    });
    assert.deepEqual(cleanup, [0, 1, 1]);

    // A blur listener can redirect focus outside a shadow root. Some
    // engines skip blur on removal, in which case ordinary focus restoration
    // should still work.
    for (const shadow of [true, false]) {
        const redirect = await page.evaluate(async shadow => {
            const { signal, bind_list } = await import('/rsjs-runtime.js');
            const host = document.body.appendChild(document.createElement('section'));
            const root = shadow ? host.attachShadow({ mode: 'open' }) : host;
            const list = root.appendChild(document.createElement('div'));
            list.moveBefore = undefined;
            const keys = signal([0, 1, 2]);
            const off = bind_list(list, () => keys.get(), {
                key: k => k, create: () => document.createElement('input'), deps: [keys],
            });
            const field = list.firstChild;
            const outside = document.querySelector('#restore');
            let redirected = false;
            field.focus();
            field.addEventListener('blur', () => {
                outside.focus();
                redirected = document.activeElement === outside;
            }, { once: true });
            keys.set([1, 2, 0]);
            await Promise.resolve();
            const result = redirected ? document.activeElement === outside
                : field.getRootNode().activeElement === field;
            off();
            host.remove();
            return { redirected, result };
        }, shadow);
        assert.ok(redirect.result, JSON.stringify({ shadow, ...redirect }));
    }
});
