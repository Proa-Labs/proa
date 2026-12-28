// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

// This framework module uses browser APIs outside the RSJS application DSL:
// Navigation interception, inert document parsing and DOM ranges. Links
// remain ordinary anchors when the browser or either Page lacks support.
const bootstrap = 'script[type="module"][data-proa-navigation]';
const metadata = 'title, meta[name]:not([name="viewport"], [data-proa-once]), meta[property], ' +
  'link[rel="canonical"], link[rel="alternate"], link[rel="prev"], link[rel="next"], ' +
  'script[type="application/ld+json"]';
const selection = ['aria-current', 'data-active'];
const nativeLink = '[data-proa-reload], [download], [rel~="external"], [rel~="noreferrer"], [referrerpolicy], [ping], [attributionsrc]';
const asset = /\.(?:md|xml|json|txt|pdf|css|m?js|png|jpe?g|svg|webp|zip)$/i;
const runtime = () => globalThis[Symbol.for('rsjs.page-runtime')];
// streamRuntimeTag is supplied by the server from proa_stream.
const streamSwapPattern = /^(?:\$proa\(\d+\)|\$proaBatch\(\[\d+(?:,\d+)*\]\));$/;
const streamTimeoutPattern = /^proa:timeout:\d+$/;
const base = new URL('../', import.meta.url).pathname.replace(/\/$/, '');
const loads = new Map();
const targets = new Map();
const pageLinks = new WeakMap();
const publicLinks = new WeakMap();
let runtimeUrl;

function isStreamScript(script, boot) {
  if (script.hasAttribute('src') || script.hasAttribute('type')) return false;
  if (!(boot.compareDocumentPosition(script) & Node.DOCUMENT_POSITION_FOLLOWING)) return false;
  const text = script.textContent || '';
  return streamSwapPattern.test(text) || `<script>${text}</script>` === streamRuntimeTag;
}

function between(doc, start, end) {
  const range = doc.createRange();
  range.selectNodeContents(doc.body);
  if (start) range.setStartAfter(start);
  if (end) range.setEndBefore(end);
  return range;
}

// Compare server snapshots, never the live DOM after a visitor has opened
// menus, filled inputs or hydrated an island. Clone just the parts outside
// the child outlet. Nested layouts and the Page itself are not in this copy.
function signature(range, initial) {
  const fragment = range.cloneContents();
  // The first response has linked RSJS assets at the end of <body>.
  // Subsequent responses carry them separately. Keep the rest of a
  // custom document (including a footer after its child) in the check.
  const boot = fragment.querySelector(bootstrap);
  if (boot) {
    for (const node of fragment.querySelectorAll('link[rel="modulepreload"], script[type="module"][src], script#__proa')) {
      if (!node.closest('[data-proa-once]') && (boot.compareDocumentPosition(node) & Node.DOCUMENT_POSITION_FOLLOWING)) node.remove();
    }
    if (initial) {
      for (const script of fragment.querySelectorAll('script:not([src], [type])')) {
        if (!script.closest('[data-proa-once]') && isStreamScript(script, boot)) script.remove();
      }
      const comments = document.createTreeWalker(fragment, NodeFilter.SHOW_COMMENT);
      const timeouts = [];
      for (let node; (node = comments.nextNode());) {
        if (streamTimeoutPattern.test(node.data) &&
            (boot.compareDocumentPosition(node) & Node.DOCUMENT_POSITION_FOLLOWING)) timeouts.push(node);
      }
      for (const node of timeouts) node.remove();
    }
    // A CDN can append a module and a newline to full HTML only. Ignore
    // HTML whitespace left after the bootstrap at the very end of the
    // body. A footer, nonbreaking space or other content still counts.
    let tail = fragment.lastChild;
    while (tail?.nodeType === Node.TEXT_NODE && !/[^\t\n\f\r ]/.test(tail.data)) {
      tail = tail.previousSibling;
    }
    if (tail === boot) {
      while (boot.nextSibling) boot.nextSibling.remove();
    }
  }
  for (const item of fragment.querySelectorAll('[data-proa-static], noscript')) item.replaceChildren();
  for (const link of fragment.querySelectorAll('a[href]')) {
    for (const name of selection) link.removeAttribute(name);
  }
  for (const script of fragment.querySelectorAll('[nonce]')) script.removeAttribute('nonce');
  // isEqualNode ignores a template's separate DocumentFragment. Compare its
  // serialized contents (including nested templates) on the clone only.
  for (const item of fragment.querySelectorAll('template')) item.append(item.innerHTML);
  // A Suspense swap can leave adjacent text nodes ("Hi ", "Ada", "!").
  // The same HTML parsed in one pass has a single node. Only join the copy.
  fragment.normalize();
  return fragment;
}

