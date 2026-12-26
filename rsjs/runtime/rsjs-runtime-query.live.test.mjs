// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

import assert from 'node:assert/strict';
import { test, afterEach } from 'node:test';
import { setImmediate as tick } from 'node:timers/promises';
import {
    app_url, dispose_page_query_state, dispose_query, rebind_query,
    register_query, register_mutation, set_data,
} from './rsjs-runtime-query.js';

const origin = 'https://cart.test';
globalThis.location = { origin };
globalThis.document = {
    getElementById: () => ({
        tagName: 'script', type: 'application/json', textContent: '{"basePath":"/shop"}',
    }),
};
assert.equal(app_url('/events'), '/shop/events');
delete globalThis.document;

const connections = [];
class Source extends EventTarget {
    static OPEN = 1;
    static CLOSED = 2;
    readyState = 0;
    constructor(url) {
        super();
        this.url = url;
        connections.push(this);
    }
    emit(type, data, from = origin) {
        if (type === 'open') this.readyState = Source.OPEN;
        this.dispatchEvent(new MessageEvent(type, { data, origin: from }));
    }
    close() { this.closed = true; this.readyState = Source.CLOSED; }
}
globalThis.EventSource = Source;
afterEach(() => {
    dispose_page_query_state();
    assert.ok(connections.every(source => source.closed));
    connections.length = 0;
});

const cart = ['cart', 42];
function config(key = cart, path = '/events') {
    return {
        key, fetcher: '/api/' + [].concat(key).join('/'),
        options: { sse: { path, apply_base_path: true }, stale_time_ms: 60000 },
    };
}
function observe(key = cart, path) {
    set_data(key, 'seed');
    const handle = register_query(config(key, path));
    handle.subscribe(() => {});
    return handle;
}
function snapshot(data, revision) {
    const headers = revision == null ? {} : { 'x-proa-revision': revision };
    return Response.json(data, { headers });
}
function push(source, revision, data, key = cart) {
    source.emit('set', JSON.stringify({ key, revision, data }));
}

test('pool by resolved URL, invalidate only matching observers and close on the last unsubscribe', async () => {
    const reads = [];
    globalThis.fetch = async url => { reads.push(url); return snapshot('read'); };
    const a = observe();
    const b = observe(cart, '/shop/events');
    const c = observe(['cartoon']);
    const plain = register_query({ ...config(), options: { stale_time_ms: 60000 } });
    plain.subscribe(() => {});
    assert.equal(connections.length, 1);
    const [source] = connections;
    assert.equal(source.url, origin + '/shop/events');
    source.emit('open');
    await tick();
    assert.deepEqual(reads.splice(0), ['/api/cart/42', '/api/cartoon']);
    for (const bad of ['[]', '{}', '["cart",{}]', '0', '[', '["cart","42"]']) {
        source.emit('invalidate', bad);
    }
    source.emit('invalidate', '["cart"]', 'https://other.test');
    assert.equal(reads.length, 0);
    source.emit('invalidate', '["cart"]');
    await tick();
    assert.deepEqual(reads.splice(0), ['/api/cart/42']);
    dispose_query(a);
    dispose_query(b);
    assert.ok(!source.closed);
    source.emit('resync', '1');
    await tick();
    assert.deepEqual(reads.splice(0), ['/api/cartoon']);
    dispose_query(c);
    assert.equal(source.closed, true);
    source.emit('invalidate', '["cart"]');
    assert.equal(reads.length, 0);
});

test('reconnect, late subscriber and rebind each recover missed changes', async () => {
    const reads = [];
    globalThis.fetch = async url => { reads.push(url); return snapshot(reads.length); };
    observe(['other']);
    connections[0].emit('open');
    await tick();
    const h = observe();
    await tick();
    assert.deepEqual(reads.splice(0), ['/api/other', '/api/cart/42']);
    set_data(['new'], 'seed');
    rebind_query(h, config(['new'], '/private'));
    const [old, current] = connections;
    assert.equal(current.url, origin + '/shop/private');
    old.emit('invalidate', '["cart"]');
    push(old, '2', 'ignored', ['new']);
    assert.equal(h.data(), 'seed');
    current.emit('open');
    await tick();
    current.emit('open');
    await tick();
    assert.deepEqual(reads, ['/api/new', '/api/new']);
    dispose_page_query_state();
    push(current, '3', 'late', ['new']);
    assert.equal(h.data(), 2);
});

