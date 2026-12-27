// Reading tools shared by docs and blog pages. The global search modal is an rsjs island; its
// results are rendered by search.mjs (Orama in the browser).

(function () {
  document.addEventListener('click', function (event) {
    var target = eventTargetElement(event.target);
    if (!target) return;

    var codeCopy = target.closest('[data-code-copy]');
    if (codeCopy) {
      event.preventDefault();
      copyCodeBlock(codeCopy);
      return;
    }

    var copyMarkdown = target.closest('[data-docs-copy-markdown]');
    if (!copyMarkdown) return;

    event.preventDefault();
    copyDocsMarkdown(copyMarkdown);
  });

  onReady(function () {
    revealActiveSidebarItem();
    initDocsNavigation(observeArticle());
  });

  function observeArticle() {
    const stopToc = initDocsTocActive();
    const stopVideos = initArticleVideoAutoplay();
    return function () {
      stopToc?.();
      stopVideos?.();
    };
  }

  // RSJS has history helpers but cannot intercept browser navigations or
  // parse and transplant server-rendered DOM. Keep this bridge local to the
  // static docs reader. The header, search and theme islands stay mounted.
  function initDocsNavigation(stopObserving) {
    const main = document.querySelector('main[data-docs-root]');
    if (!main || !window.navigation || !window.NavigateEvent?.prototype.intercept) return;

    const links = Array.from(document.querySelectorAll('.docs-sidebar-content a[href]'));
    let displayedPath = location.pathname;
    let displayedEntry = window.navigation.currentEntry;
    // A full navigation can freeze this document between a URL change and
    // the response arriving. Never resume it showing another guide's text.
    window.addEventListener('pageshow', event => {
      if (event.persisted && location.pathname !== displayedPath) location.reload();
    });
    let visit = 0;
    window.navigation.addEventListener('navigate', function (event) {
      const id = ++visit;
      const traversal = event.navigationType === 'traverse';
      if (!event.canIntercept || event.defaultPrevented || event.formData || event.downloadRequest != null) return;
      // WebKit can report the span or icon inside the link as the source.
      const sourceLink = event.sourceElement?.closest('a[href]:not([download])');
      if (event.sourceElement && !sourceLink) return;
      const follow = event.navigationType === 'push' || (event.navigationType === 'replace' && sourceLink);
      if (traversal ? !event.destination.sameDocument : !follow) return;

      const url = new URL(event.destination.url);
      if (url.origin !== location.origin || (url.search && !traversal)) return;
      if (event.destination.sameDocument && url.pathname === displayedPath) {
        closeDocsMenus();
        return;
      }
      // Back can return to a hidden page or an alias such as /index.html,
      // even after a reload. Let the server resolve those history entries.
      const listed = links.some(link => link.pathname === url.pathname);
      if (!listed && !traversal) return;

      // Another Back can start after the URL changed but before the article
      // arrived. Retain the entry that actually owns the visible article.
      if (location.pathname === displayedPath) displayedEntry = window.navigation.currentEntry;
      const previous = displayedEntry?.url ?? displayedPath;
      const previousTop = window.scrollY;
      // Keep the URL and article together where precommit is supported.
      // Other browsers start the same request in the handler.
      let request;
      const load = () => request ??= fetchArticle(url, event.signal, main).catch(() => null);
      event.intercept({
        focusReset: 'manual',
        precommitHandler: event.cancelable ? load : undefined,
        async handler() {
          const next = await load();
          const valid = next && (!listed || next.route === url.pathname);
          // Let Back/Forward finish selecting its entry before recovering.
          if (traversal && !valid) await new Promise(resolve => setTimeout(resolve, 0));
          if (id !== visit) return;
          // Stop can cancel just the fetch in Firefox. When no response
          // arrived on Back/Forward, return to the article still on screen
          // without overwriting the entry we were trying to visit.
          if (traversal && displayedEntry?.index >= 0 && (event.signal.aborted || next === undefined)) {
            // Save the target's own scroll position before leaving it.
            event.scroll();
            // Without precommit, Chromium can defer this restoration until
            // after traverseTo has saved the outgoing scroll offset.
            void window.scrollY;
            window.navigation.traverseTo(displayedEntry.key);
            return;
          }
          if (!traversal && event.signal.aborted) {
            history.replaceState(history.state, '', previous);
            return;
          }
          // Replace the pending entry with a real visit after a 404 or if
          // an overlapping push discarded the visible article's entry.
          // Restore its URL first so even a #fragment loads a new document.
          if (!valid || event.signal.aborted) {
            if (traversal) {
              // Finish native restoration before a document visit records
              // the outgoing article's position under its original URL.
              event.scroll();
              window.scrollTo(0, previousTop);
            }
            history.replaceState(history.state, '', previous);
            location.replace(event.destination.url);
            return;
          }

          stopObserving();
          closeDocsMenus();
          main.querySelectorAll(':scope > [data-article-outline]').forEach(node => node.remove());
          main.querySelector(':scope > article').replaceWith(...next.outlines, next.article);
          updateDocsHead(next.document);
          displayedPath = url.pathname;
          selectDocsPage(links, next.route);
          stopObserving = observeArticle();
          next.heading.focus({ preventScroll: true });
          if (!links.includes(sourceLink)) {
            document.querySelectorAll('.docs-sidebar-content').forEach(revealIn);
          }
        },
      });
    });
  }

  async function fetchArticle(url, signal, main) {
    // Distinguish an interrupted request (undefined) from a response that
    // requires a full document visit (null), including redirects and 404s.
    const response = await fetch(url, {
      headers: { 'X-Proa-Client': 'docs-article', Accept: 'text/html' },
      mode: 'same-origin', redirect: 'manual', signal,
    }).catch(() => undefined);
    if (!response) return;
    if (!response.ok) return null;
    const { html } = await response.json();
    if (signal.aborted) return null;
    const next = new DOMParser().parseFromString(html, 'text/html');
    const page = next.querySelector('main[data-docs-root]');
    const article = page?.querySelector(':scope > article.docs-article');
    const heading = article?.querySelector(':scope > .docs-page-title');
    const route = next.head.querySelector('meta[name="proa-route"]')?.content;
    if (!heading || !next.title || !route || page.dataset.docsRoot !== main.dataset.docsRoot ||
        page.dataset.docsRevision !== main.dataset.docsRevision ||
        new URL(next.head.querySelector('link[rel="canonical"]').href).pathname !== route ||
        page.querySelector('script, [data-rsjs-island]')) return null;
    const outlines = page.querySelectorAll(':scope > [data-article-outline]');
    return { document: next, article, heading, outlines, route };
  }

  function selectDocsPage(links, route) {
    for (const link of links) {
      if (link.pathname === route) {
        link.setAttribute('data-active', 'true');
        link.setAttribute('aria-current', 'page');
      } else if (link.hasAttribute('data-active')) {
        link.removeAttribute('data-active');
        link.removeAttribute('aria-current');
      }
    }
  }

  function closeDocsMenus() {
    document.getElementById('docs-mobile-navigation')?.hidePopover?.();
    document.querySelector('#search-modal[open] #search-esc')?.click();
    document.querySelectorAll('[data-component="docs-section-menu"][open]').forEach(menu => menu.open = false);
  }

  function updateDocsHead(next) {
    // Keep the document's live stylesheets, scripts and fonts.
    const metadata = 'meta[name="proa-route"], meta[name="description"], meta[name="robots"], ' +
      'link[rel="canonical"], link[rel="alternate"][type="text/markdown"], ' +
      'meta[property^="og:"], meta[name^="twitter:"], script[type="application/ld+json"]';
    document.title = next.title;
    document.head.querySelectorAll(metadata).forEach(node => node.remove());
    document.head.append(...next.head.querySelectorAll(metadata));
  }

  function copyDocsMarkdown(button) {
    var src = button.getAttribute('data-docs-markdown-src') || '';
    if (!src || typeof fetch !== 'function') return;
    if (!window.navigator || !navigator.clipboard || typeof navigator.clipboard.writeText !== 'function') return;

    fetch(src)
      .then(function (response) {
        return response.ok ? response.text() : Promise.reject(response.status);
      })
      .then(function (text) {
        return navigator.clipboard.writeText(text);
      })
      .then(function () {
        showDocsCopied(button);
      })
      .catch(function () {});
  }

  function copyCodeBlock(button) {
    var block = button.closest('[data-code-block]');
    var code = block ? block.querySelector('pre code') : null;
    if (!code) return;

    writeClipboard(code.textContent || '')
      .then(function () {
        showDocsCopied(button);
      })
      .catch(function () {});
  }

  function writeClipboard(text) {
    if (
      window.navigator &&
      navigator.clipboard &&
      typeof navigator.clipboard.writeText === 'function' &&
      window.isSecureContext !== false
    ) {
      return navigator.clipboard.writeText(text);
    }

    return new Promise(function (resolve, reject) {
      var textarea = document.createElement('textarea');
      textarea.value = text;
      textarea.setAttribute('readonly', '');
      textarea.style.position = 'fixed';
      textarea.style.top = '-1000px';
      textarea.style.left = '-1000px';
      document.body.appendChild(textarea);
      textarea.select();

      try {
        if (document.execCommand('copy')) resolve();
        else reject(new Error('copy failed'));
      } catch (error) {
        reject(error);
      } finally {
        document.body.removeChild(textarea);
      }
    });
  }

  function showDocsCopied(button) {
    if (typeof button._docsCopyHtml === 'undefined') button._docsCopyHtml = button.innerHTML;
    if (button._docsCopyTimer) clearTimeout(button._docsCopyTimer);

    button.setAttribute('data-copied', 'true');
    button.textContent = 'Copied';
    button._docsCopyTimer = setTimeout(function () {
      button.removeAttribute('data-copied');
      button.innerHTML = button._docsCopyHtml;
      button._docsCopyTimer = null;
    }, 1600);
  }

  function initDocsTocActive() {
    if (typeof window.IntersectionObserver !== 'function') return;

    var article = document.querySelector('.docs-article');
    if (!article) return;

    var links = document.querySelectorAll('.docs-toc-nav a[href^="#"]');
    if (!links.length) return;

    var firstId = '';
    var linksById = {};
    links.forEach(function (link) {
      var id = tocLinkId(link);
      if (!id) return;
      if (!firstId) firstId = id;
      if (!linksById[id]) linksById[id] = [];
      linksById[id].push(link);
    });
    if (!firstId) return;

    var activeId = firstId;
    setActiveTocLink(links, firstId);

    var headings = article.querySelectorAll('h1[id], h2[id], h3[id], h4[id], h5[id], h6[id]');
    if (!headings.length) return;

    var observer = new IntersectionObserver(function (entries) {
      var next = null;
      entries.forEach(function (entry) {
        if (!entry.isIntersecting || !entry.target || !linksById[entry.target.id]) return;
        if (!next || entry.boundingClientRect.top < next.boundingClientRect.top) next = entry;
      });
      if (!next || next.target.id === activeId) return;
      setActiveTocLink(links, next.target.id);
      activeId = next.target.id;
    }, { rootMargin: '0px 0px -70% 0px', threshold: 0 });

    headings.forEach(function (heading) {
      if (heading.id && linksById[heading.id]) observer.observe(heading);
    });
    return () => observer.disconnect();
  }

  function setActiveTocLink(links, id) {
    links.forEach(function (link) {
      if (tocLinkId(link) === id) {
        link.setAttribute('data-active', 'true');
        link.setAttribute('aria-current', 'location');
      } else {
        link.removeAttribute('data-active');
        link.removeAttribute('aria-current');
      }
    });
  }

  function tocLinkId(link) {
    var href = link.getAttribute('href') || '';
    if (href.charAt(0) !== '#') return '';
    return safeDecode(href.slice(1));
  }

  function safeDecode(value) {
    try {
      return decodeURIComponent(value);
    } catch (_) {
      return value;
    }
  }

  // RSJS observers hydrate islands. These video elements come from compiled Markdown.
  function initArticleVideoAutoplay() {
    var videos = document.querySelectorAll('video[data-autoplay="visible"]');
    if (!videos.length || typeof IntersectionObserver !== 'function' || typeof window.matchMedia !== 'function') return;

    var motion = window.matchMedia('(prefers-reduced-motion: no-preference)');
    var pending = new Set(videos);
    var autoplaying = new Set();
    var observer = new IntersectionObserver(function (entries) {
      entries.forEach(function (entry) {
        var video = entry.target;
        if (!motion.matches || document.hidden || entry.intersectionRatio < 0.5) return;
        observer.unobserve(video);
        if (!pending.delete(video) || !video.paused || video.played.length) return;
        autoplaying.add(video);
        video.addEventListener('pause', function () { autoplaying.delete(video); }, { once: true });
        // Native controls stay available when the browser declines autoplay.
        video.play().catch(function () { autoplaying.delete(video); });
      });
    }, { threshold: 0.5 });

    function update() {
      observer.disconnect();
      if (motion.matches && !document.hidden) {
        pending.forEach(function (video) { observer.observe(video); });
      } else {
        autoplaying.forEach(function (video) { video.pause(); });
      }
    }
    motion.addEventListener('change', update);
    document.addEventListener('visibilitychange', update);
    update();
    return function () {
      observer.disconnect();
      motion.removeEventListener('change', update);
      document.removeEventListener('visibilitychange', update);
      pending.clear();
      autoplaying.forEach(video => video.pause());
    };
  }

  // A direct visit can land on a deep link. Scroll only the rail, since
  // scrollIntoView can also move the article or a fragment target.
  function revealActiveSidebarItem() {
    var containers = document.querySelectorAll('.docs-sidebar-content');
    if (!containers.length) return;
    if (typeof IntersectionObserver !== 'function') {
      containers.forEach(revealIn);
      return;
    }
    // A closed popover has no layout. Reveal the selection when its rail
    // becomes visible, including after a viewport change. RSJS only exposes
    // IntersectionObserver for island hydration, not arbitrary nav elements.
    var observer = new IntersectionObserver(function (entries) {
      entries.forEach(function (entry) {
        if (entry.isIntersecting) revealIn(entry.target);
      });
    });
    containers.forEach(function (container) { observer.observe(container); });
  }

  function revealIn(container) {
    if (!container || !container.clientHeight) return;
    if (container.scrollHeight <= container.clientHeight) return;

    var active = container.querySelector('[data-active="true"]');
    if (!active) return;

    // Already fully visible: leave the container alone.
    var itemTop = active.offsetTop;
    var itemBottom = itemTop + active.offsetHeight;
    var viewTop = container.scrollTop;
    var viewBottom = viewTop + container.clientHeight;
    if (itemTop >= viewTop && itemBottom <= viewBottom) return;

    // Center it, clamped to the scrollable range.
    var target = itemTop - (container.clientHeight - active.offsetHeight) / 2;
    var max = container.scrollHeight - container.clientHeight;
    container.scrollTop = Math.max(0, Math.min(target, max));
  }

  function onReady(fn) {
    if (document.readyState === 'loading') {
      document.addEventListener('DOMContentLoaded', fn);
    } else {
      fn();
    }
  }

  function eventTargetElement(target) {
    if (!target) return null;
    if (target.nodeType === 1) return target;
    return target.parentElement || null;
  }
})();
