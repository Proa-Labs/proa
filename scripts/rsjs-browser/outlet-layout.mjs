// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

import assert from 'node:assert/strict';

// Control the exact chunks exposed by fetch. HTTP intermediaries and the
// browser can split a code point, or combine the entire response in one read.
export async function outletLayout(page) {
    const names = ['a', 'b', 'pending', 'short', 'long', 'badKey', 'badBytes', 'badUtf8', 'oversized', 'broken', 'legacy'];
    const links = names.map(name => `<a href="/parts/${name}">${name}</a> `).join('');
    const menu = '<nav data-proa-static="rail" data-proa-pages="rev" data-proa-prefetch>';
    const open = '<!--proa:outlet:8--><table><tbody><!--proa:outlet:9-->';
    const after = '<!--/proa:outlet--></tbody></table><!--/proa:outlet-->' +
        '<script type="module" data-proa-navigation="1" src="/_proa/navigation.js"></script></body>';
    const before = '<body>' + menu + '</nav>' + open;
    const key = 'v1.' + 'a'.repeat(64);
    await page.mouse.move(1150, 620);
    await page.route('**/parts/home', route => route.fulfill({
        headers: { 'server-timing': 'proa-layout' }, contentType: 'text/html',
        body: '<!doctype html><title>home</title><body>' + menu + links + '</nav>' + open +
            '<tr><td><h1>home</h1></td></tr>' + after,
    }));
    await page.goto('http://localhost/parts/home');
    const rail = await page.locator('nav').elementHandle();
    await page.evaluate(({ before, after, key }) => {
        window.calls = [];
        window.received = [];
        document.addEventListener('proa:before-render', e => {
            const doc = e.detail.document;
            window.received.push([doc.title, doc.querySelector('tbody tr:nth-child(2)')?.textContent]);
        });
        const fetch = window.fetch;
        window.fetch = async (url, init) => {
            if (!url.pathname?.startsWith('/parts/')) return fetch(url, init);
            const name = url.pathname.split('/').at(-1);
            const offer = init.headers['X-Proa-Outlet'] ?? '';
            window.calls.push([name, offer]);
            const headers = { 'x-proa-navigation': '1' };
            const prefix = `<!doctype html><title>${name} · 日本語</title>`;
            const html = `<tr><td><h1>${name}</h1></td></tr><tr><td>✨</td></tr>`;
            if (!offer || name === 'legacy') {
                if (offer) Object.assign(headers, {
                    'x-proa-cache': 'rev', 'cache-control': 'private, max-age=15', vary: 'X-Proa-Cache',
                });
                return Response.json({ html: prefix + before + html + after, assets: '' }, { headers });
            }
            Object.assign(headers, {
                'x-proa-cache': 'rev', 'cache-control': 'private, max-age=15',
                vary: 'X-Proa-Cache, X-Proa-Outlet', 'content-type': 'application/vnd.proa.outlet.v1',
            });
            const encode = str => new TextEncoder().encode(str);
            const article = encode(html);
            const frame = {
                key: name === 'badKey' ? 'v1.' + 'b'.repeat(64) : key, prefix,
                layout: offer === 'v1' ? [before, after] : undefined,
                bytes: name === 'badBytes' ? -1 : article.length, assets: '',
            };
            const head = encode(JSON.stringify(frame) + '\n');
            return new Response(new ReadableStream({
                // Zero read-ahead ensures the second read fails only
                // after the navigation code accepted the control line.
                pull(stream) {
                    if (name === 'broken') stream.error(new Error('interrupted'));
                },
                cancel() {
                    if (name === 'oversized') window.discarded = true;
                },
                start(stream) {
                    if (name === 'oversized') {
                        // No newline or end of stream. Cancel before reading
                        // any more of this unbounded header.
                        stream.enqueue(new Uint8Array(128 * 1024 + 1).fill(32));
                        return;
                    }
                    if (name === 'a') {
                        // Boundaries inside both the header and the HTML.
                        for (const b of [...head, ...article]) stream.enqueue(Uint8Array.of(b));
                    } else if (name === 'pending') {
                        stream.enqueue(head);
                        stream.enqueue(article.slice(0, -1));
                        window.finishRead = () => { stream.enqueue(article.slice(-1)); stream.close(); };
                        return;
                    } else if (name === 'broken') {
                        stream.enqueue(head);
                        return;
                    } else {
                        const chunk = new Uint8Array([...head, ...article]);
                        if (name === 'badUtf8') chunk[head.length + 2] = 255;
                        stream.enqueue(name === 'short' ? chunk.slice(0, -1) : chunk);
                        if (name === 'long') stream.enqueue(Uint8Array.of(32));
                    }
                    stream.close();
                },
            }, { highWaterMark: 0 }), { headers });
        };
    }, { before, after, key });
    const follow = name => page.locator(`a[href="/parts/${name}"]`).evaluate(a => a.click());
    const visible = name => page.getByRole('heading', { name, exact: true }).waitFor();
    const calls = () => page.evaluate(() => window.calls);
    const expire = () => page.evaluate(() => {
        const now = Date.now;
        Date.now = () => now() + 16000;
    });
    for (const name of ['a', 'b', 'a']) {
        await follow(name);
        await visible(name);
        assert.equal(await page.title(), name + ' · 日本語');
    }
    assert.deepEqual(await calls(), [['a', 'v1'], ['b', key]]);
    // Expiry requires a fresh article, but the old layout identifier is
    // still useful because the server validates it against a new render.
    await expire();
    await follow('pending');
    await page.locator('[data-proa-pending]').waitFor();
    await visible('a');
    assert.equal(await page.evaluate(() => window.received.length), 3);
    await page.evaluate(() => window.finishRead());
    await visible('pending');
    assert.deepEqual((await calls()).at(-1), ['pending', key]);

    for (const name of ['short', 'long', 'badKey', 'badBytes', 'badUtf8', 'oversized', 'broken']) {
        await follow(name);
        await visible(name);
        assert.deepEqual((await calls()).slice(-2), [[name, key], [name, '']]);
    }
    assert.equal(await page.evaluate(() => window.discarded), true);
    await follow('a');
    await visible('a');
    await follow('broken');
    await visible('broken');
    assert.deepEqual((await calls()).slice(-2), [['broken', key], ['broken', '']]);
    await page.evaluate(() => document.dispatchEvent(new Event('proa:invalidate')));
    await follow('legacy');
    await visible('legacy');
    assert.deepEqual((await calls()).at(-1), ['legacy', 'v1']);
    // A JSON-only stop leaves a as the sole known layout. Revisiting a
    // after expiry must fetch fresh content and still offer its layout.
    for (const name of ['a', 'legacy']) {
        await follow(name);
        await visible(name);
    }
    await expire();
    const count = (await calls()).length;
    await follow('a');
    await visible('a');
    assert.deepEqual((await calls()).slice(count), [['a', key]]);
    assert.ok(await rail.evaluate(node => node.isConnected));
    assert.ok(await page.evaluate(() => window.received.every(([title, text]) => title.endsWith(' · 日本語') && text === '✨')));
    await rail.dispose();
}