test('reject external and ambiguous endpoints before registering a source', () => {
    for (const path of ['relative', 'https://other.test', '//other.test', '/\\host', '/#x']) {
        assert.throws(() => register_query(config(cart, path)), /same-origin/);
    }
    assert.equal(connections.length, 0);
});

test('burst while a GET is in flight makes one trailing read, even after a failure', async () => {
    const requests = [];
    globalThis.fetch = () => new Promise(resolve => requests.push(resolve));
    const h = observe();
    const [source] = connections;
    source.emit('open');
    for (let i = 0; i < 5; i++) source.emit('invalidate', '["cart"]');
    assert.equal(requests.length, 1);
    requests[0](new Response(null, { status: 500 }));
    await tick();
    assert.equal(requests.length, 2);
    requests[1](snapshot('after'));
    await tick();
    assert.equal(h.data(), 'after');
    assert.ok(!h.is_stale());
});

test('exact snapshots win over older GETs, reordered frames, unsafe revisions and failed optimistic writes', async () => {
    const requests = [];
    globalThis.fetch = () => new Promise(resolve => requests.push(resolve));
    const h = observe();
    const sibling = observe(['cart', 42, 'count']);
    const [source] = connections;
    const request = h.refetch();
    push(source, '9007199254740993', 'fresh');
    push(source, '9007199254740992', 'old');
    push(source, '9007199254740993', 'duplicate');
    for (const bad of [1, '-1', '1.5', '01', '18446744073709551616']) push(source, bad, 'bad');
    assert.equal(h.data(), 'fresh');
    assert.equal(sibling.data(), 'seed');
    assert.equal(requests.length, 1);
    requests[0](snapshot('slow', '9007199254740992'));
    assert.equal(await request, 'fresh');
    const mutate = register_mutation({
        key: ['write'], runner: '/write', invalidates: [cart], options: { optimistic_update: 'saving' },
    });
    const write = mutate.run('item');
    assert.equal(h.data(), 'saving');
    push(source, '18446744073709551615', 'confirmed');
    requests[1](new Response(null, { status: 409 }));
    await assert.rejects(write, /409/);
    assert.equal(h.data(), 'confirmed');
    const missing = h.refetch();
    requests[2](snapshot('unversioned'));
    await assert.rejects(missing, /X-Proa-Revision/);
    assert.equal(h.data(), 'confirmed');
});

test('a rolled back text edit retains the completed GET revision and ignores older chunks', async () => {
    const requests = [];
    globalThis.fetch = () => new Promise(resolve => requests.push(resolve));
    const cfg = config();
    set_data(cart, 'seed');
    const h = register_query({
        ...cfg, fetcher: { url: '/cart', response: 'text' },
        options: { ...cfg.options, stream_text: true },
    });
    const off = h.subscribe(() => {});
    const first = h.refetch();
    requests[0](new Response('original', { headers: { 'x-proa-revision': '1' } }));
    assert.equal(await first, 'original');
    const current = h.refetch();
    const write = register_mutation({
        key: ['edit'], runner: '/edit', invalidates: [cart],
        options: { optimistic_update: 'draft' },
    }).run({});
    requests[1](new Response('latest', { headers: { 'x-proa-revision': '5' } }));
    assert.equal(await current, 'draft');
    const hidden = h.refetch();
    requests[3](new Response('hidden', { headers: { 'x-proa-revision': '4' } }));
    assert.equal(await hidden, 'draft');
    off();
    requests[2](new Response(null, { status: 422 }));
    await assert.rejects(write, /422/);
    assert.equal(h.data(), 'latest');
    const old = h.refetch();
    let stream;
    requests[4](new Response(new ReadableStream({ start(ctrl) { stream = ctrl; } }),
        { headers: { 'x-proa-revision': '3' } }));
    stream.enqueue(new TextEncoder().encode('older'));
    await tick();
    const during = h.data();
    stream.close();
    assert.equal(await old, 'latest');
    assert.equal(during, 'latest');
});

