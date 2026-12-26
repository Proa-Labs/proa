// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

import assert from 'node:assert/strict';
import { afterEach, test } from 'node:test';
import {
    dispose_page_query_state, get_entry, register_mutation, register_query, rsjs, set_data,
} from './rsjs-runtime-query.js';

const originalFetch = globalThis.fetch;
afterEach(() => {
    dispose_page_query_state();
    delete globalThis.document;
    globalThis.fetch = originalFetch;
});

function adjacent(kind, metadata) {
    const attributes = { type: 'application/json', [`data-rsjs-island-${kind}`]: 'owner' };
    return {
        getAttribute: () => null,
        nextElementSibling: {
            tagName: 'SCRIPT',
            textContent: JSON.stringify({ 0: metadata }),
            getAttribute: name => attributes[name] ?? null,
        },
    };
}

test('page seeds distinguish integer, string and escaped parts without decoding data', () => {
    const data = { $rsjsKeyV1: ['~9007199254740993'] };
    const key = { $rsjsKeyV1: [
        '~~rows', '~-9223372036854775808', { '~x': ['~18446744073709551615', '~~1', '~~~'] },
    ] };
    const table = {
        tagName: 'SCRIPT',
        type: 'application/json',
        textContent: JSON.stringify({ queries: [
            { key, state: { data } },
            { key: ['~rows', '9007199254740993'], state: { data: 'string' } },
            { key: ['~rows', '~9007199254740993'], state: { data: 'legacy' } },
        ] }),
    };
    globalThis.document = {
        querySelectorAll: selector => selector.includes('rsjs-query-seed-table') ? [table] : [],
    };
    const exact = ['~rows', -9223372036854775808n, { '~x': [18446744073709551615n, '~1', '~~'] }];
    assert.deepEqual(rsjs.query(exact).data(), data);
    assert.equal(rsjs.query(['~rows', '9007199254740993']).data(), 'string');
    assert.equal(rsjs.query(['~rows', '~9007199254740993']).data(), 'legacy');
    assert.equal(rsjs.query(['~rows', 9007199254740993n]).data(), undefined);
});

test('an adjacent locator uses the same identity as public lookup and a late live registration', () => {
    const root = adjacent('queries', {
        key: { $rsjsKeyV1: ['row', '~9007199254740993'] }, data: 'initial',
    });
    const opts = { island: 'owner', query_id: 0, root, fetcher: '/row' };
    const current = ['row', 9007199254740992n];
    set_data(current, 'current');
    const live = register_query({ ...opts, key: current, live_key: true });
    assert.equal(live.data(), 'current');
    const exact = ['row', 9007199254740993n];
    assert.equal(rsjs.query(exact).data(), 'initial');
    const fixed = register_query({ ...opts, key: null });
    set_data(exact, 'changed');
    assert.equal(fixed.data(), 'changed');
    assert.equal(live.data(), 'current');
    assert.equal(get_entry(['row', '9007199254740993']), undefined);
});

test('safe integers share identities across widths while unsafe Numbers and strings stay distinct', () => {
    for (const id of [0, -7, 42, Number.MIN_SAFE_INTEGER, Number.MAX_SAFE_INTEGER]) {
        set_data(['row', id], id);
        assert.equal(get_entry(['row', BigInt(id)]).data, id);
        assert.equal(get_entry(['row', String(id)]), undefined);
    }
    for (const id of [9007199254740992n, 9007199254740993n, -9007199254740992n]) {
        set_data(['row', id], id);
        assert.equal(get_entry(['row', Number(id)]), undefined);
        assert.equal(get_entry(['row', String(id)]), undefined);
    }
});

test('server mutation metadata invalidates the exact prefix of imperative writes', async () => {
    const id = 9007199254740992n;
    const others = [id + 1n, Number(id), String(id), '~' + id];
    for (const part of [id, ...others]) set_data(['row', { id: part }, 'details'], part);
    const stub = rsjs.query(['row', 42]);
    set_data(['row', 42n], 'small');
    assert.equal(stub.data(), 'small');
    const root = adjacent('mutations', {
        key: { $rsjsKeyV1: ['save', '~9007199254740992'] },
        invalidates: { $rsjsKeyV1: [['row', { id: '~9007199254740992' }], ['row', 42]] },
    });
    register_mutation({
        island: 'owner', mutation_id: 0, root, key: null, invalidates: [],
        runner: { url: '/save', method: 'POST', response: 'empty' },
        options: { on_success_invalidate_strategy: 'reset' },
    });
    globalThis.fetch = async () => new Response(null, { status: 204 });
    await rsjs.mutation(['save', id]).run('edit');
    assert.equal(get_entry(['row', { id }, 'details']).data, undefined);
    assert.equal(stub.data(), undefined);
    for (const part of others) {
        assert.equal(get_entry(['row', { id: part }, 'details']).data, part);
    }
});