function snapshot(doc) {
  const boot = doc.querySelector(bootstrap);
  if (!boot || boot.src !== import.meta.url || !doc.body.contains(boot) ||
      doc.querySelectorAll(bootstrap).length !== 1 || doc.querySelector('base, #rsjs-query-seed-table, #rsjs-shared-state-seed-table')) return null;

  const initial = doc === document;
  // A script that binds once on DOMContentLoaded would leave replacement
  // content inert. Only the explicitly shared scripts and linked RSJS
  // modules can outlive their original document. A full response can also
  // carry completed Proa swaps. Never accept them in a destination.
  for (const script of doc.scripts) {
    if (script === boot || script.matches('[type="application/json"], [type="application/ld+json"]') ||
        script.closest('[data-proa-once], noscript') || (initial && isStreamScript(script, boot))) continue;
    if (!initial || script.type !== 'module' || !script.src ||
        !(boot.compareDocumentPosition(script) & Node.DOCUMENT_POSITION_FOLLOWING)) return null;
    // An unmarked application module after a custom document's outlet
    // cannot be mistaken for the first script of the linked runtime.
    if (!runtimeUrl && !new URL(script.src).pathname.endsWith('/' + (boot.dataset.proaRuntime || 'rsjs-runtime.js'))) return null;
    runtimeUrl ??= script.src;
    loads.set(script.src, Promise.resolve());
  }

  // Each layout owns one child. Require a single properly nested chain,
  // including when a table parser or customer script moved the markers.
  const frames = [];
  // A link belongs to the layout open at its position. Checking two
  // DOM Ranges per link and frame can walk every preceding sibling for
  // every link. Collect them in document order during the marker scan.
  const groups = [];
  const walker = doc.createTreeWalker(doc.body, NodeFilter.SHOW_ELEMENT | NodeFilter.SHOW_COMMENT);
  let closed = 0;
  for (let node; (node = walker.nextNode());) {
    if (node.nodeType === Node.ELEMENT_NODE) {
      if (node.localName === 'a' && node.hasAttribute('href') && !node.closest('[data-proa-static]')) {
        (groups[frames.length - closed] ??= []).push(node);
      }
      continue;
    }
    if (node.data.startsWith('proa:outlet:')) {
      if (closed || !/^proa:outlet:\d+$/.test(node.data)) return null;
      frames.push({ start: node });
      // A link enclosing an outlet also intersects the nested layout.
      // Its start precedes every other anchor in that child.
      const ancestors = [];
      for (let a = node.parentElement?.closest('a[href]'); a; a = a.parentElement?.closest('a[href]')) {
        if (!a.closest('[data-proa-static]')) ancestors.push(a);
      }
      if (ancestors.length) groups[frames.length] = ancestors.reverse();
    } else if (node.data === '/proa:outlet') {
      const frame = frames[frames.length - ++closed];
      if (!frame || frame.start.parentNode !== node.parentNode) return null;
      frame.end = node;
    }
  }
  if (!closed || closed !== frames.length ||
      !(frames[0].end.compareDocumentPosition(boot) & Node.DOCUMENT_POSITION_FOLLOWING)) return null;

  for (const [index, frame] of frames.entries()) {
    const parent = frames[index - 1];
    const before = between(doc, parent?.start, frame.start);
    const after = between(doc, frame.end, parent?.end);
    frame.before = signature(before, initial);
    frame.after = signature(after, initial);
    frame.links = groups[index] ?? [];
  }
  // Keep styles, fonts and executable head scripts only when the document
  // still requires the same ones. A different document gets a real visit.
  const head = Array.from(doc.head.children).filter(element => !element.matches(metadata))
    .map(element => {
      const copy = element.cloneNode(true);
      copy.removeAttribute('nonce');
      if (copy.localName === 'noscript') copy.replaceChildren();
      return copy.outerHTML;
    });
  const root = doc.documentElement.cloneNode(false);
  // An early script may have applied a client preference before this
  // module ran. Exclude only explicitly client-owned classes.
  if (root.dataset.proaLocalClass) {
    for (const token of root.dataset.proaLocalClass.match(/\S+/g) ?? []) root.classList.remove(token);
    if (!root.className) root.removeAttribute('class');
  }
  const documentKey = JSON.stringify([root.outerHTML, doc.head.cloneNode(false).outerHTML,
    doc.body.cloneNode(false).outerHTML, head]);
  const key = boot.dataset.proaNavigation + '.' + frames[0].start.data.slice('proa:outlet:'.length);
  // Index only the original links in a server-declared set. A client edit
  // of an href or a new descendant must still take the ordinary path check.
  let revision;
  for (const group of doc.body.querySelectorAll('[data-proa-pages]')) {
    const version = group.dataset.proaPages;
    if (!version) continue;
    if (revision && revision !== version) return null;
    revision = version;
    for (const link of group.querySelectorAll('a[href]')) {
      if (link instanceof HTMLAnchorElement && inRouter(link) && !link.closest(nativeLink)) {
        pageLinks.set(link, link.href);
        if (group.hasAttribute('data-proa-prefetch') && /^[\w.-]{1,128}$/.test(version)) {
          publicLinks.set(link, version);
        }
      }
    }
  }
  return { frames, documentKey, key, headCount: head.length, revision };
}