for (const kind of ['text', 'json']) {
    test(kind + ' started after confirmation survives rejection of the edit above it', async () => {
        const requests = [];
        globalThis.fetch = () => new Promise(resolve => requests.push(resolve));
        const cfg = config();
        set_data(cart, 'seed');
        const h = register_query({
            ...cfg, fetcher: { url: '/cart', response: kind },
            options: { ...cfg.options, stream_text: kind === 'text' },
        });
        const off = h.subscribe(() => {});
        const response = (body, revision) => kind === 'json' ? snapshot(body, revision)
            : new Response(body, { headers: { 'x-proa-revision': revision } });
        const initial = h.refetch();
        requests[0](response('original', '1'));
        await initial;
        off();
        const edit = name => register_mutation({
            key: [name], runner: '/' + name, invalidates: [cart],
            options: { optimistic_update: name },
        }).run({});
        const first = edit('first');
        const second = edit('second');
        requests[1](Response.json('first'));
        await first;
        const current = h.refetch();
        requests[3](response('latest', '5'));
        assert.equal(await current, 'second');
        requests[2](new Response(null, { status: 422 }));
        await assert.rejects(second, /422/);
        assert.equal(h.data(), 'latest');
        const older = h.refetch();
        requests[4](response('older', '4'));
        assert.equal(await older, 'latest');
    });
}

test('a live key move on the same endpoint keeps its connection and reads only once', async () => {
    const reads = [];
    globalThis.fetch = async url => { reads.push(url); return snapshot(url); };
    const h = observe();
    connections[0].emit('open');
    await tick();
    rebind_query(h, config(['cart', 43]));
    await tick();
    assert.equal(connections.length, 1);
    assert.equal(h.data(), '/api/cart/43');
    assert.deepEqual(reads, ['/api/cart/42', '/api/cart/43']);
});

test('ordinary queries ignore unrelated revision headers', async () => {
    globalThis.fetch = async () => snapshot('ordinary', 'not-a-version');
    const ordinary = register_query({ key: ['ordinary'], fetcher: '/ordinary' });
    assert.equal(await ordinary.refetch(), 'ordinary');
});

test('an unavailable EventSource leaves the snapshot and manual refetch usable', async () => {
    const original = globalThis.EventSource;
    globalThis.EventSource = class {
        constructor() { throw new DOMException('SSE disabled', 'SecurityError'); }
    };
    try {
        const h = observe();
        assert.equal(h.data(), 'seed');
        globalThis.fetch = async () => snapshot('read');
        assert.equal(await h.refetch(), 'read');
    } finally {
        globalThis.EventSource = original;
    }
});

test('a terminal EventSource error recovers on the next observer and ignores the old connection', async () => {
    let reads = 0;
    globalThis.fetch = async () => snapshot(++reads);
    const h = observe();
    const [first] = connections;
    first.emit('error');
    assert.equal(connections.length, 1);
    first.readyState = Source.CLOSED;
    first.emit('error');
    assert.equal(connections.length, 1);
    assert.ok(first.closed);
    observe(['other']);
    assert.equal(connections.length, 2);
    connections[1].emit('open');
    await tick();
    assert.equal(reads, 2);
    first.emit('invalidate', '["cart"]');
    assert.equal(reads, 2);
    assert.equal(h.data(), 1);
});

test('a CLOSED reconnect backs off once per endpoint, marks stale and catches up each key once', async t => {
    t.mock.timers.enable({ apis: ['setTimeout'] });
    const reads = [];
    globalThis.fetch = async url => { reads.push(url); return snapshot('current'); };
    const one = observe();
    const two = observe();
    const other = observe(['other']);
    const [first] = connections;
    first.emit('open');
    await tick();
    reads.length = 0;
    first.readyState = 0;
    first.emit('error');
    t.mock.timers.tick(60000);
    assert.equal(connections.length, 1, 'native reconnect stays in charge while CONNECTING');
    const close = source => { source.readyState = Source.CLOSED; source.emit('error'); };
    close(first);
    assert.ok(one.is_stale() && two.is_stale() && other.is_stale());
    t.mock.timers.tick(700);
    assert.equal(connections.length, 1);
    t.mock.timers.tick(300);
    assert.equal(connections.length, 2);
    close(connections[1]);
    t.mock.timers.tick(1500);
    assert.equal(connections.length, 2);
    t.mock.timers.tick(500);
    assert.equal(connections.length, 3);
    assert.deepEqual(reads, []);
    connections[2].emit('open');
    await tick();
    assert.deepEqual(reads, ['/api/cart/42', '/api/other']);
    assert.ok(!one.is_stale() && !two.is_stale() && !other.is_stale());
    close(connections[2]);
    t.mock.timers.tick(1000);
    assert.equal(connections.length, 4, 'open resets the backoff');
    close(connections[3]);
    dispose_query(one);
    dispose_query(two);
    dispose_query(other);
    t.mock.timers.tick(60000);
    assert.equal(connections.length, 4, 'final disposal cancels the timer');
});

