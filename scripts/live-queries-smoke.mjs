// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

// Start the linked app in examples/live-queries, then run this file with Node.
import assert from 'node:assert/strict';
import http from 'node:http';
import { once } from 'node:events';
import { setTimeout as wait } from 'node:timers/promises';
import { chromium } from 'playwright';

// A local reverse proxy lets us drop real EventSource sockets and commit
// changes in the disconnect window, without adding test hooks to the app.
const connections = new Set();
let rejectNextReconnect = false;
const proxy = http.createServer((request, response) => {
    // A reverse proxy can answer the browser's native retry during a deploy.
    // Chromium then reports CLOSED and RSJS must reopen the subscription.
    if (rejectNextReconnect && request.url === '/api/events') {
        rejectNextReconnect = false;
        response.writeHead(503).end();
        return;
    }
    const upstream = http.request({
        host: '127.0.0.1', port: process.env.PORT || 5562,
        path: request.url, method: request.method, headers: request.headers,
    }, stream => {
        response.writeHead(stream.statusCode, stream.headers);
        if (request.url === '/api/events') connections.add(response);
        stream.on('error', () => response.destroy());
        stream.pipe(response);
    });
    upstream.on('error', () => response.destroy());
    response.on('close', () => {
        connections.delete(response);
        upstream.destroy();
    });
    request.pipe(upstream);
});
proxy.listen(0, '127.0.0.1');
await once(proxy, 'listening');
const url = 'http://127.0.0.1:' + proxy.address().port;

const browser = await chromium.launch();
const errors = [];
async function tab(context) {
    const page = await context.newPage();
    page.setDefaultTimeout(8000);
    page.on('pageerror', error => errors.push(error));
    let reads = 0;
    page.on('response', response => {
        if (response.url() === url + '/api/cart') reads++;
    });
    const firstRead = page.waitForResponse(url + '/api/cart');
    const document = await page.goto(url);
    assert.equal(document.status(), 200);
    assert.equal((await document.text()).match(/data-cart-count/g)?.length, 2);
    await firstRead;
    return {
        page, reads: () => reads,
        click: name => page.getByRole('button', { name }).click(),
        count: n => page.waitForFunction(n => {
            const nodes = document.querySelectorAll('[data-cart-count]');
            return nodes.length === 2 && Array.from(nodes).every(node => node.textContent === String(n));
        }, n),
    };
}

try {
    const owner = await browser.newContext();
    const other = await browser.newContext();
    assert.equal((await other.request.get(url + '/api/events', { timeout: 2000 })).status(), 401);
    const a = await tab(owner);
    const b = await tab(owner);
    const c = await tab(other);
    assert.equal(connections.size, 3);
    await a.click('Add and refetch');
    await Promise.all([a.count(1), b.count(1)]);
    assert.deepEqual([a.reads(), b.reads(), c.reads()], [2, 2, 1]);

    await a.click('Add and push');
    await Promise.all([a.count(2), b.count(2), c.count(0)]);
    assert.deepEqual([a.reads(), b.reads(), c.reads()], [2, 2, 1]);
    const rejected = await owner.request.post(url + '/api/add/invalid');
    assert.equal(rejected.status(), 400);
    await wait(100);
    assert.deepEqual([a.reads(), b.reads(), c.reads()], [2, 2, 1]);

    rejectNextReconnect = true;
    for (const connection of connections) connection.destroy();
    assert.equal((await owner.request.post(url + '/api/add/set')).status(), 204);
    await Promise.all([a.count(3), b.count(3)]);
    await c.count(0);
    for (let i = 0; c.reads() < 2 && i < 100; i++) await wait(50);
    assert.equal(rejectNextReconnect, false);
    assert.equal(connections.size, 3);
    assert.deepEqual([a.reads(), b.reads(), c.reads()], [3, 3, 2]);

    const progress = a.page.locator('[aria-live]');
    await a.click('Print receipt');
    await a.page.waitForFunction(() => document.querySelector('[aria-live]').textContent === 'pending 50%');
    assert.equal(await a.page.locator('pre').innerText(), 'Receipt\n');
    await a.click('Cancel');
    await progress.getByText('cancelled 50%').waitFor();
    await a.click('Print receipt');
    await progress.getByText('success 100%').waitFor();
    assert.equal(await a.page.locator('pre').innerText(), 'Receipt\n3 items\n');
    await Promise.all([a, b, c].map(t => t.page.goto('about:blank')));
    for (let i = 0; connections.size && i < 50; i++) await wait(20);
    assert.equal(connections.size, 0);
    assert.deepEqual(errors, []);
    console.log('Live cart passed with three tabs, two sessions, 503 recovery, cancellation and cleanup.');
} finally {
    await browser.close();
    proxy.close();
    proxy.closeAllConnections();
}