// A tag manager or extension may insert a script or style before this
// module runs. A fresh document must still be used on the first mismatch.
// If it reappears there too, avoid fetching every Page twice. Remember
// only the registration and count, never any URLs, head text or user data.
const headHint = 'proa:head:' + import.meta.url;
function extraHeadNodes(current, next) {
  const shape = current.key + ':' + current.headCount;
  try {
    if (next) {
      if (next.key === current.key && current.headCount > next.headCount) {
        sessionStorage.setItem(headHint, shape);
      }
    } else {
      const prior = sessionStorage.getItem(headHint);
      if (prior === shape) return true;
      if (prior) sessionStorage.removeItem(headHint);
    }
  } catch { /* Storage is optional. The full comparison still runs. */ }
  return false;
}

function commonDepth(current, next) {
  if (!next || (current.revision && next.revision && current.revision !== next.revision)) return 0;
  if (next.documentKey !== current.documentKey) {
    extraHeadNodes(current, next);
    return 0;
  }
  let depth = 0;
  for (const frame of current.frames) {
    const other = next.frames[depth];
    if (!other || frame.start.data !== other.start.data || !frame.start.isConnected ||
        frame.start.parentNode !== frame.end.parentNode || frame.links.length !== other.links.length ||
        !frame.before.isEqualNode(other.before) || !frame.after.isEqualNode(other.after)) break;
    depth++;
  }
  return depth;
}

// The only executable assets accepted here come from the framework's
// separate linked RSJS plan. Never evaluate scripts found in Page markup.
// A seed table or an inline deferred loader needs a fresh page generation.
function modulePlan(assets) {
  if (typeof assets !== 'string') return null;
  const plan = new DOMParser().parseFromString(assets, 'text/html');
  const modules = [];
  for (const tag of plan.querySelectorAll('script')) {
    if (tag.id === '__proa' && tag.type === 'application/json') {
      const config = document.getElementById('__proa');
      if (config && config.textContent !== tag.textContent) return null;
      modules.push(tag);
    } else if (tag.type === 'module' && tag.hasAttribute('src') && !tag.textContent) {
      const url = new URL(tag.src);
      if (url.origin !== location.origin && !tag.integrity) return null;
      modules.push(tag);
    } else {
      return null;
    }
  }
  const incoming = modules.find(tag => tag.type === 'module');
  if (runtimeUrl && incoming && runtimeUrl !== incoming.src) return null;
  return modules;
}

async function installModules(modules, nonce) {
  const pending = [];
  for (const tag of modules) {
    if (tag.id === '__proa') {
      if (!document.getElementById('__proa')) document.body.append(tag);
      continue;
    }
    runtimeUrl ??= tag.src;
    if (!loads.has(tag.src)) loads.set(tag.src, new Promise((resolve, reject) => {
      const script = document.createElement('script');
      script.type = 'module';
      script.async = false;
      script.src = tag.src;
      if (nonce) script.nonce = nonce;
      if (tag.integrity) script.integrity = tag.integrity;
      if (tag.crossOrigin != null) script.crossOrigin = tag.crossOrigin;
      script.onload = resolve;
      script.onerror = () => {
        loads.delete(tag.src);
        script.remove();
        reject(new Error('Unable to load an island module'));
      };
      document.body.append(script);
    }));
    pending.push(loads.get(tag.src));
  }
  await Promise.all(pending);
  // Already imported ESM runs only once. Replay registered initializers for
  // new roots. RSJS skips the still-tracked islands in retained layouts.
  runtime()?.installPage();
}

// A link can leave this router without leaving the origin. Ask Proa's
// match endpoint about the path alone, never GET a possibly unrelated
// destination to discover its type. Remember the answer for repeat visits.
function rememberTarget(pathname, result) {
  if (!targets.has(pathname) && targets.size >= 256) targets.delete(targets.keys().next().value);
  targets.set(pathname, result);
}

function canVisit(url, link = url) {
  if (pageLinks.get(link) === url.href) return true;
  const { pathname } = url;
  if (!targets.has(pathname)) {
    const check = fetch(new URL('visit', import.meta.url), {
      method: 'HEAD', cache: 'no-store', mode: 'same-origin', redirect: 'manual',
      headers: { 'X-Proa-Path': pathname.slice(base.length) || '/' },
    }).then(response => {
      return response.status === 204 ? response.headers.get('X-Proa-Navigation') === '1' : null;
    }, () => undefined);
    rememberTarget(pathname, check);
    // Only a definitive answer belongs in the cache. A later attempt may
    // succeed after Stop, a network interruption or a transient error.
    check.then(result => {
      if (result == null && targets.get(pathname) === check) targets.delete(pathname);
    });
  }
  return targets.get(pathname);
}

// A fast visit should never flash a busy indicator. Release it on Stop
// even when the route probe is still running for another consumer.
async function loadWithFeedback(url, signal, current, link) {
  if (signal.aborted) return;
  if (!link || link.hasAttribute('data-proa-pending')) return loadPage(url, signal, current, link);
  let marked = false;
  const timer = setTimeout(() => {
    if (link.isConnected && link.href === url.href && !link.hasAttribute('data-proa-pending')) {
      link.setAttribute('data-proa-pending', '');
      marked = true;
    }
  }, 120);
  const clear = () => {
    clearTimeout(timer);
    if (marked) link.removeAttribute('data-proa-pending');
    marked = false;
  };
  signal.addEventListener('abort', clear, { once: true });
  try {
    return await loadPage(url, signal, current, link);
  } finally {
    signal.removeEventListener('abort', clear);
    clear();
  }
}

