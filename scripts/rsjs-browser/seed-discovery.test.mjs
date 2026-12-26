// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

import assert from 'node:assert/strict';
import { linkedTest } from './linked.mjs';

// Exercise the same module as the real linked owner, before it hydrates.
linkedTest('query-identity', async ({ page, hydrate }) => {
    const observations = await page.evaluate(async () => {
        const {
            dispose_page_query_state, dispose_query, register_query, rsjs, set_data,
        } = await import('/rsjs-runtime-query.js');
        const root = document.createElement('div');
        const table = document.createElement('script');
        table.id = 'rsjs-query-seed-table';
        table.type = 'application/json';
        const rows = Array.from({ length: 100 }, (_, i) => ({
            key: ['batch', i], state: { data: i }, rank: 'z',
        }));
        table.textContent = JSON.stringify({ queries: rows });
        document.body.append(table);
        const content = Object.getOwnPropertyDescriptor(Node.prototype, 'textContent');
        const select = document.querySelectorAll;
        let reads = 0, scans = 0;
        Object.defineProperty(table, 'textContent', {
            configurable: true,
            get() { reads++; return content.get.call(this); },
        });
        document.querySelectorAll = function (selector) {
            if (selector.includes('rsjs-query-seed-table')) scans++;
            return select.call(this, selector);
        };
        const data = [];
        try {
            for (const row of rows) {
                const handle = register_query({
                    island: 'batch', root, query_id: row.state.data, key: row.key, fetcher: '/batch',
                });
                data.push(handle.data());
                dispose_query(handle);
            }
        } finally {
            delete table.textContent;
            document.querySelectorAll = select;
        }
        const blob = (i, data, rank) => JSON.stringify({ queries: [{
            key: rows[i].key, state: { data }, rank,
        }] });
        const read = i => rsjs.query(rows[i].key).data();
        const changes = [];
        // Same-turn edits precede delivery of the observer callback.
        table.firstChild.data = blob(1, 'text node', 'f');
        changes.push(read(1));
        table.textContent = blob(1, 'replaced', 'e');
        changes.push(read(1));
        table.textContent = blob(1, 'worse rank', 'x');
        changes.push(read(1));
        const container = document.createElement('div');
        const late = table.cloneNode();
        late.textContent = blob(2, 'streamed', 'd');
        container.append(late);
        document.body.append(container);
        changes.push(read(2));
        late.type = 'text/plain';
        late.textContent = blob(3, 'typed', 'c');
        changes.push(read(3));
        late.type = 'application/json';
        changes.push(read(3));
        late.id = 'unrelated';
        late.textContent = blob(4, 'retagged', 'b');
        changes.push(read(4));
        late.id = table.id;
        // Also exercise asynchronous observer delivery between reads.
        await new Promise(resolve => setTimeout(resolve, 0));
        changes.push(read(4));
        set_data(rows[5].key, 'saved');
        late.textContent = blob(5, 'late', 'a');
        changes.push(read(5));
        container.remove();
        late.textContent = blob(6, 'detached', 'a');
        changes.push(read(6));
        dispose_page_query_state();
        changes.push(read(1), read(2) ?? null);
        table.remove();
        dispose_page_query_state();
        return { scans, reads, data, changes };
    });
    assert.deepEqual(observations.data, Array.from({ length: 100 }, (_, i) => i));
    assert.deepEqual(observations.changes, [
        'text node', 'replaced', 'replaced', 'streamed', 3, 'typed', 4, 'retagged',
        'saved', 6, 'worse rank', null,
    ]);
    assert.equal(observations.scans, 1);
    assert.equal(observations.reads, 1);
    await hydrate();
    assert.deepEqual((await page.locator('p').allTextContents()).slice(0, 2), ['even', 'odd']);
});
