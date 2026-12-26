// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

import assert from 'node:assert/strict';
import { afterEach, test } from 'node:test';
import {
    dispose_page_query_state, dispose_query, register_query, rsjs,
} from './rsjs-runtime-query.js';

afterEach(() => {
    dispose_page_query_state();
    delete globalThis.document;
    delete globalThis.MutationObserver;
});

function page(data, rank) {
    const el = {
        tagName: 'SCRIPT', type: 'application/json',
        textContent: JSON.stringify({ queries: [{ key: ['row'], state: { data }, rank }] }),
    };
    return {
        scans: 0,
        querySelectorAll(selector) {
            if (!selector.includes('rsjs-query-seed-table')) return [];
            this.scans++;
            return [el];
        },
    };
}

function read() {
    const handle = register_query({ root: {}, island: 'row', query_id: 0, key: ['row'], fetcher: '/row' });
    const data = handle.data();
    dispose_query(handle);
    return data;
}

test('without observer support each registration scans once and still sees changes', () => {
    globalThis.document = page(7, 'z');
    assert.equal(read(), 7);
    assert.equal(document.scans, 1);
    Object.assign(document, page(8, 'a'));
    assert.equal(read(), 8);
    assert.equal(document.scans, 1);
});

test('page disposal and a replaced document both retire the scan', () => {
    const active = new Set();
    globalThis.MutationObserver = class {
        observe(target) { this.target = target; active.add(target); }
        disconnect() { active.delete(this.target); }
        takeRecords() { return []; }
    };
    globalThis.document = page(5, 'c');
    assert.equal(rsjs.query(['row']).data(), 5);
    assert.equal(read(), 5);
    assert.equal(document.scans, 1);
    globalThis.document = page(4, 'b');
    assert.equal(read(), 4);
    assert.deepEqual([...active], [document]);
    dispose_page_query_state();
    assert.equal(active.size, 0);
    assert.equal(read(), 4);
    assert.equal(document.scans, 2);
});

test('a host with an unsupported observer target still rescans', () => {
    globalThis.document = page(2, 'b');
    let attempts = 0;
    let disconnects = 0;
    globalThis.MutationObserver = class {
        observe() {
            attempts++;
            throw new TypeError('Not a DOM node');
        }
        takeRecords() { return []; }
        disconnect() { disconnects++; }
    };
    assert.equal(read(), 2);
    Object.assign(document, page(1, 'a'));
    assert.equal(read(), 1);
    assert.equal(attempts, 2);
    assert.equal(disconnects, 2);

    // A partial observer without takeRecords cannot detect same-turn edits.
    delete globalThis.MutationObserver.prototype.takeRecords;
    Object.assign(document, page(0, '0'));
    assert.equal(read(), 0);
    assert.equal(attempts, 2);
});

test('a synchronous subscriber can register a query later in the same seed table', () => {
    let dirty = false;
    globalThis.MutationObserver = class {
        observe() {}
        disconnect() {}
        takeRecords() {
            if (!dirty) return [];
            dirty = false;
            return [{}];
        }
    };
    globalThis.document = page(7, 'z');
    const first = rsjs.query(['row']);
    let nested;
    const stop = first.subscribe(() => {
        nested = rsjs.query(['later']).data();
    });
    const table = {
        tagName: 'SCRIPT', type: 'application/json',
        textContent: JSON.stringify({ queries: [
            { key: ['row'], rank: 'a', state: { data: 8 } },
            { key: ['later'], state: { data: 9 } },
        ] }),
    };
    document.querySelectorAll = selector => selector.includes('rsjs-query-seed-table') ? [table] : [];
    dirty = true;
    const last = rsjs.query(['later']).data();
    stop();
    assert.equal(first.data(), 8);
    assert.equal(last, 9);
    assert.equal(nested, 9);
});

test('a truncated table is retried even if the host delivers no mutation record', t => {
    globalThis.MutationObserver = class {
        observe() {}
        takeRecords() { return []; }
        disconnect() {}
    };
    const table = { tagName: 'SCRIPT', type: 'application/json', textContent: '{"queries":[' };
    globalThis.document = { querySelectorAll: selector => selector.includes('rsjs-query-seed-table') ? [table] : [] };
    const warn = t.mock.method(console, 'warn', () => {});
    assert.equal(rsjs.query(['row']).data(), undefined);
    assert.equal(warn.mock.callCount(), 1);
    table.textContent += '{"key":["row"],"state":{"data":12}}]}';
    assert.equal(read(), 12);
});
