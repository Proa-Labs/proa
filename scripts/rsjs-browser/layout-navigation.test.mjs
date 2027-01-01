// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { linkedTest } from './linked.mjs';
import { outletLayout } from './outlet-layout.mjs';
import { publicLayout } from './public-layout.mjs';

const moduleSource = readFileSync(new URL(
    '../../proa_framework/proa_framework_core/src/navigation.js', import.meta.url,
), 'utf8');

linkedTest('layout-navigation', async ({ page, files }) => {
    const runtimeTag = files.get('runtime.html');
    const navigation = `const streamRuntimeTag = ${JSON.stringify(runtimeTag)};\n${moduleSource}\nwindow.navigationTest = { snapshot, commonDepth, prepared: () => intent?.result };`;
    // Use the real linked HTML, owner modules and runtime. Only the HTTP
    // transport is simulated. The Axum tests cover the server representation.
    const [nav, aside, counter, footer, toggle] = await page.locator('rsjs-island').evaluateAll(roots => roots.map(root => ({
        html: root.outerHTML + root.nextElementSibling.outerHTML,
        module: `<script type="module" src="/${root.dataset.rsjsIslandRoot}.js"></script>`,
    })));
    const documents = [], visits = [], checks = [];
    let payload = response => response;
    let extraHead = '';
    await page.route('**/navigation.js', route => route.fulfill({ body: navigation, contentType: 'text/javascript' }));
    // A CDN can append a module and a newline to full HTML only. Out-of-order
    // Suspense also appends Proa's $proaBatch runtime and swap scripts to full
    // HTML only. The JSON layout response still contains only origin markup.
    const beacon = '\n<script type="module" src="/beacon.mjs"></script>\n';
    const suspenseTail = files.get('tail.html');
    const placeholder = id => `<!--proa:start:${id}--><em>loading</em><!--proa:end:${id}-->`;
    let timeoutInLayout = false;
    let extraBodyScript = '';
    await page.route('**/beacon.mjs', route => route.fulfill({ body: '', contentType: 'text/javascript' }));
    await page.route('**/_proa/visit', route => {
        const request = route.request();
        assert.equal(request.method(), 'HEAD');
        const path = request.headers()['x-proa-path'];
        checks.push(path);
        return route.fulfill({ status: 204, headers: path === '/page/invite' ? {} : { 'x-proa-navigation': '1' } });
    });
    await page.route('**/page/*', route => {
        const request = route.request();
        const slug = new URL(request.url()).pathname.split('/').pop();
        const client = request.headers()['x-proa-client'] === 'layout';
        const account = slug === 'other' ? 'beta' : 'alpha';
        const placeholders = [1, 7, 3, timeoutInLayout ? 9 : 2].map(placeholder).join('');
        const inner = slug === 'settings' ? 3 : 2;
        const island = slug === 'billing' ? toggle : counter;
        const links = ['home', 'billing', 'settings', 'other', 'reload', 'invite'].map(name =>
            (name === 'settings' ? '<span data-proa-pages="release-1">' : '') +
            `<a href="/page/${name}"${name === slug ? ' aria-current="page"' : ''}` +
            `${name === 'reload' ? ' data-proa-reload' : ''}>${name}</a>` +
            (name === 'settings' ? '</span>' : ''),
        ).join('');
        const assets = '<script type="module" src="/rsjs-runtime.js"></script>' + counter.module +
            (island === counter ? '' : island.module);
        const html = `<!doctype html><html data-proa-local-class="dark"><head><title>${slug}</title>` +
            '<script data-proa-once>document.documentElement.classList.add("dark")</script>' +
            extraHead + '<noscript><link rel="stylesheet" href="/no-js.css" /></noscript></head><body style="min-height:2200px">' +
            `<nav data-account="${account}">${links}${nav.html}<input aria-label="Draft"><template></template>` +
            `<p>Hi ${client ? 'Ada' : placeholder(timeoutInLayout ? 2 : 9)}!</p></nav>` +
            `<template><template>menu for ${account}</template></template>` +
            `<!--proa:outlet:1--><aside>${aside.html}</aside>` +
            `<main style="height:200px;overflow:auto"><!--proa:outlet:${inner}-->` +
            `<h1>${slug}</h1>${island.html}${client ? '' : placeholders}<noscript><i>Fallback</i></noscript>` +
            '<div style="height:1000px"></div><!--/proa:outlet--></main><!--/proa:outlet-->' +
            `<footer>${footer.html}</footer>` +
            `<script type="module" src="/_proa/navigation.js" data-proa-navigation="0"></script>` +
            `${client ? extraBodyScript : assets + beacon + extraBodyScript}</body></html>${client ? '' : suspenseTail}`;
        if (client) {
            visits.push(slug);
            return route.fulfill({ json: payload({ html, assets }), headers: { 'x-proa-navigation': '1' } });
        }
        documents.push(slug);
        return route.fulfill({ body: html, contentType: 'text/html',
            headers: slug === 'invite' ? {} : { 'server-timing': 'proa-layout' } });
    });

    const click = slug => page.getByRole('link', { name: slug, exact: true }).click();
    const visible = slug => page.getByRole('heading', { name: slug }).waitFor();
    const leaf = 'main > rsjs-island';
    const paneTop = () => page.locator('main').evaluate(node => node.scrollTop);
    const count = async (parent, value) => {
        const button = page.locator(parent + ' button');
        await button.click();
        assert.equal(await button.textContent(), value);
    };
    await page.goto('http://localhost/page/home');
    // A script can wrap the outer outlet with a link. Its selection is
    // part of both retained frames. Leaf and static menu links are separate.
    const groups = await page.evaluate(() => {
        const { snapshot, commonDepth } = window.navigationTest;
        function make(version) {
            const doc = new DOMParser().parseFromString(
                '<body><a href="/wrap" id="wrap"><!--proa:outlet:1--><section>' +
                '<!--proa:outlet:2--><div data-proa-pages="' + version + '"></div>' +
                '<!--/proa:outlet--></section><!--/proa:outlet--></a>' +
                '<a href="/footer" id="footer"></a>' +
                '<script type="module" src="/_proa/navigation.js" data-proa-navigation="0"></script>',
                'text/html',
            );
            const section = doc.querySelector('section');
            section.insertAdjacentHTML('afterbegin', '<a href="/before" id="before"></a>');
            section.insertAdjacentHTML('beforeend', '<a href="/after" id="after"></a>');
            section.querySelector('div').innerHTML =
                '<a href="/leaf" id="leaf"></a><nav data-proa-static="menu"><a href="/static"></a></nav>';
            return snapshot(doc);
        }
        const current = make('one');
        return {
            links: current.frames.map(frame => frame.links.map(a => a.id)),
            same: commonDepth(current, make('one')),
            changed: commonDepth(current, make('two')),
        };
    });
    assert.deepEqual(groups, { links: [['wrap', 'footer'], ['wrap', 'before', 'after']], same: 2, changed: 0 });
    assert.equal(await page.locator('nav p').textContent(), 'Hi Ada!');
    assert.equal(await page.locator('nav p').evaluate(node => node.childNodes.length), 3);
    assert.equal(await page.locator('[data-single]').textContent(), 'one');
    assert.deepEqual(await page.locator('[data-batch]').allTextContents(), ['seven', 'three']);
    assert.equal(await page.locator('main em').count(), 1);
    await count('nav', '1');
    await count('aside', '1');
    await count(leaf, '1');
    await count('footer', '1');
    await page.locator('input').fill('in progress');
    await page.evaluate(() => {
        document.querySelector('main').scrollTop = 425;
        window.shell = document.querySelector('nav');
        window.section = document.querySelector('aside');
        const symbol = Symbol.for('rsjs.page-runtime');
        const runtime = window[symbol];
        window.disposals = 0;
        window[symbol] = {
            ...runtime,
            disposeSubtree(node) {
                const removed = runtime.disposeSubtree(node);
                if (node.matches('rsjs-island')) window.disposals += removed;
                return removed;
            },
        };
    });
    // A changed href in an otherwise trusted menu still needs a probe.
    const changed = page.waitForResponse(r => r.request().headers()['x-proa-path'] === '/page/edited');
    await page.evaluate(() => {
        const link = document.querySelector('[data-proa-pages] a');
        link.href = '/page/edited';
        link.focus();
        link.href = '/page/settings';
        link.blur();
    });
    await changed;
    assert.deepEqual(checks.splice(0), ['/page/edited']);
    // A deliberate hover over an unclassified link may warm the route
    // check but must not run the destination handler.
    const hovered = page.waitForResponse(r => r.request().headers()['x-proa-path'] === '/page/other');
    await page.getByRole('link', { name: 'other', exact: true }).hover();
    await hovered;
    assert.deepEqual(checks.splice(0), ['/page/other']);
    assert.deepEqual(visits, []);
    // Keyboard focus checks only the route table. Activation reuses that
    // answer without calling the Page early or repeating the check.
    const checking = page.waitForRequest('**/_proa/visit');
    await page.getByRole('link', { name: 'billing' }).focus();
    await checking;
    assert.deepEqual(visits, []);
    await click('billing');
    await visible('billing');
    assert.deepEqual(checks, ['/page/billing']);
    assert.deepEqual(visits, ['billing']);
    assert.deepEqual(documents, ['home']);
    assert.ok(await page.evaluate(() => document.documentElement.classList.contains('dark')));
    assert.equal(await paneTop(), 0);
    assert.equal(await page.title(), 'billing');
    assert.equal(await page.evaluate(() => window.disposals), 1);
    assert.equal(await page.locator('noscript i').count(), 0);
    assert.equal(await page.evaluate(() => document.activeElement.tagName), 'H1');
    assert.equal(await page.locator('[aria-current]').textContent(), 'billing');
    assert.equal(await page.locator('input').inputValue(), 'in progress');
    assert.ok(await page.evaluate(() => shell === document.querySelector('nav') && section === document.querySelector('aside')));
    await count('nav', '2');
    await count('aside', '2');
    await count('footer', '2');
    await count(leaf, 'true'); // Module absent from the first document.
    await page.locator('main').evaluate(node => node.scrollTop = 240);

    await page.goBack();
    await visible('home');
    assert.equal(await paneTop(), 425);
    await count(leaf, '1'); // Remount an already imported owner.
    await page.goForward();
    await visible('billing');
    assert.equal(await paneTop(), 240);
    await count(leaf, 'true');
    // A long flat list used to make Range.intersectsNode walk preceding
    // siblings for every anchor. Count calls rather than timing the browser.
    await page.evaluate(() => {
        const original = Range.prototype.intersectsNode;
        window.linkChecks = 0;
        Range.prototype.intersectsNode = function (node) {
            if (node.localName === 'a') window.linkChecks++;
            return original.call(this, node);
        };
    });
    payload = ({ html, assets }) => ({
        html: html.replace('</h1>', '</h1>' + '<a href="/page/home">item</a>'.repeat(2000)), assets,
    });
    await click('settings');
    await visible('settings');
    payload = response => response;
    assert.equal(await page.locator('main a').count(), 2000);
    assert.equal(await page.evaluate(() => window.linkChecks), 0);
    assert.ok(!checks.includes('/page/settings'));
    assert.equal(await page.locator('[aria-current]').textContent(), 'settings');
    assert.ok(await page.evaluate(() => shell === document.querySelector('nav') && !section.isConnected));
    await count('nav', '3');
    await count('aside', '1');
    await count('footer', '3');
    assert.deepEqual(documents, ['home']);

    // An island owns these URL changes. Back must leave the Page alive.
    await count(leaf, '1');
    await page.evaluate(() => {
        history.pushState({}, '', '?tab=one');
        history.pushState({}, '', '?tab=two');
        history.replaceState({}, '', '?tab=three');
    });
    const before = visits.length;
    await page.goBack();
    await page.waitForFunction(() => !navigation.transition);
    assert.equal(new URL(page.url()).search, '?tab=one');
    assert.equal(visits.length, before);
    await count(leaf, '2');

    // Same registration, different workspace. Never retain account data.
    await click('other');
    await visible('other');
    assert.equal(await page.locator('nav').getAttribute('data-account'), 'beta');
    assert.equal(await page.locator('input').inputValue(), '');
    await click('reload');
    await visible('reload');
    // A full reload can show the heading before the navigation module runs.
    // Let it install the listener before duringVisit expects a layout fetch.
    await page.waitForLoadState('load');
    assert.deepEqual(documents, ['home', 'other', 'reload']);
    assert.ok(!visits.includes('reload'));
    assert.ok(!checks.includes('/page/reload'));

    async function duringVisit(slug, interrupt) {
        const path = '/page/' + slug;
        let release;
        const blocked = new Promise(resolve => { release = resolve; });
        await page.route('**' + path, async route => {
            await blocked;
            await route.abort('aborted');
        }, { times: 1 });
        try {
            const pending = page.waitForRequest(r => r.url().endsWith(path) && r.resourceType() === 'fetch');
            await page.evaluate(path => document.querySelector(`a[href="${path}"]`).click(), path);
            await pending;
            await interrupt();
        } finally {
            release();
        }
    }

    // A filter update after Stop must not resurrect a cancelled link.
    const replace = () => page.evaluate(() => history.replaceState({}, '', '?tab=one'));
    await duringVisit('billing', async () => {
        await page.locator('a[href="/page/billing"][data-proa-pending]').waitFor();
        assert.equal(await page.locator('[data-proa-pending]').count(), 1);
        await visible('reload');
        await page.evaluate(() => window.stop());
    });
    await page.waitForFunction(() => !navigation.transition && location.pathname === '/page/reload');
    assert.equal(await page.locator('[data-proa-pending]').count(), 0);
    await replace();
    await page.waitForFunction(() => !navigation.transition);
    assert.equal(new URL(page.url()).pathname, '/page/reload');

    // A delayed filter update must not swallow a link click in precommit.
    await duringVisit('settings', replace);
    await visible('settings');

    // WebKit and older browser versions commit before the fetch arrives.
    await page.evaluate(() => {
        const intercept = NavigateEvent.prototype.intercept;
        NavigateEvent.prototype.intercept = function ({ precommitHandler, ...options }) {
            intercept.call(this, options);
        };
    });
    // A native 204 leaves the old document in place under its own URL.
    // Firefox can discard a no-content navigation without a response event.
    await page.route('**/export', route => route.fulfill({ status: 204 }));
    await duringVisit('billing', async () => {
        const exported = page.waitForRequest('**/export');
        await page.evaluate(() => {
            const link = document.createElement('a');
            link.href = '/export';
            link.dataset.proaReload = '';
            document.body.append(link);
            link.click();
        });
        assert.equal((await exported).resourceType(), 'document');
        await page.waitForFunction(() => !navigation.transition);
    });
    assert.equal(new URL(page.url()).pathname, '/page/settings');
    await visible('settings');
    await duringVisit('home', async () => {
        // Closing a native dialog submits a form without leaving this tab.
        await page.evaluate(() => {
            const dialog = document.createElement('dialog');
            dialog.innerHTML = '<form method="dialog"><button>Close</button></form>';
            document.body.append(dialog);
            dialog.showModal();
            dialog.querySelector('button').click();
            dialog.remove();
        });
        assert.equal(new URL(page.url()).pathname, '/page/home');
        await replace();
    });
    await visible('home');
    assert.equal(new URL(page.url()).search, '?tab=one');

    // Each incompatible response must produce a real document visit.
    // Leave the full HTML route alone so the browser can recover normally.
    for (const [slug, change] of [
        ['settings', ({ html, assets }) => ({ html: html.replace('release-1', 'release-2'), assets })],
        ['billing', ({ assets }) => ({ assets })],
        ['home', ({ html, assets }) => ({ html: html.replace('</body>', () => runtimeTag + '</body>'), assets })],
        ['billing', ({ html, assets }) => ({ html: html.replace('</body>', '<script>$proa(1);</script></body>'), assets })],
        ['home', ({ html, assets }) => ({ html: html.replace('</h1>', '</h1><script data-proa-once>run()</script>'), assets })],
        ['billing', ({ html, assets }) => ({ html, assets: assets + '<script>run()</script>' })],
        ['home', ({ html, assets }) => ({ html: html.replace('</body>', '<footer>Changed</footer></body>'), assets })],
        ['billing', ({ html, assets }) => ({ html: html.replace('</body>', 'Changed\n</body>'), assets })],
        ['home', ({ html, assets }) => ({ html: html.replace('</body>', '&nbsp;</body>'), assets })],
        ['billing', ({ html, assets }) => ({ html: html.replace('menu for alpha', 'menu for beta'), assets })],
        ['home', ({ html, assets }) => ({ html: html.replace('<html ', '<html class="editor" '), assets })],
    ]) {
        const before = [visits.length, documents.length];
        payload = change;
        await click(slug);
        await visible(slug);
        await page.waitForLoadState('load');
        assert.deepEqual(visits.slice(before[0]), [slug]);
        assert.deepEqual(documents.slice(before[1]), [slug]);
    }

    // A link to an endpoint outside the Page router must run just once.
    // A document without the server signal cannot start a layout visit.
    const prior = visits.length;
    await click('invite');
    await visible('invite');
    await click('home');
    await visible('home');
    assert.deepEqual(visits.slice(prior), []);
    assert.deepEqual(documents.slice(-2), ['invite', 'home']);

    // A sign-in script may deliberately start a fresh document.
    await page.evaluate(() => location.assign('/page/billing'));
    await visible('billing');
    assert.equal(documents.at(-1), 'billing');
    assert.deepEqual(visits.slice(prior), []);

    // Reload clears the path cache. If the check fails on Back, keep the
    // visible entry and its state, then let the next Back try again.
    payload = response => response;
    await click('settings');
    await visible('settings');
    await Promise.all([page.waitForEvent('load'), page.evaluate(() => location.reload())]);
    await page.locator('input').fill('keep this');
    const checkpoint = documents.length;
    await page.route('**/_proa/visit', route => route.abort('aborted'), { times: 1 });
    await Promise.all([
        page.waitForEvent('requestfailed', req => req.url().endsWith('/_proa/visit')),
        page.evaluate(() => history.back()),
    ]);
    await page.waitForFunction(() => !navigation.transition && location.pathname === '/page/settings');
    assert.equal(await page.locator('input').inputValue(), 'keep this');
    await page.goBack();
    await visible('billing');
    assert.equal(await page.locator('input').inputValue(), 'keep this');
    assert.equal(documents.length, checkpoint);

    // An actual response, including a gateway error at the check endpoint,
    // still lets the browser load the destination as a document.
    await Promise.all([page.waitForEvent('load'), page.evaluate(() => location.reload())]);
    await page.evaluate(() => {
        const original = window.fetch;
        window.fetch = (url, init) => init?.method === 'HEAD'
            ? Promise.resolve(new Response(null, { status: 503 })) : original(url, init);
        history.forward();
    });
    await visible('settings');
    assert.deepEqual(documents.slice(checkpoint), ['billing', 'settings']);

    // A full reload on Back must restore the destination's offset.
    await page.goto('http://localhost/page/home');
    await page.evaluate(() => {
        window.scrollTo(0, 300);
        document.querySelector('a[href="/page/billing"]').click();
    });
    await visible('billing');
    const requireReload = () => page.evaluate(() => {
        document.addEventListener('proa:before-render', event => event.preventDefault(), { once: true });
        history.back();
    });
    await page.evaluate(() => window.scrollTo(0, 790));
    await Promise.all([page.waitForEvent('load'), requireReload()]);
    await visible('home');
    await page.waitForFunction(() => window.scrollY === 300);

    // The outgoing document may be too short to hold that offset.
    await page.evaluate(() => document.querySelector('a[href="/page/billing"]').click());
    await visible('billing');
    await page.evaluate(() => { document.body.style.minHeight = ''; });
    assert.equal(await page.evaluate(() => document.scrollingElement.scrollHeight), page.viewportSize().height);
    await Promise.all([page.waitForEvent('load'), requireReload()]);
    await visible('home');
    await page.waitForFunction(() => window.scrollY === 300);

    // A newer native click wins even if the fallback reload is in flight.
    await click('billing');
    await visible('billing');
    const bounds = await page.locator('[data-proa-reload]').boundingBox();
    let release;
    const stall = new Promise(resolve => { release = resolve; });
    const holdReload = async route => {
        if (!route.request().isNavigationRequest()) return route.fallback();
        await stall;
        await route.abort('aborted');
    };
    await page.route('**/page/home', holdReload);
    try {
        await Promise.all([
            page.waitForRequest(r => r.isNavigationRequest() && r.url().endsWith('/page/home')),
            requireReload(),
        ]);
        await page.mouse.click(bounds.x + 4, bounds.y + 4);
        await visible('reload');
    } finally {
        release();
        await page.unroute('**/page/home', holdReload);
    }

    // Only completed swaps can match a retained layout. A timeout leaves the
    // fallback and markers in place, so the sibling needs a fresh document.
    timeoutInLayout = true;
    await page.goto('http://localhost/page/home');
    assert.equal(await page.locator('nav p').textContent(), 'Hi loading!');
    timeoutInLayout = false;
    const beforeTimeout = documents.length;
    await click('billing');
    await visible('billing');
    assert.deepEqual(documents.slice(beforeTimeout), ['billing']);
    assert.equal(await page.locator('nav p').textContent(), 'Hi Ada!');

    // Extra code after the exact runtime must execute on a full load. A
    // lookalike on the current Page must also disable interception entirely.
    const lookalike = runtimeTag.replace('</script>', 'window.__billingBooted=true;</script>');
    extraHead = '';
    for (const initial of [true, false]) {
        extraBodyScript = initial ? lookalike : '';
        await page.goto('http://localhost/page/home');
        const visitsBefore = visits.length;
        const docsBefore = documents.length;
        extraBodyScript = lookalike;
        await click('billing');
        await visible('billing');
        await page.waitForLoadState('load');
        assert.deepEqual(visits.slice(visitsBefore), initial ? [] : ['billing']);
        assert.deepEqual(documents.slice(docsBefore), ['billing']);
        assert.equal(await page.evaluate(() => window.__billingBooted), true);
    }
    extraBodyScript = '';

    // A third-party head injection should fail closed once, then use native
    // visits instead of rendering and discarding every Page twice.
    extraHead = '<script data-proa-once>document.head.append(document.createElement("style"))</script>';
    await page.goto('http://localhost/page/home');
    const start = visits.length;
    await click('billing');
    await visible('billing');
    await click('settings');
    await visible('settings');
    assert.deepEqual(visits.slice(start), ['billing']);
    assert.deepEqual(documents.slice(-3), ['home', 'billing', 'settings']);
    await publicLayout(page);
    await outletLayout(page);
});