test('a request in flight at disconnect cannot make a disconnected observer fresh', async t => {
    t.mock.timers.enable({ apis: ['setTimeout'] });
    let finish;
    globalThis.fetch = () => new Promise(resolve => { finish = resolve; });
    const q = observe();
    connections[0].emit('open');
    connections[0].readyState = Source.CLOSED;
    connections[0].emit('error');
    finish(snapshot('before'));
    await tick();
    assert.ok(q.is_stale());
    t.mock.timers.tick(1000);
    connections[1].emit('open');
    finish(snapshot('after'));
    await tick();
    assert.equal(q.data(), 'after');
    assert.ok(!q.is_stale());
});

test('persistent CLOSED responses stop retrying until focus or online and never revive a disposed pool', t => {
    t.mock.timers.enable({ apis: ['setTimeout'] });
    const events = new EventTarget();
    const add = globalThis.addEventListener;
    const remove = globalThis.removeEventListener;
    globalThis.addEventListener = events.addEventListener.bind(events);
    globalThis.removeEventListener = events.removeEventListener.bind(events);
    try {
        const h = observe();
        for (let i = 0; i < 8; i++) {
            connections[i].readyState = Source.CLOSED;
            connections[i].emit('error');
            t.mock.timers.tick(60000);
        }
        assert.equal(connections.length, 8);
        events.dispatchEvent(new Event('focus'));
        assert.equal(connections.length, 9);
        connections[8].readyState = Source.CLOSED;
        connections[8].emit('error');
        events.dispatchEvent(new Event('online'));
        t.mock.timers.tick(60000);
        assert.equal(connections.length, 10);
        dispose_query(h);
        events.dispatchEvent(new Event('focus'));
        assert.equal(connections.length, 10);
    } finally {
        globalThis.addEventListener = add;
        globalThis.removeEventListener = remove;
    }
});

test('a delayed push cannot mask failed recovery', async () => {
    let finish;
    globalThis.fetch = () => new Promise(resolve => { finish = resolve; });
    const h = observe();
    const [source] = connections;
    push(source, '1', 'before');
    source.emit('resync', '1');
    push(source, '2', 'delayed');
    assert.ok(h.is_stale());
    finish(new Response(null, { status: 500 }));
    await tick();
    assert.equal(h.data(), 'delayed');
    assert.equal(h.status(), 'error');
    assert.ok(h.is_stale());
    assert.match(h.error().message, /500/);
});

test('discarded GET followed by rollback retains a successful pushed value', async () => {
    let finish;
    globalThis.fetch = () => new Promise(resolve => { finish = resolve; });
    const h = observe();
    const [source] = connections;
    const read = h.refetch();
    push(source, '2', 'new');
    const save = register_mutation({
        key: ['save'], runner: '/write', invalidates: [cart], options: { optimistic_update: 'pending' },
    });
    const responses = [];
    globalThis.fetch = () => new Promise(resolve => responses.push(resolve));
    const run = save.run(1);
    finish(snapshot('old', '1'));
    await read;
    responses[0](new Response(null, { status: 409 }));
    await assert.rejects(run, /409/);
    assert.equal(h.data(), 'new');
    assert.equal(h.status(), 'refetching');
    responses[1](snapshot('still old', '1'));
    await tick();
    assert.equal(h.data(), 'new');
    assert.equal(h.status(), 'success');
    assert.equal(h.error(), undefined);
});

test('exact pushes follow structural equality for wide integer fields and single-part strings', async () => {
    globalThis.fetch = async () => snapshot('snapshot', '1');
    const wide = observe(['cart', 42n]);
    const single = observe('cart');
    const dynamic = register_query({
        ...config(['dynamic']), fetcher: () => ({ url: '/dynamic', response: 'JSON' }),
    });
    dynamic.subscribe(() => {});
    connections[0].emit('open');
    await tick();
    push(connections[0], '2', 'wide', cart);
    push(connections[0], '2', 'single', ['cart']);
    push(connections[0], '2', 'dynamic', ['dynamic']);
    assert.equal(wide.data(), 'wide');
    assert.equal(single.data(), 'single');
    assert.equal(dynamic.data(), 'dynamic');
});

