// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

import assert from 'node:assert/strict';
import { test, afterEach } from 'node:test';
import { setImmediate as tick } from 'node:timers/promises';
import {
    dispose_page_query_state, register_mutation, register_query, set_data,
} from './rsjs-runtime-query.js';

afterEach(dispose_page_query_state);

const encode = value => new TextEncoder().encode(value);
const headers = { 'content-type': 'text/event-stream; charset=utf-8' };
const key = ['cart', 'summary'];
function mutation(response = 'event_stream', options, timeout_ms) {
    return register_mutation({
        key: ['submit'], runner: { url: '/save', response, timeout_ms }, invalidates: [key], options,
    });
}
function observe() {
    set_data(key, 'initial');
    const h = register_query({ key, fetcher: '/summary', options: { stale_time_ms: 60000 } });
    h.subscribe(() => {});
    return h;
}
function live_body() {
    let controller;
    let cancelled = false;
    const body = new ReadableStream({
        start(c) { controller = c; },
        cancel() { cancelled = true; },
    });
    return {
        body,
        send(text) { controller.enqueue(encode(text)); },
        split(text) { for (const byte of encode(text)) controller.enqueue(Uint8Array.of(byte)); },
        end() { controller.close(); },
        cancelled: () => cancelled,
    };
}

test('one POST, split UTF-8 and CRLF, keepalive, multiline data and terminal success', async () => {
    const calls = [];
    const stream = live_body();
    const query = observe();
    globalThis.fetch = async (url, init) => {
        calls.push([url, init.method, init.body]);
        if (url === '/summary') return Response.json('saved');
        return new Response(stream.body, { headers });
    };
    const h = mutation();
    const other = mutation();
    let reentrant;
    h.subscribe(({ status }) => {
        if (status === 'pending' && !reentrant) reentrant = other.run('second');
    });
    const promise = h.run('first');
    assert.equal(promise, reentrant);
    assert.equal(h.run('third'), promise);
    stream.split(': keep-alive\r\n\r\nevent: delta\rdata: "🍇"\r\revent: progress\ndata: 40\n\n');
    await tick();
    assert.equal(other.data(), '🍇');
    assert.equal(h.progress(), 40);
    assert.equal(h.is_pending(), true);
    assert.deepEqual(calls, [['/save', 'POST', '"first"']]);
    stream.split('event: delta\ndata:\ndata: " café"\n\nevent: done\ndata: 1\n\n');
    assert.equal(await promise, '🍇 café');
    assert.equal(stream.cancelled(), true);
    assert.equal(h.is_success(), true);
    assert.equal(h.getSnapshot().progress, 100);
    await tick();
    assert.equal(query.data(), 'saved');
    assert.equal(calls.length, 2);
});

test('stream_text reports partial UTF-8, progress and completion at EOF', async () => {
    const stream = live_body();
    globalThis.fetch = async () => new Response(stream.body, {
        headers: { 'content-type': 'text/plain', 'content-length': '6' },
    });
    const h = mutation('stream_text');
    const states = [];
    h.subscribe(({ data, progress }) => states.push([data, progress]));
    const promise = h.run('x');
    stream.send('日');
    await tick();
    assert.deepEqual(states, [['', 0], ['日', 50]]);
    assert.equal(h.data(), '日');
    assert.equal(h.progress(), 50);
    assert.equal(h.is_pending(), true);
    stream.split('本');
    stream.end();
    assert.equal(await promise, '日本');
    assert.equal(h.progress(), 100);
});