// Store response text, never a live node, browser history entry or island.
// This module belongs to just one document and one asset generation.
const recent = new Map();
const maxResponse = 512 * 1024;
const interruptedRead = Symbol();
let intent, expiry, activeRead, generation = 0;

function cancelIntent() {
  clearTimeout(expiry);
  intent?.controller.abort();
  intent = undefined;
}

function invalidate() {
  generation++;
  activeRead?.abort();
  recent.clear();
  cancelIntent();
}

function fresh(entry) {
  const age = Date.now() - entry.time;
  return entry.generation === generation && age >= 0 && age < 15000 && performance.now() - entry.start < 15000;
}

function headersFor(current) {
  const headers = { 'X-Proa-Client': 'layout', 'X-Proa-Layout': current.key, Accept: 'text/html' };
  const keys = new Set();
  for (const node of document.querySelectorAll('[data-proa-static]')) {
    const key = node.dataset.proaStatic;
    if (/^[\w./-]{1,128}$/.test(key)) keys.add(key);
    if (keys.size === 16) break;
  }
  if (keys.size) headers['X-Proa-Static'] = [...keys].join(',');
  return headers;
}

function cacheKey(current, url, link, headers) {
  if (!current.revision || (link && (publicLinks.get(link) !== current.revision ||
      pageLinks.get(link) !== url.href || !link.isConnected || link.closest(nativeLink)))) return;
  return JSON.stringify([url.href.split('#', 1)[0], current.revision, current.key, headers['X-Proa-Static'],
    current.frames.map(frame => frame.start.data), document.documentElement.lang, runtimeUrl]);
}

// The first line describes a byte-for-byte reconstruction. Never treat a
// layout identifier as permission to inject a fragment into the live DOM.
function frameFor(line, prior) {
  const { key, prefix, layout, bytes, assets } = JSON.parse(line);
  if (typeof key !== 'string' || !/^v1\.[0-9a-f]{64}$/.test(key) ||
      typeof prefix !== 'string' || typeof assets !== 'string' || !Number.isSafeInteger(bytes) || bytes < 0) return;
  let shell = prior;
  if (layout !== undefined) {
    if (!Array.isArray(layout) || layout.length !== 2 || layout.some(value => typeof value !== 'string')) return;
    const [before, after] = layout;
    const size = new TextEncoder().encode(before + after).length;
    if (size > 64 * 1024) return;
    shell = { key, before, after, size };
  }
  if (shell?.key === key) return { prefix, assets, shell, bytes };
}

// Optional public reads always omit credentials. Recheck the final policy
// visible to fetch as well as the server grant. A different policy or an
// oversized response needs an ordinary request on activation (false).
async function readPage(url, headers, signal, entry, prior) {
  const response = await fetch(url, {
    headers, credentials: entry ? 'omit' : 'same-origin',
    cache: 'no-store', mode: 'same-origin', redirect: 'manual', signal,
  }).catch(() => undefined);
  if (!response) return;
  const h = response.headers;
  const type = h.get('content-type')?.split(';')[0].trim().toLowerCase();
  const framed = entry && type === 'application/vnd.proa.outlet.v1';
  if (response.status !== 200 || h.get('X-Proa-Navigation') !== '1' ||
      (!framed && type !== 'application/json') ||
      h.has('content-disposition')) {
    response.body?.cancel().catch(() => {});
    return null;
  }
  if (!entry) return response.text();
  const vary = h.get('vary')?.toLowerCase().split(',').map(name => name.trim());
  if (h.get('X-Proa-Cache') !== headers['X-Proa-Cache'] || h.get('cache-control') !== 'private, max-age=15' ||
      !vary?.includes('x-proa-cache') || (framed && !vary.includes('x-proa-outlet')) ||
      vary.some(field => !/^(accept|accept-encoding|x-proa-(client|layout|static|cache|outlet))$/.test(field)) ||
      h.has('pragma') || h.has('clear-site-data') || h.has('content-security-policy') ||
      (h.has('age') && h.get('age') !== '0') || !response.body ||
      (entry.controller && Number(h.get('content-length')) > maxResponse)) {
    response.body?.cancel().catch(() => {});
    return false;
  }
  // Count decoded bytes too. Content-Length may be absent or compressed.
  const reader = response.body.getReader();
  const decoder = new TextDecoder('utf-8', { fatal: true, ignoreBOM: true });
  let text = '', remaining;
  const discard = () => {
    reader.cancel().catch(() => {});
    return false;
  };
  try {
    for (;;) {
      const part = await reader.read().catch(() => null);
      if (!part) return interruptedRead;
      if (part.done) return framed && remaining !== 0 ? false : text + decoder.decode();
      let value = part.value;
      if (framed && !entry.frame) {
        const split = value.indexOf(10);
        if (entry.bytes + (split < 0 ? value.length : split) > 128 * 1024) return discard();
        if (split >= 0) {
          const frame = frameFor(text + decoder.decode(value.subarray(0, split)), prior);
          if (!frame) return discard();
          entry.frame = frame;
          // Account for the layout even when this transfer omitted it.
          if (frame.shell === prior) entry.bytes += prior.size;
          remaining = frame.bytes;
          text = '';
          entry.bytes += split + 1;
          value = value.subarray(split + 1);
        }
      }
      entry.bytes += value.length;
      if (entry.controller && entry.bytes > maxResponse) return discard();
      if (entry.frame && (remaining -= value.length) < 0) return discard();
      text += decoder.decode(value, { stream: true });
    }
  } catch (error) {
    if (!signal.aborted) return discard();
    throw error;
  }
}