test('a failed attempt never lends its header to the next attempt after observer removal', async () => {
    let calls = 0;
    globalThis.fetch = async () => ++calls === 1
        ? new Response('{', { headers: { 'x-proa-revision': '10' } })
        : snapshot('second');
    const opts = config();
    opts.options.retry_count = 1;
    set_data(cart, 'first');
    const h = register_query(opts);
    const off = h.subscribe(() => {});
    const run = h.refetch();
    await tick();
    off();
    assert.equal(await run, 'second');
    assert.equal(await h.refetch(), 'second');
});

test('a subscriber may dispose a moving observer during its catch-up read', async () => {
    globalThis.fetch = async () => snapshot('saved');
    const h = observe();
    connections[0].emit('open');
    await tick();
    const other = ['other'];
    set_data(other, 'seed');
    const existing = register_query({ ...config(other), options: { stale_time_ms: 60000 } });
    existing.subscribe(() => dispose_query(h));
    assert.equal(rebind_query(h, config(other)), false);
    assert.throws(() => h.subscribe(() => {}), /disposed/);
    assert.ok(connections[0].closed);
});

test('reset keeps the revision fence against delayed frames', async () => {
    globalThis.fetch = async () => Response.json('ok');
    const h = observe();
    push(connections[0], '7', 'confirmed');
    const save = register_mutation({
        key: ['save'], runner: '/save', invalidates: [cart],
        options: { on_success_invalidate_strategy: 'reset' },
    });
    await save.run(1);
    push(connections[0], '6', 'old');
    assert.equal(h.data(), undefined);
    push(connections[0], '8', 'new');
    assert.equal(h.data(), 'new');
});

test('a failed first fetch keeps its error when a later island brings an SSR seed', async () => {
    const descriptor = { key: cart, fetcher: '/cart' };
    globalThis.fetch = async () => new Response(null, { status: 503 });
    const h = register_query(descriptor);
    await assert.rejects(h.refetch(), /503/);
    const table = { tagName: 'SCRIPT', type: 'application/json', textContent: JSON.stringify([{ key: cart, state: { data: 'late' } }]) };
    globalThis.document = {
        querySelectorAll: selector => selector.includes('rsjs-query-seed-table') ? [table] : [],
    };
    try {
        const late = register_query(descriptor);
        assert.ok(late.is_error());
        assert.match(late.error().message, /503/);
        assert.equal(late.data(), undefined);
    } finally {
        delete globalThis.document;
    }
});

test('an older server response cannot validate an unversioned local write', async () => {
    const reads = [];
    globalThis.fetch = () => new Promise(resolve => reads.push(resolve));
    const h = observe();
    push(connections[0], '3', 'before');
    const first = h.refetch();
    set_data(cart, 'local');
    reads[0](snapshot('before', '3'));
    await first;
    const trailing = h.refetch();
    reads[1](snapshot('behind', '2'));
    assert.equal(await trailing, 'local');
    assert.ok(h.is_stale());
    const fresh = h.refetch();
    reads[2](snapshot('validated', '4'));
    assert.equal(await fresh, 'validated');
    assert.ok(!h.is_stale());
});

test('a versioned push after a local write survives both pending reads', async () => {
    const reads = [];
    globalThis.fetch = () => new Promise(resolve => reads.push(resolve));
    const h = observe();
    const [source] = connections;
    push(source, '1', 'first');
    const pending = h.refetch();
    set_data(cart, 'local');
    push(source, '3', 'confirmed');
    reads[0](snapshot('earlier', '2'));
    assert.equal(await pending, 'confirmed');
    assert.equal(reads.length, 2);
    reads[1](snapshot('earlier', '2'));
    assert.equal(await h.refetch(), 'confirmed');
    assert.ok(!h.is_stale());
    assert.equal(reads.length, 2);
});

for (const pushLast of [true, false]) {
    test('only a later push restores server ordering, pushLast=' + pushLast, async () => {
        const reads = [];
        globalThis.fetch = () => new Promise(resolve => reads.push(resolve));
        const h = observe();
        const [source] = connections;
        push(source, '1', 'first');
        const pending = h.refetch();
        set_data(cart, 'second');
        reads[0](snapshot('old', '2'));
        await pending;
        const trailing = h.refetch();
        if (!pushLast) push(source, '5', 'pushed');
        set_data(cart, 'local');
        if (pushLast) push(source, '5', 'pushed');
        reads[1](snapshot('newer', '6'));
        assert.equal(await trailing, pushLast ? 'newer' : 'local');
        assert.ok(h.is_stale(), 'a later revision need not cover an unversioned write');
        assert.equal(reads.length, 2);
    });
}