for (const [description, payload, expected, mime = headers] of [
    ['truncated', 'event: delta\ndata: "part"\n\n', /before done/],
    ['unterminated', 'event: done\ndata: 1\n', /before done/],
    ['server error', 'event: error\ndata: "conflict"\n\nevent: done\ndata: 1\n\n', /conflict/],
    ['bad type', 'event: delta\ndata: {}\n\n', /invalid mutation/],
    ['progress out of range', 'event: progress\ndata: 101\n\n', /invalid mutation/],
    ['bad JSON', 'event: delta\ndata: 12x\n\n', SyntaxError],
    ['bad done', 'event: done\ndata: false\n\n', /invalid mutation/],
    ['bad MIME', 'event: done\ndata: 1\n\n', /text\/event-stream/, {}],
    ['oversize', 'data:' + 'a'.repeat(1024 * 1024), /exceeds/],
]) {
    test(description + ' rolls back and only rechecks an unknown outcome, without replay', async () => {
        const query = observe();
        const requests = [];
        let confirm;
        globalThis.fetch = async (url, init) => {
            requests.push([url, init.method]);
            if (url === '/summary') return new Promise(resolve => { confirm = resolve; });
            return new Response(payload, { headers: mime });
        };
        const h = mutation('event_stream', {
            optimistic_update: 'temporary', on_success_invalidate_strategy: 'reset',
        });
        const run = h.run(1);
        assert.equal(query.data(), 'temporary');
        await assert.rejects(run, expected);
        assert.equal(query.data(), 'initial');
        assert.equal(h.is_error(), true);
        if (description === 'server error') {
            assert.deepEqual(requests, [['/save', 'POST']]);
        } else {
            assert.deepEqual(requests, [['/save', 'POST'], ['/summary', 'GET']]);
            confirm(Response.json('committed'));
            await tick();
            assert.equal(query.data(), 'committed');
            assert.ok(h.is_error());
        }
    });
}

for (const status of [409, 412, 422, 500, 502, 504]) {
    test('HTTP ' + status + ' checks for a commit on conflicts and server failures', async () => {
        const query = observe();
        const requests = [];
        globalThis.fetch = async (url, init) => {
            requests.push([url, init.method]);
            return url === '/save' ? new Response(null, { status }) : Response.json('committed');
        };
        const h = mutation('event_stream', { optimistic_update: 'pending' });
        await assert.rejects(h.run('x'), new RegExp(String(status)));
        await tick();
        assert.ok(h.is_error());
        assert.deepEqual(requests, status === 422
            ? [['/save', 'POST']]
            : [['/save', 'POST'], ['/summary', 'GET']]);
        assert.equal(query.data(), status === 422 ? 'initial' : 'committed');
    });
}

for (const [first, last] of [['network', 409], ['network', 422], [502, 422], [422, 422]]) {
    test('a final ' + last + ' after ' + first + ' preserves the outcome of earlier write attempts', async t => {
        t.mock.timers.enable({ apis: ['setTimeout'] });
        const query = observe();
        const requests = [];
        globalThis.fetch = async (url, init) => {
            requests.push([url, init.method]);
            if (url === '/summary') return Response.json('committed');
            if (requests.length > 1) return new Response(null, { status: last });
            if (first === 'network') throw new TypeError('response lost');
            return new Response(null, { status: first });
        };
        const h = mutation('json', { retry_count: 1, optimistic_update: 'pending' });
        const pending = h.run('x');
        await tick();
        assert.equal(query.data(), 'pending');
        t.mock.timers.tick(250);
        await assert.rejects(pending, new RegExp(String(last)));
        await tick();
        assert.ok(h.is_error());
        assert.deepEqual(requests, first === 422
            ? [['/save', 'POST'], ['/save', 'POST']]
            : [['/save', 'POST'], ['/save', 'POST'], ['/summary', 'GET']]);
        assert.equal(query.data(), first === 422 ? 'initial' : 'committed');
    });
}