function startRead(key, url, headers, current) {
  const entry = { key, generation, time: Date.now(), start: performance.now(), bytes: 0, controller: new AbortController() };
  headers['X-Proa-Cache'] = current.revision;
  // Only offer a layout from a completed visit. Even after the article
  // expires we can send its fingerprint: the server verifies every byte
  // against a fresh render before omitting those two strings.
  let prior;
  for (const item of recent.values()) {
    if (item.frame) prior = item.frame.shell;
  }
  headers['X-Proa-Outlet'] = prior?.key ?? 'v1';
  entry.result = readPage(url, headers, entry.controller.signal, entry, prior).catch(() => undefined);
  return entry;
}

function preparePublic(current, link) {
  const network = navigator.connection;
  if (!publicLinks.has(link) || document.hidden || network?.saveData || network?.effectiveType?.endsWith('2g') ||
      path(link) === path(location)) return;
  const headers = headersFor(current);
  const key = cacheKey(current, link, link, headers);
  if (!key || (recent.has(key) && fresh(recent.get(key))) || (intent?.key === key && fresh(intent))) return;
  cancelIntent();
  intent = startRead(key, new URL(link.href), headers, current);
  expiry = setTimeout(cancelIntent, 15000);
}

function keep(entry) {
  recent.delete(entry.key);
  recent.set(entry.key, entry);
  let size = 0;
  for (const item of recent.values()) size += item.bytes;
  while (recent.size > 8 || size > 2 * 1024 * 1024) {
    const first = recent.values().next().value;
    size -= first.bytes;
    recent.delete(first.key);
  }
}

async function loadPage(url, signal, current, link) {
  const supported = await canVisit(url, link);
  if (supported === undefined || signal.aborted) return;
  if (!supported) return null;
  const headers = headersFor(current);
  const key = cacheKey(current, url, link, headers);
  let entry = recent.get(key);
  // Expiry rules out the article. Leave its layout available for
  // startRead to revalidate until keep replaces or evicts this entry.
  if (entry && !fresh(entry)) entry = undefined;
  // Only an original, explicitly marked link may initiate an anonymous
  // request. Traversal may consume a previously validated response.
  const promote = key && link && !entry && intent?.key === key && fresh(intent);
  if (key && link && !entry) {
    if (promote) {
      entry = intent;
      intent = undefined;
    } else {
      entry = startRead(key, url, headers, current);
    }
  }
  cancelIntent();
  let text;
  if (entry) {
    // Promotion gives the click ownership. The size and age limits cap
    // speculation and reuse, never force a slow active download to restart.
    const controller = entry.controller;
    const stop = () => controller.abort();
    if (controller) {
      delete entry.controller;
      activeRead = controller;
      signal.addEventListener('abort', stop, { once: true });
    }
    text = await entry.result;
    if (activeRead === controller) activeRead = undefined;
    if (controller) signal.removeEventListener('abort', stop);
    if (signal.aborted) return;
    if (text === false || entry.bytes > maxResponse) publicLinks.delete(link);
    if (entry.generation !== generation || text === false || text === interruptedRead ||
        (promote && text === undefined)) entry = undefined;
  }
  if (!entry) {
    delete headers['X-Proa-Cache'];
    delete headers['X-Proa-Outlet'];
    text = await readPage(url, headers, signal);
  }
  if (signal.aborted) return;
  if (text == null) return text;
  const frame = entry?.frame;
  const { html, assets } = frame ? {
    html: frame.prefix + frame.shell.before + text + frame.shell.after,
    assets: frame.assets,
  } : JSON.parse(text);
  if (typeof html !== 'string') return null;
  const doc = new DOMParser().parseFromString(html, 'text/html');
  const next = snapshot(doc);
  const depth = commonDepth(current, next);
  if (!depth || (entry && next.revision !== current.revision)) return null;
  const modules = modulePlan(assets);
  if (!modules) return null;
  const { start, end } = next.frames[depth - 1];
  const outlet = between(doc, start, end);
  for (const node of doc.body.querySelectorAll(
    'script:not([type="application/json"]), style[nonce], link[nonce], template[shadowrootmode], [data-proa-static]:empty',
  )) {
    if (outlet.intersectsNode(node)) return null;
  }
  return { doc, next, depth, outlet, modules, entry };
}

