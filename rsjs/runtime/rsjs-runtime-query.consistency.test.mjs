// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

import assert from 'node:assert/strict';
import { afterEach, test } from 'node:test';
import { setImmediate as tick } from 'node:timers/promises';
import {
    dispose_page_query_state, dispose_query, get_entry, rebind_query,
    register_mutation, register_query, rsjs, set_data,
} from './rsjs-runtime-query.js';

const original = globalThis.fetch;
afterEach(() => {
    dispose_page_query_state();
    globalThis.fetch = original;
});

const key = ['cart', 42];
const config = { key, fetcher: '/cart', options: { stale_time_ms: 60000 } };
const unavailable = () => new Response(null, { status: 503 });

function pending_reads() {
    const reads = [];
    globalThis.fetch = url => url === '/save'
        ? Promise.resolve(Response.json('saved'))
        : new Promise(resolve => reads.push(resolve));
    return reads;
}

test('public snapshot reads and completed subscriptions retain no observers', () => {
    set_data(key, 'initial');
    const entry = get_entry(key);
    for (let i = 0; i < 10000; i++) {
        assert.equal(rsjs.query(key).getSnapshot(), 'initial');
        rsjs.query(key).subscribe(() => {})();
    }
    assert.equal(entry.observers.size, 0);
    assert.equal(entry.active_observers.size, 0);
    assert.equal(entry.subscribers.size, 0);
    const public_handle = rsjs.query(key);
    const seen = [];
    const listen = () => public_handle.subscribe(value => seen.push(value));
    const off = listen();
    const other = listen();
    assert.equal(entry.observers.size, 1);
    off();
    off();
    set_data(key, 'one');
    other();
    assert.equal(entry.observers.size, 0);
    set_data(key, 'two');
    const again = listen();
    set_data(key, 'three');
    again();
    assert.deepEqual(seen, ['one', 'three']);
    const registered = register_query(config);
    assert.equal(entry.observers.size, 1);
    assert.ok(dispose_query(registered));
    assert.equal(entry.observers.size, 0);
    dispose_page_query_state();
    assert.throws(listen, /query-disposed/);
    assert.throws(() => rebind_query(public_handle, config), /query-rebind-handle/);
    assert.equal(dispose_query(public_handle), false);
});

test('a public snapshot handle stays attached across a provisional entry rollback', async () => {
    const reads = pending_reads();
    const mutation = register_mutation({
        key: ['create'], runner: '/create', invalidates: [key],
        options: { optimistic_update: 'draft' },
    });
    const request = mutation.run({});
    const cart = rsjs.query(key);
    assert.equal(cart.data(), 'draft');
    reads[0](new Response(null, { status: 422 }));
    await assert.rejects(request, /422/);
    assert.equal(cart.data(), undefined);
    assert.equal(get_entry(key).observers.size, 0);
    set_data(key, 'saved');
    assert.equal(cart.getSnapshot(), 'saved');
    assert.ok(dispose_query(cart));
    assert.throws(() => cart.subscribe(() => {}), /query-disposed/);
});

for (const qty of [1, 2]) {
    test('writing quantity ' + qty + ' after an error publishes recovery exactly once', async () => {
        globalThis.fetch = async () => unavailable();
        const initial = { qty: 1 };
        set_data(key, initial);
        const cart = register_query(config);
        const seen = [];
        cart.subscribe(data => seen.push([cart.status(), data, cart.error()]));
        await assert.rejects(cart.refetch(), /503/);
        assert.equal(seen.at(-1)[0], 'error');
        const count = seen.length;
        set_data(key, { qty });
        const current = cart.getSnapshot();
        if (qty === 1) assert.equal(current, initial);
        set_data(key, { qty });
        assert.equal(cart.getSnapshot(), current);
        assert.deepEqual(seen.slice(count), [['success', { qty }, undefined]]);
    });
}

for (const fail of [false, true]) {
    test('a superseded ' + (fail ? 'failure' : 'success') + ' waits for a subscriber to revalidate', async () => {
        const reads = pending_reads();
        set_data(key, 'equal');
        const cart = register_query(config);
        const request = cart.refetch();
        set_data(key, 'equal');
        assert.equal(cart.refetch(), request);
        reads[0](fail ? unavailable() : Response.json('older'));
        if (fail) await assert.rejects(request, /503/);
        else assert.equal(await request, 'equal');
        assert.equal(cart.status(), 'success');
        assert.equal(cart.error(), undefined);
        assert.ok(cart.is_stale());
        assert.equal(reads.length, 1);
        cart.subscribe(() => {});
        cart.subscribe(() => {});
        assert.equal(reads.length, 2);
        reads[1](Response.json('fresh'));
        assert.equal(await cart.refetch(), 'fresh');
        assert.ok(!cart.is_stale());
    });
}

