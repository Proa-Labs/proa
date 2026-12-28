// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

import assert from 'node:assert/strict';
import { afterEach, beforeEach, test } from 'node:test';
import {
    dispose_page_query_state, get_entry, rebind_query, register_mutation,
    register_query, rsjs, set_data,
} from './rsjs-runtime-query.js';

const original = { fetch: globalThis.fetch, now: Date.now };
const key = ['counter'];
const config = { key, fetcher: '/counter', island: 'counter', query_id: 0 };
const observe = options => register_query({ ...config, options });
const listen = handle => handle.subscribe(() => {});
const dispatch = event => window.dispatchEvent(new Event(event));
const done = () => get_entry(key).in_flight;
let now, requests, tables;

function table(state = {}) {
    return {
        tagName: 'SCRIPT', type: 'application/json',
        textContent: JSON.stringify({
            queries: [{ key, state: { data: 0, data_updated_at: 0, ...state } }],
        }),
    };
}

beforeEach(() => {
    now = 0;
    Date.now = () => now;
    tables = [table()];
    globalThis.document = {
        querySelectorAll: selector => selector.includes('rsjs-query-seed-table') ? tables : [],
        getElementById: id => id === 'rsjs-query-seed-table' ? tables[0] : null,
    };
    globalThis.window = new EventTarget();
    requests = [];
    globalThis.fetch = async url => {
        requests.push(url);
        if (url === '/save') return new Response(null, { status: 422 });
        return Response.json(requests.length);
    };
});

afterEach(() => {
    dispose_page_query_state();
    Date.now = original.now;
    globalThis.fetch = original.fetch;
    delete globalThis.document;
    delete globalThis.window;
});

test('public lookup, sibling islands and multiple bindings reuse a zero-window seed until focus', async () => {
    const early = rsjs.query(key);
    assert.equal(early.data(), 0);
    listen(early);
    const q = observe({ refetch_on_focus: true });
    listen(q);
    listen(q);
    await Promise.resolve();
    now++;
    listen(register_query({ ...config, island: 'sibling' }));
    assert.equal(q.is_stale(), false);
    assert.equal(q.data_updated_at(), 0);
    dispatch('online');
    assert.deepEqual(requests, []);
    dispatch('focus');
    await done();
    assert.deepEqual(requests, ['/counter']);
    assert.equal(q.data(), 1);
    assert.equal(q.is_stale(), true);
});

test('epoch zero is a valid client timestamp for a refetch or set_data', async () => {
    const q = observe({ refetch_on_reconnect: true });
    listen(q);
    dispatch('online');
    await done();
    assert.deepEqual(requests, ['/counter']);
    assert.equal(q.is_stale(), true);
    set_data(key, 42);
    const slow = observe({ stale_time_ms: 100 });
    assert.equal(slow.is_stale(), false);
    now = 100;
    assert.equal(slow.is_stale(), true);
    listen(slow);
    await done();
    assert.equal(slow.is_stale(), false);
    assert.equal(q.is_stale(), true);
});

for (const event of ['focus', 'online']) {
    for (const client of [false, true]) {
        test(`reset a ${client ? 'client fetch' : 'seed'} and recover on ${event}`, async () => {
            const q = observe({ refetch_on_focus: true, refetch_on_reconnect: true, stale_time_ms: 100 });
            listen(q);
            now = 25;
            if (client) await q.refetch();
            const reset = register_mutation({
                key: ['reset'], runner: '/reset', invalidates: [key],
                options: { on_success_invalidate_strategy: 'reset' },
            });
            await reset.run({});
            assert.equal(q.data(), undefined);
            assert.equal(q.data_updated_at(), 0);
            assert.equal(q.is_stale(), true);
            dispatch(event);
            await done();
            assert.deepEqual(requests, [...(client ? ['/counter'] : []), '/reset', '/counter']);
            assert.equal(q.data(), requests.length);
        });
    }
}

test('a write after a reset starts a new freshness window without clearing real invalidations', async () => {
    const options = { refetch_on_focus: true, stale_time_ms: 100 };
    const q = observe(options);
    await q.refetch();
    const reset = register_mutation({
        key: ['reset'], runner: '/reset', invalidates: [key],
        options: { on_success_invalidate_strategy: 'reset' },
    });
    await reset.run({});
    now = 25;
    set_data(key, 42);
    assert.equal(q.is_stale(), false);
    const unsubscribe = listen(observe(options));
    dispatch('focus');
    assert.deepEqual(requests, ['/counter', '/reset']);
    assert.equal(q.data(), 42);
    now = 125;
    assert.equal(q.is_stale(), true);
    unsubscribe();
    q.invalidate();
    set_data(key, 43);
    assert.equal(q.is_stale(), true);
});

test('a streaming placeholder has no age before the first complete snapshot', async () => {
    tables = [];
    now = 5000;
    const q = register_query({
        key, fetcher: { url: '/text', response: 'text' },
        options: { stream_text: true, stale_time_ms: 100 },
    });
    listen(q);
    assert.equal(q.data(), '');
    assert.equal(q.is_stale(), false);
    await done();
    assert.equal(q.data(), '1');
    now += 100;
    assert.equal(q.is_stale(), true);
});

test('only enabled observers use their own seed age for resume events', async () => {
    listen(observe({}));
    const slow = observe({ stale_time_ms: 100, refetch_on_reconnect: true });
    listen(slow);
    now = 99;
    dispatch('online');
    now++;
    assert.equal(slow.is_stale(), true);
    dispatch('focus');
    assert.deepEqual(requests, []);
    dispatch('online');
    await done();
    assert.deepEqual(requests, ['/counter']);
    assert.equal(slow.is_stale(), false);
});

