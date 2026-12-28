// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

import assert from 'node:assert/strict';

// A public menu shares a document with an ordinary menu. Only the former
// may fetch data on intent, and the server can still refuse reuse.
export async function publicLayout(page) {
    const root = 'http://localhost/public/';
    const requests = [], documents = [];
    const count = name => requests.filter(r => r.name === name).length;
    const link = name => page.getByRole('link', { name, exact: true });
    const visible = name => page.getByRole('heading', { name, exact: true }).waitFor();
    async function open(name) {
        await link(name).evaluate(node => node.click());
        await visible(name);
    }
    const names = ['home', 'one', 'two', 'two?v=1', 'two?v=2', 'stale', 'deny', 'large', 'vary',
        'saved', 'edited', 'slow', 'cancel', 'invalidate', 'oversize', 'b0', 'b1', 'b2', 'b3', 'b4', ...Array.from({ length: 9 }, (_, i) => 'n' + i)];
    const menu = names.map(name => `<a href="/public/${name}">${name}</a> `).join('');
    // A mouse left by another scenario on a menu item is real hover intent.
    await page.mouse.move(1150, 620);
    const blocked = new Map();
    const release = Promise.withResolvers();
    await page.context().addCookies([{ name: 'session', value: 'test', url: root }]);
    await page.route('**/public/**', async route => {
        const request = route.request();
        const name = request.url().slice(root.length);
        const headers = await request.allHeaders();
        const tagged = headers['x-proa-cache'];
        const client = headers['x-proa-client'];
        const html = `<!doctype html><title>${name}</title><body>` +
            `<nav data-proa-static="menu" data-proa-pages="v1" data-proa-prefetch>${client ? '' : menu}</nav>` +
            `<div data-proa-pages="v1"><a href="/public/ordinary">ordinary</a></div>` +
            `<!--proa:outlet:1--><h1>${name}</h1><!--/proa:outlet-->` +
            '<script type="module" src="/_proa/navigation.js" data-proa-navigation="0"></script>';
        if (!client) {
            documents.push(name);
            return route.fulfill({ body: html, contentType: 'text/html', headers: { 'server-timing': 'proa-layout' } });
        }
        requests.push({ name, tagged, cookie: headers.cookie });
        if (name === 'one' && count('one') === 1) await release.promise;
        if (tagged && blocked.has(name)) await blocked.get(name).promise;
        const cache = tagged ? {
            'x-proa-cache': name === 'stale' ? 'v0' : 'v1',
            'cache-control': name === 'deny' ? 'private, no-store' : 'private, max-age=15',
            vary: 'X-Proa-Client, X-Proa-Cache' + (name === 'vary' ? ', Cookie' : ''),
        } : {};
        const padding = name.startsWith('b') ? 'x'.repeat(440000)
            : tagged && ['large', 'oversize'].includes(name) ? 'x'.repeat(524288) : '';
        return route.fulfill({
            json: { html, assets: '', padding },
            headers: { 'x-proa-navigation': '1', ...cache },
        });
    });
    await page.goto(root + 'home');
    // WebKit may add same-origin cookies after Playwright's interception.
    // Inspect the browser's Request as well as the intercepted public read.
    await page.evaluate(() => {
        const fetch = window.fetch;
        window.credentialsLog = [];
        window.fetch = (input, init) => {
            const request = new Request(input, init);
            if (request.method === 'GET') window.credentialsLog.push(request.credentials);
            return fetch(input, init);
        };
    });
    const original = await link('one').elementHandle();
    // Focus starts a read. The click promotes the pending request and
    // cannot show a result before that same response is released.
    const started = page.waitForRequest(root + 'one');
    await link('one').focus();
    await started;
    await link('one').evaluate(node => node.click());
    await visible('home');
    release.resolve();
    await visible('one');
    assert.deepEqual(requests, [{ name: 'one', tagged: 'v1', cookie: undefined }]);
    await open('two');
    await page.goBack();
    await visible('one');
    await page.goForward();
    await visible('two');
    await open('one');
    assert.deepEqual(requests.map(r => r.name), ['one', 'two'], 'Forward, Back and repeat clicks use fresh payloads');
    assert.ok(await original.evaluate(node => node.isConnected));
    await open('two?v=1');
    await open('two?v=2');
    await open('two?v=1');
    assert.equal(count('two?v=1'), 1);
    assert.equal(count('two?v=2'), 1);

    await page.evaluate(() => document.dispatchEvent(new Event('proa:invalidate')));
    await open('one');
    assert.equal(count('one'), 2);
    await open('two');
    const advance = () => page.evaluate(() => {
        const now = Date.now;
        Date.now = () => now() + 16000;
    });
    await advance();
    await open('one');
    assert.equal(count('one'), 3, 'Expired entries require a new read');

    for (const name of ['slow', 'invalidate', 'cancel']) {
        const gate = Promise.withResolvers();
        blocked.set(name, gate);
        try {
            const started = page.waitForRequest(root + name);
            await link(name).focus();
            await started;
            await link(name).evaluate(node => node.click());
            await page.locator('a[data-proa-pending]').waitFor();
            if (name === 'slow') await advance();
            if (name === 'invalidate') {
                await page.evaluate(() => document.dispatchEvent(new Event('proa:invalidate')));
                // A fresh read must not wait on the obsolete request.
                await visible(name);
            }
            if (name === 'cancel') await page.evaluate(() => window.stop());
        } finally {
            gate.resolve();
            blocked.delete(name);
        }
        if (name === 'cancel') {
            await page.waitForFunction(() => !navigation.transition && location.pathname === '/public/invalidate');
            await visible('invalidate');
            await open('cancel');
            assert.equal(count(name), 2, 'Stop discards an in-flight public response');
        } else {
            await visible(name);
            assert.equal(count(name), name === 'slow' ? 1 : 2);
        }
    }
    await open('slow');
    assert.equal(count('slow'), 2, 'A slow read renders once and expires before reuse');
    await open('oversize');
    assert.equal(count('oversize'), 1, 'A large active read can finish without restarting');
    await open('one');
    await open('oversize');
    assert.equal(count('oversize'), 2);
    assert.equal(requests.at(-1).tagged, undefined);

    for (const name of ['deny', 'stale', 'vary', 'large']) {
        const start = page.waitForResponse(root + name);
        await link(name).focus();
        await start;
        assert.equal(await page.evaluate(() => window.navigationTest.prepared()), false);
        await open(name);
        const pair = requests.filter(r => r.name === name);
        assert.equal(pair.length, 2, name);
        assert.equal(pair[0].tagged, 'v1');
        assert.equal(pair[1].tagged, undefined);
        assert.deepEqual(await page.evaluate(() => window.credentialsLog.slice(-2)), ['omit', 'same-origin']);
    }

    await open('deny');
    assert.equal(count('deny'), 3, 'A refused link uses the ordinary path on later clicks');
    await link('edited').evaluate(a => { a.href += '?changed'; a.focus(); });
    await page.evaluate(() => Object.defineProperty(navigator, 'connection', {
        configurable: true, value: { saveData: true },
    }));
    await link('saved').focus();
    // Let a full dwell timer elapse with Save-Data enabled.
    await page.evaluate(() => new Promise(resolve => setTimeout(resolve, 120)));
    await link('ordinary').focus();
    await open('ordinary');
    assert.equal(count('edited?changed'), 0);
    assert.equal(count('saved'), 0);
    assert.equal(requests.at(-1).name, 'ordinary');
    assert.equal(requests.at(-1).tagged, undefined);
    assert.equal(await page.evaluate(() => window.credentialsLog.at(-1)), 'same-origin');
    await page.evaluate(() => { delete navigator.connection; });
    for (let i = 0; i < 9; ++i) await open('n' + i);
    await open('n1');
    assert.equal(count('n1'), 1);
    await open('n0');
    assert.equal(count('n0'), 2, 'The ninth URL evicts the oldest one');
    for (let i = 0; i < 5; ++i) await open('b' + i);
    await open('b1');
    assert.equal(count('b1'), 1);
    await open('b0');
    assert.equal(count('b0'), 2, 'The byte budget takes precedence over the URL count');
    assert.deepEqual(documents, ['home']);
    await original.dispose();
}