for (const mode of ['set_data', 'optimistic', 'reset']) {
    test(mode + ' keeps a confirmed save visible even if revalidation fails', async () => {
        const reads = pending_reads();
        set_data(key, 'initial');
        const cart = register_query(config);
        const seen = [];
        cart.subscribe(data => seen.push(data));
        const request = cart.refetch().catch(() => {});
        const save = register_mutation({
            key: ['save'], runner: '/save', invalidates: [key],
            options: mode === 'optimistic'
                ? { optimistic_update: 'saved' }
                : { on_success_invalidate_strategy: mode === 'reset' ? 'reset' : 'refetch' },
        });
        const confirmed = await save.run({});
        if (mode !== 'optimistic') set_data(key, confirmed);
        assert.equal(cart.data(), 'saved');
        reads[0](Response.json('older'));
        await request;
        assert.equal(cart.data(), 'saved');
        assert.ok(!seen.includes('older'));
        if (mode === 'reset') {
            assert.equal(reads.length, 1);
            assert.ok(cart.is_success());
            return;
        }
        assert.equal(reads.length, 2);
        assert.ok(cart.is_refetching());
        reads[1](unavailable());
        await assert.rejects(cart.refetch(), /503/);
        assert.equal(cart.data(), 'saved');
        assert.ok(cart.is_error());
        assert.ok(cart.is_stale());
        assert.equal(reads.length, 2);
    });
}

test('late stream chunks and progress never reach the cache after a plain write', async () => {
    const reads = pending_reads();
    const cart = register_query({
        key, fetcher: { url: '/cart', response: 'text' },
        options: { stream_text: true, download_progress: true },
    });
    const request = cart.refetch();
    let stream;
    reads[0](new Response(new ReadableStream({ start(ctrl) { stream = ctrl; } })));
    stream.enqueue(new TextEncoder().encode('one'));
    await tick();
    assert.equal(cart.data(), 'one');
    assert.equal(cart.download_loaded(), 3);
    set_data(key, 'saved');
    stream.enqueue(new TextEncoder().encode('two'));
    await tick();
    assert.equal(cart.data(), 'saved');
    assert.equal(cart.download_loaded(), 3);
    stream.close();
    assert.equal(await request, 'saved');
    cart.subscribe(() => {});
    assert.equal(cart.data(), 'saved');
    reads[1](unavailable());
    await assert.rejects(cart.refetch(), /503/);
    assert.equal(cart.data(), 'saved');
});

test('a burst of writes and invalidations shares one trailing request', async () => {
    const reads = pending_reads();
    set_data(key, 'initial');
    const cart = register_query(config);
    const seen = [];
    cart.subscribe(data => seen.push(data));
    const request = cart.refetch();
    for (const value of ['one', 'two', 'three']) {
        set_data(key, value);
        cart.invalidate();
    }
    assert.equal(reads.length, 1);
    reads[0](Response.json('stale'));
    assert.equal(await request, 'three');
    assert.equal(reads.length, 2);
    reads[1](Response.json('fresh'));
    assert.equal(await cart.refetch(), 'fresh');
    assert.ok(!seen.includes('stale'));
    assert.equal(reads.length, 2);
    assert.ok(!cart.is_stale());
});

test('a failed optimistic change restores a previous query error', async () => {
    const reads = pending_reads();
    set_data(key, 'initial');
    const cart = register_query(config);
    const first = cart.refetch();
    reads[0](unavailable());
    await assert.rejects(first, /503/);
    const error = cart.error();
    const mutation = register_mutation({
        key: ['edit'], runner: '/edit', invalidates: [key],
        options: { optimistic_update: 'draft' },
    });
    const request = mutation.run({});
    assert.ok(cart.is_success());
    assert.equal(cart.error(), undefined);
    reads[1](new Response(null, { status: 422 }));
    await assert.rejects(request, /422/);
    assert.ok(cart.is_error());
    assert.equal(cart.error(), error);
    assert.equal(cart.data(), 'initial');
});

for (const observed of [true, false]) {
    test('a confirmed write clears a previous fetch error, observed=' + observed, async () => {
        const reads = pending_reads();
        set_data(key, 'initial');
        const cart = register_query(config);
        const published = [];
        if (observed) cart.subscribe(() => {
            if (cart.is_success()) published.push(cart.error());
        });
        const save = register_mutation({
            key: ['edit'], runner: '/edit', invalidates: [key],
            options: { optimistic_update: 'saved' },
        });
        const write = save.run({});
        const first = cart.refetch();
        reads[1](unavailable());
        await assert.rejects(first, /503/);
        assert.ok(cart.is_error());
        const second = cart.refetch();
        reads[0](Response.json('saved'));
        await write;
        reads[2](Response.json('older'));
        assert.equal(await second, 'saved');
        assert.equal(cart.error(), undefined);
        assert.ok(published.every(error => error === undefined));
        if (observed) {
            assert.ok(cart.is_refetching());
            reads[3](Response.json('validated'));
            assert.equal(await cart.refetch(), 'validated');
        } else {
            assert.ok(cart.is_success());
            assert.equal(reads.length, 3);
        }
    });
}