for (const invalidation of ['wire', 'imperative']) {
    test(invalidation + ' invalidation before the first subscription still refetches', async () => {
        if (invalidation === 'wire') tables = [table({ is_stale: true })];
        const q = observe({});
        if (invalidation === 'imperative') q.invalidate();
        assert.ok(q.is_stale());
        listen(q);
        await done();
        assert.deepEqual(requests, ['/counter']);
    });
}

test('a rejected optimistic update restores the original seed and expiry', async () => {
    const q = observe({ stale_time_ms: 100, refetch_on_focus: true });
    listen(q);
    now = 50;
    const save = register_mutation({
        key: ['save'], runner: '/save', invalidates: [key],
        options: { optimistic_update: 99 },
    });
    const request = save.run({});
    assert.equal(q.data(), 99);
    await assert.rejects(request, /422/);
    assert.equal(q.data(), 0);
    assert.equal(q.is_stale(), false);
    now = 100;
    assert.equal(q.is_stale(), true);
    dispatch('focus');
    await done();
    assert.deepEqual(requests, ['/save', '/counter']);
});

for (const first of [0, 1]) {
    test(`overlapping failed edits restore the seed when edit ${first} rejects first`, async () => {
        const q = observe({ stale_time_ms: 100 });
        listen(q);
        now = 50;
        const failures = [];
        globalThis.fetch = () => new Promise(resolve => {
            failures.push(() => resolve(new Response(null, { status: 422 })));
        });
        const edits = [1, 2].map(value => register_mutation({
            key: ['save', value], runner: '/save', invalidates: [key],
            options: { optimistic_update: value },
        }).run({}));
        assert.equal(q.data(), 2);
        failures[first]();
        await assert.rejects(edits[first], /422/);
        assert.equal(q.data(), first === 0 ? 2 : 1);
        failures[1 - first]();
        await assert.rejects(edits[1 - first], /422/);
        assert.equal(q.data(), 0);
        assert.equal(q.is_stale(), false);
        now = 100;
        assert.equal(q.is_stale(), true);
    });
}

test('a completed GET replaces the seed underneath a rejected draft', async () => {
    const q = observe({ stale_time_ms: 100 });
    let reject;
    globalThis.fetch = url => url === '/save'
        ? new Promise(resolve => { reject = () => resolve(new Response(null, { status: 422 })); })
        : Promise.resolve(Response.json(18));
    const save = register_mutation({
        key: ['save'], runner: '/save', invalidates: [key],
        options: { optimistic_update: 99 },
    });
    const edit = save.run({});
    now = 51;
    await q.refetch();
    assert.equal(q.data(), 99);
    reject();
    await assert.rejects(edit, /422/);
    assert.equal(q.data(), 18);
    assert.equal(q.data_updated_at(), 51);
    assert.equal(get_entry(key).seeded_at, null);
});

for (const trigger of ['late observer', 'live key rebind']) {
    test(trigger + ' refetches a seed once its positive window expires', async () => {
        const options = { stale_time_ms: 100 };
        const q = observe(options);
        listen(q);
        const other = ['other'];
        if (trigger === 'live key rebind') {
            set_data(other, 2);
            rebind_query(q, { ...config, key: other, options });
        }
        assert.deepEqual(requests, []);
        now = 100;
        if (trigger === 'live key rebind') rebind_query(q, { ...config, options });
        else listen(observe(options));
        await done();
        assert.deepEqual(requests, ['/counter']);
        assert.equal(q.data(), 1);
    });
}

test('adjacent island state is fresh until its focus window expires', async () => {
    tables = [];
    const script = {
        tagName: 'SCRIPT', type: 'application/json',
        getAttribute: name => ({ type: 'application/json', 'data-rsjs-island-queries': config.island })[name],
        textContent: JSON.stringify({ 0: { data: 7, data_updated_at: 0 } }),
    };
    const root = { getAttribute: () => null, nextElementSibling: script };
    const q = register_query({
        ...config, root, options: { stale_time_ms: 100, refetch_on_focus: true },
    });
    listen(q);
    dispatch('focus');
    assert.deepEqual(requests, []);
    assert.equal(q.data(), 7);
    now = 100;
    dispatch('focus');
    await done();
    assert.equal(q.data(), 1);
});

test('only the original document table predates lazy hydration', async () => {
    // A fresh module sees the page table already in the document.
    now = performance.timeOrigin + 60000;
    const runtime = await import('./rsjs-runtime-query.js?lazy');
    const read = () => runtime.register_query({ ...config, options: { stale_time_ms: 5000 } });
    try {
        assert.equal(read().is_stale(), true);
        runtime.dispose_page_query_state();
        tables = [table({ data: 42 })];
        assert.equal(read().is_stale(), false);
        now += 5000;
        assert.equal(read().is_stale(), true);
    } finally {
        runtime.dispose_page_query_state();
    }
});

test('a streamed seed retains its discovery time through a later public lookup', async () => {
    now = performance.timeOrigin + 60000;
    tables[0].getAttribute = name => name === 'data-rsjs-seed-scope' ? 'fragment' : null;
    const runtime = await import('./rsjs-runtime-query.js?stream');
    try {
        runtime.rsjs.query(['unrelated']);
        now += 4900;
        assert.equal(runtime.rsjs.query(key).data(), 0);
        const q = runtime.register_query({ ...config, options: { stale_time_ms: 5000 } });
        assert.equal(q.is_stale(), false);
        now += 100;
        assert.equal(q.is_stale(), true);
    } finally {
        runtime.dispose_page_query_state();
    }
});