// The browser restores the viewport. An app may instead scroll the pane
// that contains the outlet. Do not touch adjacent panes such as a sidebar.
function outletParents(current) {
  const parents = [];
  let node = current.frames.at(-1).start.parentElement;
  while (node && node !== document.scrollingElement) {
    parents.push(node);
    node = node.parentElement;
  }
  return parents;
}

function applyPage(current, page, source, url, offsets) {
  const { doc, next, depth, outlet } = page;
  const fragment = outlet.extractContents();
  // DOMParser parses with scripts disabled. Its noscript descendants
  // would otherwise turn into live elements when moved into the Page.
  fragment.querySelectorAll('noscript').forEach(node => node.remove());
  const { start, end } = current.frames[depth - 1];
  const target = fragment.querySelector('[autofocus]') ??
    fragment.querySelector('h1, main, [role="main"]') ?? start.parentElement;
  const bridge = runtime();
  if (bridge) {
    for (let node = start.nextSibling; node !== end; node = node.nextSibling) {
      if (node.nodeType === Node.ELEMENT_NODE) bridge.disposeSubtree(node);
    }
  }
  between(document, start, end).deleteContents();
  end.before(fragment);
  current.frames.splice(depth, Infinity, ...next.frames.slice(depth));
  if (current.revision !== next.revision) invalidate();
  current.revision = next.revision;
  rememberTarget(url.pathname, true);
  for (let i = 0; i < depth; i++) {
    current.frames[i].links.forEach((link, j) => {
      const incoming = next.frames[i].links[j];
      for (const name of selection) {
        const value = incoming.getAttribute(name);
        if (link.getAttribute(name) === value) continue;
        if (value === null) link.removeAttribute(name);
        else link.setAttribute(name, value);
      }
    });
  }
  document.head.querySelectorAll(metadata).forEach(node => node.remove());
  document.head.append(...doc.head.querySelectorAll(metadata));
  outletParents(current).forEach((node, index) => {
    const [left, top] = offsets?.[index] ?? [0, 0];
    if (node.scrollTop !== top || node.scrollLeft !== left) node.scrollTo({ left, top, behavior: 'instant' });
  });
  if (target !== document.body) {
    const temporary = !target.hasAttribute('tabindex') && target.tabIndex < 0;
    if (temporary) target.tabIndex = -1;
    target.focus({ preventScroll: true });
    if (temporary) target.addEventListener('blur', () => target.removeAttribute('tabindex'), { once: true });
  }
  document.dispatchEvent(new CustomEvent('proa:render', { detail: { source, url } }));
}

function path(url) {
  return url.pathname + url.search;
}

function inRouter(url) {
  return url.origin === location.origin && !url.username && !url.password &&
    (!base || url.pathname === base || url.pathname.startsWith(base + '/'));
}

// A short Page cannot scroll to the saved position of a longer one. Carry
// the offset over a fallback reload without resizing the visible document
// or replacing application-owned history.state.
const reloadScroll = 'proa:reload-scroll';
function restoreAfterReload() {
  try {
    const pending = sessionStorage.getItem(reloadScroll);
    if (!pending) return;
    sessionStorage.removeItem(reloadScroll);
    const [key, left, top] = JSON.parse(pending);
    if (performance.getEntriesByType('navigation')[0]?.type !== 'reload' ||
        navigation.currentEntry?.key !== key) return;
    // A reader may have moved while images were still loading.
    const controller = new AbortController();
    const { signal } = controller;
    const cancel = () => controller.abort();
    for (const type of ['keydown', 'wheel', 'touchstart', 'pointerdown']) {
      window.addEventListener(type, cancel, { passive: true, capture: true, signal });
    }
    // Chromium finishes its own scroll restoration after pageshow.
    window.addEventListener('pageshow', () => requestAnimationFrame(() => {
      if (!signal.aborted && navigation.currentEntry?.key === key && history.scrollRestoration === 'auto') {
        window.scrollTo({ left, top, behavior: 'instant' });
      }
      cancel();
    }), { once: true, signal });
  } catch { /* The browser's restoration still works without storage. */ }
}