test('echoing a snapshot from its own subscriber does not trigger a refetch loop', async () => {
    const reads = pending_reads();
    set_data(key, { qty: 1 });
    const cart = register_query(config);
    cart.subscribe(value => set_data(key, { ...value }));
    const first = cart.refetch();
    reads[0](Response.json({ qty: 2 }));
    assert.deepEqual(await first, { qty: 2 });
    assert.equal(reads.length, 1);
    assert.ok(!cart.is_stale());
});

test('a snapshot echo while rebinding leaves the destination fetch intact', async () => {
    const reads = pending_reads();
    const next = ['cart', 43];
    set_data(key, { qty: 1 });
    set_data(next, { qty: 2 });
    const cart = register_query(config);
    const seen = [];
    cart.subscribe(value => {
        seen.push(value.qty);
        set_data(next, { ...value });
    });

    rebind_query(cart, { ...config, key: next, options: { stale_time_ms: 0 } });
    assert.deepEqual(seen, [2]);
    assert.equal(reads.length, 1);
    const request = cart.refetch();
    reads[0](Response.json({ qty: 3 }));
    await request;
    await tick();
    assert.equal(reads.length, 1);
    assert.deepEqual(seen, [2, 3]);
    assert.deepEqual(cart.data(), { qty: 3 });
});

test('a snapshot echo while rebinding preserves rollback of a provisional value', async () => {
    const reads = pending_reads();
    const next = ['cart', 43];
    set_data(key, 'one');
    set_data(next, 'two');
    const cart = register_query(config);
    const mutation = register_mutation({
        key: ['edit'], runner: '/edit', invalidates: [next],
        options: { optimistic_update: 'draft' },
    });
    const request = mutation.run({});
    cart.subscribe(value => set_data(next, value));
    rebind_query(cart, { ...config, key: next });
    assert.equal(cart.data(), 'draft');
    reads[0](new Response(null, { status: 422 }));
    await assert.rejects(request, /422/);
    assert.equal(cart.data(), 'two');
});

test('a synchronous snapshot echo leaves a fetch error visible', async () => {
    const reads = pending_reads();
    set_data(key, { qty: 1 });
    const cart = register_query(config);
    cart.subscribe(value => set_data(key, { ...value }));
    const first = cart.refetch();
    reads[0](unavailable());
    await assert.rejects(first, /503/);
    assert.ok(cart.is_error());
    assert.match(cart.error().message, /503/);
    assert.equal(reads.length, 1);
});

test('deferred echoes cannot start an unbounded chain of trailing reads', async () => {
    const reads = pending_reads();
    set_data(key, 'initial');
    const cart = register_query(config);
    const off = cart.subscribe(value => queueMicrotask(() => set_data(key, value)));
    const first = cart.refetch();
    await tick();
    reads[0](Response.json('older'));
    await first;
    await tick();
    assert.equal(reads.length, 2);
    reads[1](Response.json('newer'));
    await tick();
    assert.equal(reads.length, 2);
    assert.ok(cart.is_stale());
    off();
    cart.subscribe(() => {});
    reads[2](Response.json('fresh'));
    assert.equal(await cart.refetch(), 'fresh');
});

test('two keys mirroring each other cannot keep refetching', async () => {
    const reads = pending_reads();
    const other = ['cart', 43];
    set_data(key, 'shared');
    set_data(other, 'shared');
    const a = register_query(config);
    const b = register_query({ ...config, key: other });
    a.subscribe(value => set_data(other, value));
    b.subscribe(value => set_data(key, value));
    a.refetch();
    b.refetch();
    for (let i = 0; i < 4 && i < reads.length; i++) {
        reads[i](Response.json('shared'));
        await tick();
    }
    assert.ok(reads.length <= 4);
    assert.equal(get_entry(key).in_flight, null);
    assert.equal(get_entry(other).in_flight, null);
});

test('confirmation clears an older GET error without waiting for another subscriber', async () => {
    const reads = pending_reads();
    set_data(key, 'initial');
    const cart = register_query(config);
    const pending = cart.refetch();
    const edit = register_mutation({
        key: ['edit'], runner: '/edit', invalidates: [key],
        options: { optimistic_update: 'saved' },
    });
    const write = edit.run({});
    reads[0](unavailable());
    await assert.rejects(pending, /503/);
    assert.ok(cart.is_error());
    reads[1](Response.json('saved'));
    await write;
    assert.ok(cart.is_success());
    assert.equal(cart.data(), 'saved');
    assert.equal(cart.error(), undefined);
    assert.ok(cart.is_stale());
    assert.equal(reads.length, 2);
});

