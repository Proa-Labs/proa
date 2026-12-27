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
const base = new URL('../', import.meta.url).pathname.replace(/\/$/, '');
const loads = new Map();
const targets = new Map();
let runtimeUrl;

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
function signature(range) {
  const fragment = range.cloneContents();
  // The first response has linked RSJS assets at the end of <body>.
  // Subsequent responses carry them separately. Keep the rest of a
  // custom document (including a footer after its child) in the check.
  const boot = fragment.querySelector(bootstrap);
  if (boot) {
    for (const node of fragment.querySelectorAll('link[rel="modulepreload"], script[type="module"][src], script#__proa')) {
      if (!node.closest('[data-proa-once]') && (boot.compareDocumentPosition(node) & Node.DOCUMENT_POSITION_FOLLOWING)) node.remove();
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
  return fragment;
}

function snapshot(doc) {
  const boot = doc.querySelector(bootstrap);
  if (!boot || boot.src !== import.meta.url || !doc.body.contains(boot) ||
      doc.querySelectorAll(bootstrap).length !== 1 || doc.querySelector('base, #rsjs-query-seed-table, #rsjs-shared-state-seed-table')) return null;

  // A script that binds once on DOMContentLoaded would leave replacement
  // content inert. Only the explicitly shared scripts and linked RSJS
  // modules can outlive their original document.
  for (const script of doc.scripts) {
    if (script === boot || script.matches('[type="application/json"], [type="application/ld+json"]') ||
        script.closest('[data-proa-once], noscript')) continue;
    if (doc !== document || script.type !== 'module' || !script.src ||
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
  const walker = doc.createTreeWalker(doc.body, NodeFilter.SHOW_COMMENT);
  let closed = 0;
  for (let node; (node = walker.nextNode());) {
    if (node.data.startsWith('proa:outlet:')) {
      if (closed || !/^proa:outlet:\d+$/.test(node.data)) return null;
      frames.push({ start: node });
    } else if (node.data === '/proa:outlet') {
      const frame = frames[frames.length - ++closed];
      if (!frame || frame.start.parentNode !== node.parentNode) return null;
      frame.end = node;
    }
  }
  if (!closed || closed !== frames.length ||
      !(frames[0].end.compareDocumentPosition(boot) & Node.DOCUMENT_POSITION_FOLLOWING)) return null;

  const links = Array.from(doc.body.querySelectorAll('a[href]')).filter(link => !link.closest('[data-proa-static]'));
  for (const [index, frame] of frames.entries()) {
    const parent = frames[index - 1];
    const before = between(doc, parent?.start, frame.start);
    const after = between(doc, frame.end, parent?.end);
    frame.before = signature(before);
    frame.after = signature(after);
    frame.links = links.filter(a => before.intersectsNode(a) || after.intersectsNode(a));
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
  return { frames, documentKey, key };
}

function commonDepth(current, next) {
  if (!next || next.documentKey !== current.documentKey) return 0;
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
function canVisit(pathname) {
  if (!targets.has(pathname)) {
    if (targets.size >= 256) targets.delete(targets.keys().next().value);
    const check = fetch(new URL('visit', import.meta.url), {
      method: 'HEAD', cache: 'no-store', mode: 'same-origin', redirect: 'error',
      headers: { 'X-Proa-Path': pathname.slice(base.length) || '/' },
    }).then(response => {
      if (response.status === 204) return response.headers.get('X-Proa-Navigation') === '1';
      return response.status >= 500 ? undefined : null;
    }, () => undefined);
    targets.set(pathname, check);
    // Only a definitive answer belongs in the cache. A later attempt may
    // succeed after Stop, a network interruption or a transient error.
    check.then(result => {
      if (result == null && targets.get(pathname) === check) targets.delete(pathname);
    });
  }
  return targets.get(pathname);
}

async function loadPage(url, signal, current) {
  const supported = await canVisit(url.pathname);
  if (supported === undefined || signal.aborted) return;
  if (!supported) return null;
  const headers = { 'X-Proa-Client': 'layout', 'X-Proa-Layout': current.key, Accept: 'text/html' };
  const keys = new Set();
  for (const node of document.querySelectorAll('[data-proa-static]')) {
    const key = node.dataset.proaStatic;
    if (/^[\w./-]{1,128}$/.test(key)) keys.add(key);
    if (keys.size === 16) break;
  }
  if (keys.size) headers['X-Proa-Static'] = [...keys].join(',');
  // An interruption without a response is distinct from an HTTP failure.
  const response = await fetch(url, {
    headers,
    cache: 'no-store', mode: 'same-origin', redirect: 'manual', signal,
  }).catch(() => undefined);
  if (!response) return;
  if (response.status !== 200 || response.headers.get('X-Proa-Navigation') !== '1' ||
      !response.headers.get('content-type')?.startsWith('application/json') ||
      response.headers.has('content-disposition')) {
    response.body?.cancel().catch(() => {});
    return null;
  }
  const { html, assets } = await response.json();
  if (signal.aborted || typeof html !== 'string') return null;
  const doc = new DOMParser().parseFromString(html, 'text/html');
  const next = snapshot(doc);
  const depth = commonDepth(current, next);
  if (!depth) return null;
  const modules = modulePlan(assets);
  if (!modules) return null;
  const { start, end } = next.frames[depth - 1];
  const outlet = between(doc, start, end);
  for (const node of doc.body.querySelectorAll(
    'script:not([type="application/json"]), style[nonce], link[nonce], template[shadowrootmode], [data-proa-static]:empty',
  )) {
    if (outlet.intersectsNode(node)) return null;
  }
  return { doc, next, depth, outlet, modules };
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

function startNavigation(boot, current) {
  // Entries created by an island's pushState/replaceState belong to the
  // same rendered Page. Traversing between them must only fire popstate.
  const pages = new WeakMap();
  const positions = new WeakMap();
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
    if (owner) pages.set(owner, active);
  }
  remember();
  targets.set(location.pathname, true);
  // Overlap the path check with the gesture, without fetching Page data
  // until the user follows the link. Activation reuses the same promise.
  function prepare(event) {
    const link = event.target.closest?.('a[href]');
    if (!(link instanceof HTMLAnchorElement) || event.defaultPrevented ||
        (event.type === 'pointerdown' && (event.button !== 0 || event.ctrlKey ||
          event.metaKey || event.altKey || event.shiftKey)) ||
        (link.target && link.target.toLowerCase() !== '_self') ||
        link.closest(nativeLink) || !inRouter(link) || asset.test(link.pathname)) return;
    canVisit(link.pathname);
  }
  document.addEventListener('pointerdown', prepare);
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
    const targetPage = pages.get(destination);
    if (traversal && (targetPage === active || path(url) === displayed)) return;
    if (!traversal && asset.test(url.pathname)) return;

    // A second Back may start after the URL changed but before the first
    // page arrived. Remember the entry that owns the actual on-screen DOM.
    pending = event;
    const previous = owner?.url ?? displayed;
    const previousTop = window.scrollY;
    let request;
    const load = () => request ??= loadPage(url, event.signal, current).catch(() => null);
    event.intercept({
      focusReset: 'manual',
      // Browsers without precommit start the same request in the handler.
      // Start an incompatible visit before committing its history entry.
      // A native download or 204 must leave Back and Forward untouched.
      precommitHandler: event.cancelable ? async () => {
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
        // Restore the outgoing URL first. Even a #fragment must start a real
        // document visit after an error or an incompatible layout change.
        if (!page || event.signal.aborted) {
          if (traversal) {
            event.scroll();
            window.scrollTo(0, previousTop);
          }
          history.replaceState(history.state, '', previous);
          location.replace(event.destination.url);
          return;
        }
        const incoming = targetPage ?? Symbol();
        try {
          if (owner) positions.set(owner, outletParents(current).map(node => [node.scrollLeft, node.scrollTop]));
          active = incoming;
          rendered = url.pathname;
          remember();
          applyPage(current, page, source, url, positions.get(destination));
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
  if (initial) startNavigation(document.querySelector(bootstrap), initial);
}