function startNavigation(boot, current) {
  restoreAfterReload();
  // Entries created by an island's pushState/replaceState belong to the
  // same rendered Page. Traversing between them must only fire popstate.
  // WebKit can return a new JS wrapper for a history entry after GC.
  // Use its stable id and release the saved state when the browser does.
  const pages = new Map();
  const retry = Symbol();
  let active = Symbol();
  let rendered = location.pathname;
  let displayed, owner;
  let pending;
  let native;
  let visit = 0;
  function remember() {
    displayed = path(location);
    owner = navigation.currentEntry;
    if (owner) {
      const id = owner.id;
      if (!pages.has(id)) owner.addEventListener('dispose', () => pages.delete(id), { once: true });
      // The displayed entry has live offsets. Forget any older snapshot.
      pages.set(id, { page: active });
    }
  }
  remember();
  rememberTarget(location.pathname, true);
  document.addEventListener('proa:invalidate', invalidate);
  document.addEventListener('submit', invalidate, true);
  window.addEventListener('pagehide', invalidate);
  window.cookieStore?.addEventListener('change', invalidate);
  document.addEventListener('visibilitychange', () => {
    if (document.hidden) invalidate();
  });
  // Overlap path checks with gestures. Only a separately opted-in link
  // may start fetching a public Page before the click.
  let dwell;
  function prepare(event) {
    const link = event.target.closest?.('a[href]');
    if (!(link instanceof HTMLAnchorElement) || event.defaultPrevented ||
        (event.type === 'pointerdown' && event.button !== 0) || event.ctrlKey ||
        event.metaKey || event.altKey || event.shiftKey ||
        (link.target && link.target.toLowerCase() !== '_self') ||
        link.closest(nativeLink) || !inRouter(link) || asset.test(link.pathname)) return;
    const pointer = event.type === 'pointerover';
    if (pointer && (event.pointerType === 'touch' || (event.relatedTarget instanceof Node && link.contains(event.relatedTarget)))) return;
    clearTimeout(dwell);
    if (!pointer) canVisit(link);
    if (event.type === 'pointerdown') {
      if (!pending) preparePublic(current, link);
    } else if (pointer || publicLinks.has(link)) {
      // Tabbing through a menu should not request every article.
      dwell = setTimeout(() => {
        if (link.isConnected && link.matches(pointer ? ':hover' : ':focus-visible') && inRouter(link) &&
            (!link.target || link.target.toLowerCase() === '_self') &&
            !link.closest(nativeLink) && !asset.test(link.pathname)) {
          canVisit(link);
          if (!pending) preparePublic(current, link);
        }
      }, 80);
    }
  }
  document.addEventListener('pointerover', prepare);
  document.addEventListener('pointerdown', prepare);
  document.addEventListener('pointercancel', cancelIntent);
  document.addEventListener('focusin', prepare);
  navigation.addEventListener('currententrychange', () => {
    if (!pending) remember();
  });
  // A download or form can leave the document in place (for example,
  // after a 204). Restore the displayed URL before the default action:
  // changing history during the native visit itself can cancel the download.
  function beforeNative(event) {
    if (!pending || event.defaultPrevented || path(location) === displayed) return;
    let target;
    if (event.type === 'click') {
      const link = event.target.closest?.('a[href]');
      if (!link || event.metaKey || event.ctrlKey || event.shiftKey || event.altKey ||
          !(link.closest(nativeLink) || asset.test(link.pathname) || link.origin !== location.origin)) return;
      target = link.getAttribute('target');
    } else {
      const method = event.submitter?.getAttribute('formmethod') ?? event.target.getAttribute('method');
      if (method?.toLowerCase() === 'dialog') return;
      target = event.submitter?.getAttribute('formtarget') ?? event.target.getAttribute('target');
    }
    if (target && target !== window.name && target.toLowerCase() !== '_self' &&
        (window !== window.top || !['_top', '_parent'].includes(target.toLowerCase()))) return;
    pending = undefined;
    history.replaceState(history.state, '', displayed);
  }
  window.addEventListener('click', beforeNative);
  window.addEventListener('submit', beforeNative);
  // A full visit can freeze this document mid-fetch. Never restore a
  // different article under the URL selected just before the freeze.
  window.addEventListener('pageshow', event => {
    if (event.persisted && (location.pathname !== rendered || path(location) !== displayed)) location.reload();
  });
  navigation.addEventListener('navigate', event => {
    const id = ++visit;
    const traversal = event.navigationType === 'traverse';
    const previousVisit = pending;
    const interrupted = previousVisit && path(location) !== displayed;
    pending = undefined;
    const url = new URL(event.destination.url);
    const bypass = native === url.href;
    native = undefined;
    if (bypass) return;
    if (!traversal && event.destination.sameDocument) {
      // Some browsers commit the URL before the fetch finishes. A hash or
      // history change can abort that fetch under the newly committed URL.
      if (interrupted) queueMicrotask(() => {
        if (id === visit) location.reload();
      });
      // A debounced filter can call replaceState while the URL is still
      // the outgoing Page's. That aborts precommit, losing the link click.
      else if (previousVisit?.navigationType === 'push' && event.navigationType === 'replace' &&
               !event.userInitiated && !event.sourceElement && !event.hashChange) {
        queueMicrotask(() => {
          if (id === visit) navigation.navigate(previousVisit.destination.url, { info: retry }).finished.catch(() => {});
        });
      }
      return;
    }
    if (!event.canIntercept || event.defaultPrevented || event.formData || event.downloadRequest != null) return;
    const source = event.sourceElement?.closest('a[href]');
    // Keep scripted location changes native. For instance, an application
    // can deliberately leave the current document after a sign-in.
    if (!traversal && !source && event.info !== retry) return;
    if (source?.closest(nativeLink)) return;
    const follow = event.navigationType === 'push' || (event.navigationType === 'replace' && source);
    if (traversal ? !event.destination.sameDocument : !follow) return;
    if (!inRouter(url)) return;
    const destination = traversal ? navigation.entries()[event.destination.index] : undefined;
    const saved = pages.get(destination?.id);
    const targetPage = saved?.page;
    if (traversal && (targetPage === active || path(url) === displayed)) return;
    if (!traversal && asset.test(url.pathname)) return;

    // A second Back may start after the URL changed but before the first
    // page arrived. Remember the entry that owns the actual on-screen DOM.
    pending = event;
    const previous = owner?.url ?? displayed;
    let request;
    const load = () => request ??= loadWithFeedback(url, event.signal, current, source).catch(() => null);
    event.intercept({
      focusReset: 'manual',
      // Browsers without precommit start the same request in the handler.
      // Start an incompatible visit before committing its history entry.
      // A native download or 204 must leave Back and Forward untouched.
      precommitHandler: event.cancelable ? async () => {
        // Stop can abort precommit without ever entering handler(). Allow
        // a synchronous replacement to claim the visit, then forget it.
        event.signal.addEventListener('abort', () => queueMicrotask(() => {
          if (pending === event && path(location) === displayed) pending = undefined;
        }), { once: true });
        const page = await load();
        if (!page && !traversal && id === visit && !event.signal.aborted) {
          native = url.href;
          if (event.navigationType === 'replace') location.replace(url.href);
          else location.assign(url.href);
        }
      } : undefined,
      async handler() {
        let page = await load();
        if (id !== visit) return;
        if (page && !event.signal.aborted && !document.dispatchEvent(new CustomEvent('proa:before-render', {
          cancelable: true, detail: { source, url, document: page.doc },
        }))) page = null;
        if (page?.entry && page.entry.generation !== generation) page = null;
        // Firefox can report an abort just before dispatching the navigate
        // event that superseded it. Give that event a chance to take over.
        if ((traversal && !page) || event.signal.aborted) await new Promise(resolve => setTimeout(resolve, 0));
        if (id !== visit) return;
        pending = undefined;
        // Stop can cancel just the fetch in Firefox. Go back to the visible
        // entry without rewriting the history entry the user tried to reach.
        if (traversal && owner?.index >= 0 && (event.signal.aborted || page === undefined)) {
          event.scroll();
          // Flush deferred restoration before traverseTo saves the offset.
          void window.scrollY;
          navigation.traverseTo(owner.key).finished.catch(() => {});
          return;
        }
        if (!traversal && event.signal.aborted) {
          history.replaceState(history.state, '', previous);
          return;
        }
        if (!page || event.signal.aborted) {
          if (traversal) {
            event.scroll();
            // Some browsers reset the viewport before the reload starts.
            // Save the destination offset on its entry, not the outgoing one.
            const viewport = saved?.viewport;
            if (viewport && history.scrollRestoration === 'auto') {
              window.scrollTo(viewport);
              if (window.scrollY !== viewport.top || window.scrollX !== viewport.left) {
                try {
                  sessionStorage.setItem(reloadScroll, JSON.stringify([destination.key, viewport.left, viewport.top]));
                } catch { /* The old document may only fit part of the offset. */ }
              }
            }
            // Back has already selected the destination entry. Rewriting
            // its URL loses that entry if a beforeunload prompt is declined.
            const previousOwner = owner;
            const { committed, finished } = navigation.reload();
            finished.catch(() => {});
            const reloadVisit = visit;
            committed.catch(() => setTimeout(() => {
              if (visit === reloadVisit && owner === previousOwner && owner?.index >= 0 &&
                  navigation.currentEntry?.id === destination?.id) {
                navigation.traverseTo(owner.key).finished.catch(() => {});
              }
            }, 0));
            return;
          }
          // Even a #fragment must start a real document visit on fallback.
          history.replaceState(history.state, '', previous);
          location.replace(event.destination.url);
          return;
        }
        const incoming = targetPage ?? Symbol();
        try {
          const outgoing = pages.get(owner?.id);
          if (outgoing) {
            outgoing.viewport = { left: window.scrollX, top: window.scrollY, behavior: 'instant' };
            outgoing.panes = outletParents(current).map(node => [node.scrollLeft, node.scrollTop]);
          }
          active = incoming;
          rendered = url.pathname;
          remember();
          applyPage(current, page, source, url, saved?.panes);
          if (page.entry && page.entry.bytes <= maxResponse && fresh(page.entry)) keep(page.entry);
          if (id === visit && !event.signal.aborted) event.scroll();
          await installModules(page.modules, boot.nonce);
        } catch {
          if (active === incoming) location.reload();
        }
      },
    });
  });
}

if (performance.getEntriesByType('navigation')[0]?.serverTiming?.some(entry => entry.name === 'proa-layout') &&
    window.navigation && window.NavigateEvent?.prototype.intercept &&
    'sourceElement' in NavigateEvent.prototype) {
  const initial = snapshot(document);
  if (initial && !extraHeadNodes(initial)) startNavigation(document.querySelector(bootstrap), initial);
}