test('cancel aborts a shared pending stream, rolls back, and permits a fresh run', async () => {
    const stream = live_body();
    const query = observe();
    let signal;
    let checks = 0;
    globalThis.fetch = async (url, init) => {
        if (url === '/summary') { checks++; return Response.json('committed'); }
        signal = init.signal;
        return new Response(stream.body, { headers });
    };
    const h = mutation('event_stream', { optimistic_update: 'temporary' });
    const pending = h.run(1);
    stream.send('event: delta\ndata: "incomplete"\n\n');
    await tick();
    h.cancel();
    await assert.rejects(pending, { name: 'AbortError' });
    assert.equal(signal.aborted, true);
    assert.equal(stream.cancelled(), true);
    assert.equal(h.is_cancelled(), true);
    assert.equal(h.is_error(), false);
    assert.equal(h.data(), 'incomplete');
    await tick();
    assert.equal(checks, 1);
    assert.equal(query.data(), 'committed');
    globalThis.fetch = async url => url === '/summary'
        ? Response.json('fresh')
        : new Response('event: done\ndata: 1\n\n', { headers });
    assert.equal(await h.run(2), '');
    assert.ok(h.is_success());
});

test('inactivity timeout is an error, distinct from explicit cancellation', async () => {
    const stream = live_body();
    globalThis.fetch = async () => new Response(stream.body, { headers });
    const h = mutation('event_stream', {}, 20);
    await assert.rejects(h.run(1), { name: 'AbortError' });
    assert.equal(stream.cancelled(), true);
    assert.equal(h.is_error(), true);
});

test('automatic retries are rejected before sending a streaming write', async () => {
    let calls = 0;
    globalThis.fetch = async () => { calls++; };
    const h = mutation('stream_text', { retry_count: 2 });
    await assert.rejects(h.run(1), /automatic retries/);
    assert.equal(calls, 0);
});

test('navigation lets an ordinary POST finish without invalidating the next page or starting another write', async () => {
    let finish, signal;
    let calls = 0;
    globalThis.fetch = (_, init) => {
        calls++;
        signal = init.signal;
        return new Promise(resolve => { finish = resolve; });
    };
    const h = mutation('json');
    const pending = h.run(1);
    dispose_page_query_state();
    const next = observe();
    assert.equal(signal.aborted, false);
    finish(Response.json('old'));
    assert.equal(await pending, 'old');
    await assert.rejects(h.run(2), /disposed/);
    assert.equal(next.data(), 'initial');
    assert.equal(calls, 1);
});

test('a query callback that navigates during invalidation fences the next page', async () => {
    const q = observe();
    let next, reads = 0;
    globalThis.fetch = async url => {
        if (url === '/summary') reads++;
        return Response.json('saved');
    };
    q.subscribe(() => {
        dispose_page_query_state();
        next = observe();
    });
    await mutation('json').run('x');
    await tick();
    assert.equal(reads, 1);
    assert.equal(next.data(), 'initial');
});

test('page disposal aborts pending streams and never reconciles into the next page', async () => {
    const stream = live_body();
    let calls = 0;
    globalThis.fetch = async () => {
        calls++;
        return new Response(stream.body, { headers });
    };
    const pending = mutation().run('x');
    await tick();
    dispose_page_query_state();
    const next = observe();
    await assert.rejects(pending, { name: 'AbortError' });
    assert.ok(stream.cancelled());
    assert.equal(calls, 1);
    assert.equal(next.data(), 'initial');
});

test('an ordinary mutation cannot retry in a new page generation', async () => {
    let finish;
    let calls = 0;
    globalThis.fetch = () => {
        calls++;
        return new Promise(resolve => { finish = resolve; });
    };
    const pending = mutation('json', { retry_count: 1 }).run(1);
    dispose_page_query_state();
    finish(new Response(null, { status: 503 }));
    await assert.rejects(pending, /503/);
    assert.equal(calls, 1);
});

test('synchronous cancellation before dispatch never triggers a read', async () => {
    const query = observe();
    let calls = 0;
    globalThis.fetch = async () => { calls++; };
    const h = mutation('json', { optimistic_update: 'pending' });
    query.subscribe(value => { if (value === 'pending') h.cancel(); });
    await assert.rejects(h.run('x'), { name: 'AbortError' });
    assert.equal(calls, 0);
    assert.equal(query.data(), 'initial');
});