for (const confirmFirst of [true, false]) {
    test('rollback of a newer edit cannot revive a pre-save error, confirmFirst=' + confirmFirst, async () => {
        const reads = pending_reads();
        set_data(key, 'initial');
        const cart = register_query(config);
        const edit = name => register_mutation({
            key: [name], runner: '/' + name, invalidates: [key],
            options: { optimistic_update: name },
        }).run({});
        const first = edit('first');
        const failed = cart.refetch();
        reads[1](unavailable());
        await assert.rejects(failed, /503/);
        const second = edit('second');
        const confirm = async () => {
            reads[0](Response.json('first'));
            await first;
        };
        if (confirmFirst) await confirm();
        reads[2](new Response(null, { status: 422 }));
        await assert.rejects(second, /422/);
        if (!confirmFirst) await confirm();
        assert.equal(cart.data(), 'first');
        assert.ok(cart.is_success());
        assert.equal(cart.error(), undefined);
    });
}

test('a write during a queued invalidation can still request one trailing read', async () => {
    const reads = pending_reads();
    set_data(key, 'initial');
    const cart = register_query(config);
    cart.subscribe(() => {});
    const first = cart.refetch();
    cart.invalidate();
    reads[0](Response.json('previous'));
    await first;
    const queued = cart.refetch();
    set_data(key, 'saved');
    reads[1](Response.json('older'));
    assert.equal(await queued, 'saved');
    assert.equal(reads.length, 3);
    reads[2](Response.json('latest'));
    assert.equal(await cart.refetch(), 'latest');
    assert.ok(!cart.is_stale());
});

for (const initial of [undefined, 'cached']) {
    test('rollback retains JSON fetched during the edit, initial=' + initial, async () => {
        const reads = pending_reads();
        if (initial !== undefined) set_data(key, initial);
        const cart = register_query(config);
        const write = register_mutation({
            key: ['edit'], runner: '/edit', invalidates: [key],
            options: { optimistic_update: 'draft' },
        }).run({});
        const request = cart.refetch();
        reads[1](Response.json('latest'));
        assert.equal(await request, 'draft');
        reads[0](new Response(null, { status: 422 }));
        await assert.rejects(write, /422/);
        assert.equal(cart.data(), 'latest');
        assert.ok(cart.is_success());
    });
}

for (const [cached, prefix, suffix] of [[undefined, 'one', 'two'], ['old', '', 'new'], ['old', '', '']]) {
    test('rollback restores the completed stream ' + JSON.stringify([cached, prefix, suffix]), async () => {
        const reads = pending_reads();
        if (cached !== undefined) set_data(key, cached);
        const cart = register_query({
            key, fetcher: { url: '/cart', response: 'text' },
            options: { stream_text: true },
        });
        const request = cart.refetch();
        let stream;
        reads[0](new Response(new ReadableStream({ start(ctrl) { stream = ctrl; } })));
        if (prefix) stream.enqueue(new TextEncoder().encode(prefix));
        await tick();
        assert.equal(cart.data(), prefix || cached);
        const write = register_mutation({
            key: ['edit'], runner: '/edit', invalidates: [key],
            options: { optimistic_update: 'draft' },
        }).run({});
        if (suffix) stream.enqueue(new TextEncoder().encode(suffix));
        stream.close();
        assert.equal(await request, 'draft');
        assert.equal(cart.data(), 'draft');
        reads[1](new Response(null, { status: 422 }));
        await assert.rejects(write, /422/);
        assert.equal(cart.data(), prefix + suffix);
        assert.ok(cart.is_success());
        assert.ok(cart.is_stale());
    });
}

test('an optimistic write revoked by a reset cannot discard an explicit read', async () => {
    const reads = pending_reads();
    set_data(key, 'initial');
    const cart = register_query(config);
    const edit = register_mutation({
        key: ['edit'], runner: '/edit', invalidates: [key],
        options: { optimistic_update: 'draft' },
    }).run({});
    await register_mutation({
        key: ['reset'], runner: '/save', invalidates: [key],
        options: { on_success_invalidate_strategy: 'reset' },
    }).run({});
    assert.equal(cart.data(), undefined);
    const request = cart.refetch();
    reads[0](Response.json('saved'));
    await edit;
    reads[1](Response.json('fresh'));
    assert.equal(await request, 'fresh');
    assert.equal(cart.data(), 'fresh');
    assert.ok(cart.is_stale());
    assert.equal(reads.length, 2);
});