test('uncertain rollback fetches an empty observed query just once', async () => {
    const stream = live_body();
    const calls = [];
    globalThis.fetch = async url => {
        calls.push(url);
        return url === '/summary' ? Response.json('saved') : new Response(stream.body, { headers });
    };
    const h = mutation('event_stream', { optimistic_update: 'pending' });
    const pending = h.run('x');
    const q = register_query({ key, fetcher: '/summary', options: { stale_time_ms: 60000 } });
    q.subscribe(() => {});
    q.subscribe(() => {});
    await tick();
    h.cancel();
    await assert.rejects(pending, { name: 'AbortError' });
    await tick();
    assert.deepEqual(calls, ['/save', '/summary']);
    assert.equal(q.data(), 'saved');
});

test('reconciliation waits for an overlapping optimistic writer to settle', async () => {
    const q = observe();
    const stream = live_body();
    let reads = 0, rejectOther;
    globalThis.fetch = async url => {
        if (url === '/save') return new Response(stream.body, { headers });
        if (url === '/second') return new Promise(resolve => { rejectOther = resolve; });
        reads++;
        return Response.json('committed');
    };
    const h = mutation('event_stream', { optimistic_update: 'first' });
    const first = h.run(1);
    const second = register_mutation({
        key: ['another'], runner: '/second', invalidates: [key],
        options: { optimistic_update: 'second' },
    }).run(2);
    await tick();
    h.cancel();
    await assert.rejects(first, { name: 'AbortError' });
    assert.equal(q.data(), 'second');
    assert.equal(reads, 0);
    rejectOther(new Response(null, { status: 409 }));
    await assert.rejects(second, /409/);
    await tick();
    assert.equal(q.data(), 'committed');
    assert.equal(reads, 1);
});

test('a stream_text runner must not mistake an SSE error frame for a successful response', async () => {
    globalThis.fetch = async () => new Response('event: error\ndata: "conflict"\n\n', { headers });
    const h = mutation('stream_text');
    await assert.rejects(h.run('x'), /EventStream/);
    assert.equal(h.is_success(), false);
});

test('a streaming write does not follow a redirect that would resend the body', async () => {
    let redirect;
    globalThis.fetch = async (_, init) => {
        redirect = init.redirect;
        return new Response('ok');
    };
    await mutation('stream_text').run('x');
    assert.equal(redirect, 'error');
});

for (const kind of ['stream_text', 'event_stream']) {
    test(kind + ' closes the reader when the final island is removed', async () => {
        const stream = live_body();
        globalThis.fetch = async () => new Response(stream.body, {
            headers: kind === 'event_stream' ? headers : { 'content-type': 'text/plain' },
        });
        const first = mutation(kind);
        const second = mutation(kind);
        const pending = first.run('x');
        await tick();
        first._dispose();
        first._dispose();
        assert.equal(stream.cancelled(), false);
        assert.equal(second.is_pending(), true);
        second._dispose();
        await assert.rejects(pending, { name: 'AbortError' });
        assert.equal(stream.cancelled(), true);
        assert.equal(stream.body.locked, false);
    });
}

test('an ordinary write can finish after a fragment unmounts', async () => {
    globalThis.fetch = async () => Response.json('saved');
    const h = mutation('json');
    const pending = h.run('x');
    h._dispose();
    assert.equal(await pending, 'saved');
});

test('SSE comments cannot extend a stalled mutation deadline', async () => {
    const stream = live_body();
    globalThis.fetch = async () => new Response(stream.body, { headers });
    const h = mutation('event_stream', {}, 30);
    const heartbeat = setInterval(() => stream.send(': heartbeat\n\n'), 5);
    let expired = false;
    const stop = setTimeout(() => {
        expired = true;
        clearInterval(heartbeat);
    }, 500);
    try {
        await assert.rejects(h.run('x'), { name: 'AbortError' });
        assert.ok(stream.cancelled());
        assert.equal(expired, false);
    } finally {
        clearInterval(heartbeat);
        clearTimeout(stop);
    }
});

test('cancellation interrupts retry backoff and rolls back before the next attempt', async () => {
    const query = observe();
    let calls = 0;
    globalThis.fetch = async url => {
        calls++;
        if (url === '/summary') return Response.json('initial');
        return new Response(null, { status: 500 });
    };
    const h = mutation('json', { retry_count: 4, optimistic_update: 'pending' });
    const promise = h.run(1);
    await tick();
    h.cancel();
    await tick();
    assert.ok(h.is_cancelled());
    assert.equal(query.data(), 'initial');
    await assert.rejects(promise, { name: 'AbortError' });
    assert.equal(calls, 2);
});

test('case-insensitive streaming descriptors cannot bypass retry protection', async () => {
    let calls = 0;
    globalThis.fetch = async () => { calls++; };
    await assert.rejects(mutation('EVENT_STREAM', { retry_count: 1 }).run('x'), /automatic retries/);
    assert.equal(calls, 0);
});

test('a mutation may run again from the query notification after a successful write', async () => {
    const query = observe();
    let writes = 0;
    globalThis.fetch = async url => Response.json(url === '/save' ? ++writes : 'refreshed');
    const h = mutation('json');
    let next;
    query.subscribe(() => {
        if (writes === 1 && h.is_success() && !next) next = h.run('another');
    });
    const first = h.run('first');
    assert.equal(await first, 1);
    assert.notEqual(next, first);
    assert.equal(await next, 2);
    assert.equal(writes, 2);
});

for (const strategy of ['reset', 'refetch']) {
    test(strategy + ' cannot overwrite a second optimistic write from a success subscriber', async () => {
        const query = observe();
        const posts = [];
        const reads = [];
        globalThis.fetch = url => new Promise(resolve => {
            (url === '/save' ? posts : reads).push(resolve);
        });
        const h = mutation('json', {
            optimistic_update: value => value,
            on_success_invalidate_strategy: strategy,
        });
        let second;
        h.subscribe(state => {
            if (state.status === 'success' && !second) second = h.run('second');
        });
        const states = [];
        h.subscribe(state => states.push(state.status));

        const first = h.run('first');
        posts[0](Response.json('first'));
        await first;
        assert.equal(posts.length, 2);
        assert.ok(h.is_pending());
        assert.equal(query.data(), 'second');
        assert.equal(states.at(-1), 'pending');
        if (strategy === 'refetch') {
            reads[0](Response.json('first'));
            await tick();
            assert.equal(query.data(), 'second');
        }
        posts[1](Response.json('second'));
        assert.equal(await second, 'second');
        if (strategy === 'refetch') {
            reads[1](Response.json('second'));
            await tick();
        }
        assert.equal(query.data(), strategy === 'refetch' ? 'second' : undefined);
        assert.equal(states.at(-1), 'success');
    });
}

test('a write started during a multi-key reset survives invalidation of the remaining keys', async () => {
    const a = observe();
    const other = ['cart', 'lines'];
    set_data(other, 'initial');
    const b = register_query({ key: other, fetcher: '/lines', options: { stale_time_ms: 60000 } });
    const posts = [];
    globalThis.fetch = () => new Promise(resolve => posts.push(resolve));
    const h = register_mutation({
        key: ['save'], runner: '/save', invalidates: [key, other],
        options: { optimistic_update: x => x, on_success_invalidate_strategy: 'reset' },
    });
    let second;
    a.subscribe(() => {
        if (!second && h.is_success()) second = h.run('second');
    });
    const first = h.run('first');
    posts[0](Response.json('saved'));
    await first;
    assert.equal(a.data(), 'second');
    assert.equal(b.data(), 'second');
    posts[1](Response.json('saved'));
    await second;
});
