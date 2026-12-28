// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

// An adapter that serves its own copy of this module may write a base path
// here. The framework leaves it empty, so one file serves every deployment,
// and delivers the base path in the page instead.
const PROA_BASE_PATH = "";

let proa_page_base_path;

function is_trusted_json_script(element) {
    return (
        element != null &&
        String(element.tagName).toUpperCase() === 'SCRIPT' &&
        String(element.type ?? element.getAttribute?.('type')).toLowerCase() === 'application/json'
    );
}

function is_safe_same_origin_path(value) {
    if (typeof value !== 'string' || value.includes('?') || value.includes('#')) return false;
    if (!value.startsWith('/') || value.startsWith('//') || value.startsWith('/\\')) return false;
    for (let i = 0; i < value.length; i += 1) {
        const c = value.charCodeAt(i);
        if (c <= 0x20 || c === 0x7f || c === 0x5c) return false;
    }
    return true;
}

// The page names its base path in `<script type="application/json"
// id="__proa">`, written ahead of the first runtime tag. No answer is kept
// until the document exists, because a non-browser host can import this module
// before it installs one.
function proa_base_path() {
    if (PROA_BASE_PATH) return PROA_BASE_PATH;
    if (proa_page_base_path !== undefined) return proa_page_base_path;
    if (typeof document === 'undefined' ||
        (typeof document.querySelector !== 'function' && typeof document.getElementById !== 'function')) {
        return '';
    }
    let value = '';
    try {
        const config = typeof document.querySelector === 'function'
            ? document.querySelector('script[type="application/json"]#__proa')
            : document.getElementById('__proa');
        const base = is_trusted_json_script(config) ? JSON.parse(config.textContent || '{}').basePath : '';
        if (is_safe_same_origin_path(base)) {
            value = base;
        }
    } catch (_) {
        // A page without a readable config is served from the origin root.
    }
    proa_page_base_path = value;
    return value;
}

/** Resolve an application URL, preserving external and already-mounted URLs. */
export function app_url(path) {
    const base = proa_base_path();
    // The root mount already prefixes every application path.
    if (!base || base === '/' || typeof path !== 'string' ||
        !path.startsWith('/') || path.startsWith('//') || path.startsWith('/\\')) return path;
    if (path === base || path.startsWith(base + '/') ||
        path.startsWith(base + '?') || path.startsWith(base + '#')) return path;
    return base + path;
}

// rsjs query + mutation runtime — page-scoped QueryClient + projection
// helpers + mutation registry + cross-island invalidation.
//
// M8 (queries) + M9 (mutations) implementation, plain ESM, named
// exports.
//
// Sibling module to rsjs-runtime.js. Loaded only by islands that
// declare at least one Rust `query_with_initial(...)`. Targets <= 7 KB minified +
// gzipped; we keep the body compact-but-readable (no minification
// happens in this file; that is the deploy pipeline's job).
//
// Public surface (also see PLAN § Cross-framework interop):
//
//     import {
//         rsjs,
//         register_query,
//         rebind_query,
//         dispose_query,
//         dispose_page_query_state,
//     } from '/rsjs-runtime-query.js';
//
//     // Cross-framework consumers (React, Vue, vanilla) subscribe
//     // via the typed handle the runtime exposes:
//     const handle = rsjs.query(['cart', userId]);
//     const off = handle.subscribe((value) => {...});
//     const snap = handle.getSnapshot();
//     handle.invalidate();
//
//     // Per-island registration (emit_js calls this once per
//     // QueryDecl):
//     const q = register_query({
//         island: 'stockticker',
//         query_id: 0,
//         key: ['stock', 'AAPL'],
//         fetcher: '/api/stocks/AAPL',
//         options: {
//             interval_ms: 5000,
//             refetch_on_focus: true,
//             download_progress: false,
//             stream_text: false,
//             retry_count: 3,
//             stale_time_ms: 2000,
//         },
//     });
//     // q exposes: data(), status(), is_loading(), is_success(),
//     // is_error(), is_refetching(), is_stale(), error(),
//     // data_updated_at(), error_updated_at(), fetch_count(),
//     // download_loaded(), download_total(), download_percent().
//
// The page-scoped QueryClient owns one cache entry per unique
// stringified key, deduplicates server fetches (per the dehydrated
// blob), deduplicates in-flight client fetches, and notifies every
// subscriber when an entry's value changes. Three islands subscribed
// to ['stock', 'AAPL'] share one cache entry; one fetch covers all
// of them.

// ---------------------------------------------------------------------------
// Cache key normalisation
// ---------------------------------------------------------------------------

/**
 * Structural equality for fetcher / runner descriptors. Functions are
 * compatible only when they are the same function object. Static request
 * descriptors are normalized separately before query registration compares
 * them, so a bare URL and its equivalent `{url}` form agree.
 */
function shallow_eq_fetcher(a, b) {
    if (a === b) return true;
    if (typeof a === 'function' && typeof b === 'function') return false;
    if (typeof a === 'function' || typeof b === 'function') return false;
    if (typeof a === 'string' && typeof b === 'string') return a === b;
    if (typeof a === 'string' || typeof b === 'string') return false;
    if (a == null || b == null) return false;
    if (typeof a !== 'object' || typeof b !== 'object') return false;
    return deep_eq(a, b);
}

/**
 * Shallow equality for option bags (the `options` field on
 * register_query / register_mutation calls). Same shape: deep-eq on
 * objects, structural equality on primitives.
 */
function shallow_eq_options(a, b) {
    return deep_eq(a || {}, b || {});
}

const QUERY_OBSERVER_OPTION_KEYS = new Set([
    'stale_time_ms',
    'interval_ms',
    'refetch_on_focus',
    'refetch_on_reconnect',
    'sse',
]);

function query_fetch_options(options) {
    const fetch_options = {};
    for (const [name, value] of Object.entries(options || {})) {
        if (!QUERY_OBSERVER_OPTION_KEYS.has(name)) {
            fetch_options[name] = value;
        }
    }
    // Canonicalize the currently supported entry-wide defaults. Generated
    // registrations normally spell these fields out, while hand-written
    // integrations often omit false/zero values; those forms have identical
    // fetch semantics and must not conflict merely because their object shapes
    // differ.
    fetch_options.download_progress = options?.download_progress === true;
    fetch_options.stream_text = options?.stream_text === true;
    fetch_options.retry_count = Math.max(
        0,
        Math.trunc(Number(options?.retry_count) || 0),
    );
    return fetch_options;
}

function query_observer_options(options) {
    options = options || {};
    const stale_time_ms = Math.max(
        0,
        Math.trunc(Number(options.stale_time_ms) || 0),
    );
    const interval_ms = Math.max(
        0,
        Math.trunc(Number(options.interval_ms) || 0),
    );
    return {
        stale_time_ms,
        interval_ms: interval_ms > 0 ? interval_ms : null,
        refetch_on_focus: options.refetch_on_focus === true,
        refetch_on_reconnect: options.refetch_on_reconnect === true,
        sse: options.sse == null ? null : live_url(options.sse),
    };
}

function query_fetch_semantics(fetcher, options) {
    return {
        fetcher:
            typeof fetcher === 'function'
                ? fetcher
                : parse_request_config(fetcher, 'GET', 'rsjs.register_query'),
        options,
    };
}

/**
 * Stringify a structural cache key. We use JSON.stringify for the
 * common case (arrays of primitives); keys that contain reference-
 * typed values (objects) are stringified recursively in a stable
 * (sorted) order so two equivalent keys collapse to the same entry.
 */
function stringify_key(key) {
    if (key == null) return 'null';
    if (Array.isArray(key)) {
        return '[' + key.map(stringify_key).join(',') + ']';
    }
    if (typeof key === 'object') {
        const keys = Object.keys(key).sort();
        const parts = [];
        for (const k of keys) {
            parts.push(JSON.stringify(k) + ':' + stringify_key(key[k]));
        }
        return '{' + parts.join(',') + '}';
    }
    // A safe integer has one identity across Rust widths and JS Number /
    // BigInt. A wide BigInt never aliases a rounded Number or a quoted ID.
    if (typeof key === 'bigint') {
        return Number.isSafeInteger(Number(key)) ? String(key) : key.toString() + 'n';
    }
    return JSON.stringify(key);
}

// Prefix matching, live updates and registration must use the same equality
// as cache lookup, including for nested fields containing integers.
function key_eq(a, b) {
    return Object.is(a, b) || stringify_key(a) === stringify_key(b);
}

// Only the server's key slots opt into this codec. Never reinterpret user
// data, request bodies, untagged keys, or keys passed directly by JS callers.
function decode_wire_key(key) {
    if (!has_own(key, '$rsjsKeyV1')) return key;
    return decode_key_part(key.$rsjsKeyV1);
}

function decode_key_part(value) {
    if (typeof value === 'string' && value.startsWith('~')) {
        return value.startsWith('~~') ? value.slice(1) : BigInt(value.slice(1));
    }
    if (Array.isArray(value)) return value.map(decode_key_part);
    if (value && typeof value === 'object') {
        return Object.fromEntries(Object.entries(value).map(([k, v]) => [k, decode_key_part(v)]));
    }
    return value;
}

/**
 * `JSON.stringify` replacer that renders BigInt as its decimal string.
 *
 * This matches the wire codec, where wide integers already travel as JSON
 * strings because JSON numbers round past 2^53. Without it, putting a wide
 * shared field into a request body throws
 * `TypeError: Do not know how to serialize a BigInt`.
 */
function bigint_safe_replacer(_key, value) {
    return typeof value === 'bigint' ? value.toString() : value;
}

// ---------------------------------------------------------------------------
// Cache entry
// ---------------------------------------------------------------------------

/**
 * State machine slot for a single cache entry. Tracks both the
 * typed value and the metadata accessors expose (status, timestamps,
 * fetch counts).
 */
function make_entry(initial) {
    return {
        data: initial?.data,
        error: initial?.error,
        // status: 'idle' | 'loading' | 'success' | 'error' | 'refetching'
        status: initial?.data !== undefined ? 'success' : 'idle',
        is_stale: false,
        // Null means no completed write. The clock can legitimately return
        // zero, which is also the wire sentinel for undated server data.
        data_updated_at: initial?.data_updated_at ?? null,
        seeded_at: null,
        reset_pending: false,
        error_updated_at: initial?.error_updated_at ?? 0,
        fetch_count: initial?.data !== undefined ? 1 : 0,
        download_loaded: 0,
        download_total: null,
        download_percent: 0,
        // Internal: subscribers and in-flight fetch promise (so the
        // SWR dedup property holds across re-entry).
        subscribers: new Set(),
        observers: new Set(),
        active_observers: new Set(),
        in_flight: null,
        in_flight_controller: null,
        refresh_after_fetch: false,
        write_version: 0,
        public_lookup: false,
        notifying: false,
        revision: null,
        sources: null,
        // Entry-wide fetch semantics. Observer policy remains independent,
        // while one entry-level scheduler combines the active policies.
        fetcher: null,
        options: null,
        fetch_semantics: null,
        policy_interval_handle: null,
        policy_interval_ms: null,
        policy_focus_listener: null,
        policy_focus_target: null,
        policy_reconnect_listener: null,
        policy_reconnect_target: null,
        generation: QUERY_GENERATION,
        disposed: false,
        // `undefined`: pristine cache stub that may still accept an SSR seed.
        // string: data currently comes from that ranked SSR seed.
        // `null`: client/refetch/mutation-owned data; late SSR must not clobber it.
        _rsjs_seed_rank: undefined,
    };
}

// ---------------------------------------------------------------------------
// QueryClient (singleton per page)
// ---------------------------------------------------------------------------

let QUERY_GENERATION = 0;
const CACHE = new Map();
const QUERY_HANDLE_OBSERVERS = new WeakMap();
// Page-level query seed table: structural cache key -> { state, rank }.
// Framework SSR can emit one inert JSON script for all query_with_initial(...)
// seeds so repeated islands sharing a key hydrate from one parsed table.
const PAGE_DEHYDRATED = new Map();
// A streamed boundary or client-navigation fragment may add another seed
// table after the initial document was parsed. Remember the exact source seen
// for each element instead of using a page-global "parsed once" latch, so
// later tables and in-place morph updates are consumed incrementally.
let PAGE_DEHYDRATED_TABLE_SOURCES = new WeakMap();
// An island can hydrate long after navigation. Only the original document's
// table may use navigation time. Streamed and replacement tables start fresh.
let initial_page_table = globalThis.document?.getElementById?.('rsjs-query-seed-table');
// Two-level fallback dehydration index: island id -> query id -> { data, ... }.
// Macro-emitted registrations pass their hydrated root so the runtime can read
// the adjacent per-instance blob. This map remains for public `rsjs.query(...)`
// consumers and older generated bundles that do not pass a root.
const DEHYDRATED = new Map();
// Two-level fallback mutation metadata index: island id -> mutation id ->
// { key?, runner?, invalidates?, options? }. New generated bundles pass the
// hydrated root and use the adjacent per-instance blob; the global map remains
// for older bundles and non-rooted test harnesses.
const MUTATION_METADATA = new Map();

/** Every page/fragment query seed table currently present in document order. */
function page_query_seed_tables() {
    if (typeof document === 'undefined') return [];
    if (typeof document.querySelectorAll === 'function') {
        let found = null;
        try {
            found = document.querySelectorAll(
                'script[type="application/json"][id="rsjs-query-seed-table"]',
            );
        } catch (_) {
            found = null;
        }
        if (found != null && found.length > 0) {
            return Array.from(found).filter(is_trusted_json_script);
        }
    }
    if (typeof document.getElementById !== 'function') return [];
    const table = document.getElementById('rsjs-query-seed-table');
    return is_trusted_json_script(table) ? [table] : [];
}

function compare_utf8(left, right) {
    const left_bytes = new TextEncoder().encode(left);
    const right_bytes = new TextEncoder().encode(right);
    const length = Math.min(left_bytes.length, right_bytes.length);
    for (let index = 0; index < length; index += 1) {
        if (left_bytes[index] < right_bytes[index]) return -1;
        if (left_bytes[index] > right_bytes[index]) return 1;
    }
    if (left_bytes.length < right_bytes.length) return -1;
    if (left_bytes.length > right_bytes.length) return 1;
    return 0;
}

function normalized_seed_rank(rank, state) {
    // New servers include the exact raw serialized state. `compare_utf8`
    // therefore matches Rust's `String::cmp`, including non-ASCII states.
    if (typeof rank === 'string') {
        return rank;
    }
    // Compatibility with seed tables emitted before ranks were added. Object
    // property order is preserved by JSON.parse/JSON.stringify, making this
    // deterministic even though escaped/non-ASCII legacy states cannot always
    // reproduce the original Rust byte sequence exactly.
    return JSON.stringify(state);
}

function reconcile_ranked_ssr_seed(skey, { state, rank, seeded_at }) {
    const entry = CACHE.get(skey);
    if (!entry || entry._rsjs_seed_rank === null || entry.in_flight) return;
    if (
        typeof entry._rsjs_seed_rank === 'string' &&
        compare_utf8(entry._rsjs_seed_rank, rank) <= 0
    ) {
        return;
    }

    entry.data = state.data;
    entry.error = state.error;
    entry.status =
        state.data !== undefined ? 'success' : state.error !== undefined ? 'error' : 'idle';
    entry.is_stale = Boolean(state.is_stale);
    entry.data_updated_at = state.data_updated_at || null;
    entry.seeded_at = state.data !== undefined && !entry.data_updated_at ? seeded_at : null;
    entry.error_updated_at = state.error_updated_at ?? 0;
    entry.fetch_count = state.fetch_count ?? (state.data !== undefined ? 1 : 0);
    entry.download_loaded = state.download_loaded ?? 0;
    entry.download_total = state.download_total ?? null;
    entry.download_percent = state.download_percent ?? 0;
    entry._rsjs_seed_rank = rank;
    if (entry.subscribers.size > 0) {
        notify(entry);
    }
}

function install_page_query_seed(key, state, rank, seeded_at = Date.now()) {
    const skey = stringify_key(decode_wire_key(key));
    const current = PAGE_DEHYDRATED.get(skey);
    if (current && compare_utf8(current.rank, rank) <= 0) return;
    const seed = { state, rank, seeded_at };
    PAGE_DEHYDRATED.set(skey, seed);
    reconcile_ranked_ssr_seed(skey, seed);
}

// A clean scan is reusable only while this exact document is unchanged.
// Disconnect on the first mutation: a quiet page pays no polling cost and
// a busy one stops producing records until the next query actually needs it.
let page_seed_scan;

function forget_page_seed_scan() {
    page_seed_scan?.observer.disconnect();
    page_seed_scan = undefined;
}

function needs_page_seed_scan() {
    if (typeof document === 'undefined') return false;
    const previous = page_seed_scan;
    // Streaming/morph code may register a query in the very same turn as
    // inserting or editing a script, before observer callbacks can run.
    if (previous?.complete && previous.document === document &&
        !previous.observer.takeRecords().length) {
        return false;
    }
    forget_page_seed_scan();
    if (typeof MutationObserver === 'function') {
        let observer;
        try {
            observer = new MutationObserver(forget_page_seed_scan);
            if (typeof observer.takeRecords !== 'function') return true;
            observer.observe(document, {
                subtree: true, childList: true, characterData: true,
                attributes: true, attributeFilter: ['id', 'type'],
            });
            page_seed_scan = { document, observer, complete: false };
        } catch {
            // A partial/non-browser DOM must keep rescanning on demand.
            observer?.disconnect?.();
        }
    }
    return true;
}

/** Parse every new or changed page/fragment query seed table. */
function seed_page_query_table() {
    if (!needs_page_seed_scan()) return;
    // Applying a better seed can synchronously notify a subscriber. Its own
    // lookup needs the later rows too, so never reuse a partial discovery.
    const scan = page_seed_scan;
    let complete = true;
    for (const blob of page_query_seed_tables()) {
        const source = blob.textContent || '{}';
        if (PAGE_DEHYDRATED_TABLE_SOURCES.get(blob) === source) continue;
        try {
            const parsed = JSON.parse(source);
            const entries = Array.isArray(parsed) ? parsed : parsed.queries;
            if (!Array.isArray(entries)) {
                complete = false;
                continue;
            }
            const now = Date.now();
            const seeded_at = blob === initial_page_table &&
                blob.getAttribute?.('data-rsjs-seed-scope') !== 'fragment'
                ? Math.min(globalThis.performance?.timeOrigin ?? now, now)
                : now;
            for (const entry of entries) {
                let key;
                let state;
                if (Array.isArray(entry)) {
                    key = entry[0];
                    state = entry[1];
                } else if (entry && typeof entry === 'object') {
                    key = entry.key;
                    state = entry.state;
                }
                if (key === undefined || !state || typeof state !== 'object') continue;
                const rank = normalized_seed_rank(
                    entry && typeof entry === 'object' && !Array.isArray(entry)
                        ? entry.rank
                        : undefined,
                    state,
                );
                if (state.key === undefined) {
                    state = { ...state, key };
                }
                install_page_query_seed(key, state, rank, seeded_at);
            }
            PAGE_DEHYDRATED_TABLE_SOURCES.set(blob, source);
        } catch (e) {
            // The response may still be streaming the rest of this table.
            complete = false;
            console.warn('rsjs: failed to parse page-level query seed table', e);
        }
    }
    initial_page_table = null;
    if (scan) scan.complete = complete;
}

function page_dehydrated_seed_for_key(key) {
    if (key === undefined) return undefined;
    return PAGE_DEHYDRATED.get(stringify_key(key));
}

/**
 * Walk every <script type="application/json"
 * data-rsjs-island-queries="<asset_id>"> blob the server emitted
 * and stash its contents in the global fallback map. Macro-emitted
 * query registrations pass the hydrated root and read the adjacent
 * per-instance blob instead; this fallback supports public
 * `rsjs.query(...)` consumers and older generated bundles.
 *
 * Idempotent: re-running is a no-op after marking each blob seeded.
 */
function seed_dehydrated_state() {
    if (typeof document === 'undefined') return;
    const blobs = document.querySelectorAll(
        'script[type="application/json"][data-rsjs-island-queries]',
    );
    // Global fallback is keyed by asset id alone. This is fine for
    // public `rsjs.query(...)` consumers that only need one seed per
    // island asset, but multiple blobs for the same asset are
    // ambiguous. Macro-emitted registrations avoid this path by
    // passing their hydrated root.
    const seen_islands = new Set();
    for (const blob of blobs) {
        if (blob.hasAttribute('data-rsjs-seeded')) continue;
        const island = blob.getAttribute('data-rsjs-island-queries');
        if (seen_islands.has(island)) {
            console.warn(
                `rsjs: multiple dehydrated query blobs for island "${island}". ` +
                    `The public rsjs.query() fallback is keyed per island asset, ` +
                    `so the last global seed wins. Macro-generated query ` +
                    `registrations use their adjacent per-instance blob instead.`,
            );
        }
        seen_islands.add(island);
        try {
            const parsed = JSON.parse(blob.textContent);
            DEHYDRATED.set(island, parsed);
        } catch (e) {
            console.warn(
                `rsjs: failed to parse dehydrated query state for ${island}`,
                e,
            );
        }
        blob.setAttribute('data-rsjs-seeded', '1');
    }
}

function dehydrated_state_for(island, query_id, root) {
    const instance_state = root ? dehydrated_state_for_root(root, island) : undefined;
    if (instance_state && instance_state[String(query_id)]) {
        return instance_state[String(query_id)];
    }
    if (!root) {
        const island_state = DEHYDRATED.get(island);
        return island_state && island_state[String(query_id)]
            ? island_state[String(query_id)]
            : undefined;
    }
    return undefined;
}

function dehydrated_state_for_root(root, island) {
    const blob = query_state_script_for(root, island);
    if (!blob) return undefined;
    if (blob.__rsjs_query_state !== undefined) {
        return blob.__rsjs_query_state;
    }
    try {
        blob.__rsjs_query_state = JSON.parse(blob.textContent || '{}');
        return blob.__rsjs_query_state;
    } catch (e) {
        console.warn(
            `rsjs: failed to parse dehydrated query state for ${island}`,
            e,
        );
        blob.__rsjs_query_state = undefined;
        return undefined;
    }
}

function query_state_script_for(root, island) {
    if (!root || typeof root.getAttribute !== 'function') {
        return null;
    }
    let next = root.nextElementSibling;
    while (
        next &&
        next.tagName === 'SCRIPT' &&
        next.getAttribute('type') === 'application/json'
    ) {
        if (next.getAttribute('data-rsjs-island-queries') === island) {
            return next;
        }
        next = next.nextElementSibling;
    }
    return null;
}

function has_own(obj, key) {
    return Object.prototype.hasOwnProperty.call(obj || {}, key);
}

/**
 * Walk every <script type="application/json"
 * data-rsjs-island-mutations="<asset_id>"> metadata blob and stash
 * its contents in the global fallback map. Macro-emitted mutation
 * registrations pass the hydrated root and read their adjacent blob
 * instead, preserving per-instance metadata when the same island
 * asset renders more than once.
 */
function seed_mutation_metadata() {
    if (typeof document === 'undefined') return;
    const blobs = document.querySelectorAll(
        'script[type="application/json"][data-rsjs-island-mutations]',
    );
    const seen_islands = new Set();
    for (const blob of blobs) {
        if (blob.hasAttribute('data-rsjs-mutations-seeded')) continue;
        const island = blob.getAttribute('data-rsjs-island-mutations');
        if (seen_islands.has(island)) {
            console.warn(
                `rsjs: multiple mutation metadata blobs for island "${island}". ` +
                    `The fallback register_mutation() path is keyed per island asset, ` +
                    `so the last global seed wins. Macro-generated mutation ` +
                    `registrations use their adjacent per-instance blob instead.`,
            );
        }
        seen_islands.add(island);
        try {
            const parsed = JSON.parse(blob.textContent || '{}');
            MUTATION_METADATA.set(island, parsed);
        } catch (e) {
            console.warn(
                `rsjs: failed to parse mutation metadata for ${island}`,
                e,
            );
        }
        blob.setAttribute('data-rsjs-mutations-seeded', '1');
    }
}

function mutation_metadata_for(island, mutation_id, root) {
    if (island == null || mutation_id == null) return undefined;
    const key = String(mutation_id);
    const instance_metadata = root ? mutation_metadata_for_root(root, island) : undefined;
    if (instance_metadata && instance_metadata[key]) {
        return instance_metadata[key];
    }
    if (!root) {
        seed_mutation_metadata();
        const island_metadata = MUTATION_METADATA.get(island);
        return island_metadata && island_metadata[key] ? island_metadata[key] : undefined;
    }
    return undefined;
}

function mutation_metadata_for_root(root, island) {
    const blob = mutation_state_script_for(root, island);
    if (!blob) return undefined;
    if (blob.__rsjs_mutation_metadata !== undefined) {
        return blob.__rsjs_mutation_metadata;
    }
    try {
        blob.__rsjs_mutation_metadata = JSON.parse(blob.textContent || '{}');
        return blob.__rsjs_mutation_metadata;
    } catch (e) {
        console.warn(
            `rsjs: failed to parse mutation metadata for ${island}`,
            e,
        );
        blob.__rsjs_mutation_metadata = undefined;
        return undefined;
    }
}

function mutation_state_script_for(root, island) {
    if (!root || typeof root.getAttribute !== 'function') {
        return null;
    }
    let next = root.nextElementSibling;
    while (
        next &&
        next.tagName === 'SCRIPT' &&
        next.getAttribute('type') === 'application/json'
    ) {
        if (next.getAttribute('data-rsjs-island-mutations') === island) {
            return next;
        }
        next = next.nextElementSibling;
    }
    return null;
}

/**
 * Deliver the current data to all subscribers on a write, or only the
 * subscriptions that moved to this entry on a live key change.
 */
function notify(entry, subscribers = entry.subscribers) {
    const snapshot = Array.from(subscribers);
    for (const fn of snapshot) {
        // An earlier callback may have disposed or moved this subscription.
        if (!entry.subscribers.has(fn)) continue;
        try {
            fn(entry.data);
        } catch (e) {
            // A misbehaving subscriber must not break the runtime.
            console.warn('rsjs: query subscriber threw', e);
        }
    }
}

const NO_REQUEST_BODY = Symbol('rsjs.no_request_body');

/**
 * Parse a query fetcher / mutation runner config. Accepts a bare URL
 * string, a JSON object string emitted by the Rust macro, or an
 * already-object descriptor. Always returns a normalised shape.
 */
function parse_request_config(raw, default_method, label) {
    if (typeof raw === 'function') {
        raw = raw();
    }
    let cfg = raw;
    if (typeof raw === 'string') {
        const trimmed = raw.trimStart();
        const first = trimmed.charAt(0);
        if (first === '{' || first === '[') {
            try {
                cfg = JSON.parse(raw);
            } catch (e) {
                throw new Error(
                    `${label}: malformed JSON request config; ` +
                        `got: ${raw.slice(0, 50)}; ` +
                        `expected an object {url, method?, ...}`,
                );
            }
            if (!cfg || typeof cfg !== 'object' || Array.isArray(cfg)) {
                throw new Error(
                    `${label}: malformed JSON request config; ` +
                        `got: ${raw.slice(0, 50)}; ` +
                        `expected an object {url, method?, ...}`,
                );
            }
        } else {
            cfg = { url: raw };
        }
    }
    if (!cfg || typeof cfg !== 'object') {
        cfg = { url: '', method: default_method };
    }
    return {
        url: cfg.apply_base_path === true ? app_url(cfg.url || '') : (cfg.url || ''),
        method: String(cfg.method || default_method).toUpperCase(),
        credentials: cfg.credentials || 'same-origin',
        headers: cfg.headers || {},
        body: cfg.body,
        response: String(cfg.response || 'json').toLowerCase(),
        timeout_ms: cfg.timeout_ms || 0,
    };
}

function clone_headers(headers) {
    if (Array.isArray(headers)) {
        return headers.map((entry) => [entry[0], entry[1]]);
    }
    return { ...(headers || {}) };
}

function has_header(headers, name) {
    const needle = String(name).toLowerCase();
    if (Array.isArray(headers)) {
        return headers.some((entry) => String(entry[0]).toLowerCase() === needle);
    }
    return Object.keys(headers || {}).some((key) => key.toLowerCase() === needle);
}

function set_header(headers, name, value) {
    if (Array.isArray(headers)) {
        headers.push([name, value]);
    } else {
        headers[name] = value;
    }
}

function method_allows_body(method) {
    return method !== 'GET' && method !== 'HEAD';
}

function request_body_from_config(config) {
    if (config == null) return null;
    if (typeof config === 'object' && typeof config.kind === 'string') {
        const value = config.value ?? '';
        switch (config.kind) {
            case 'json':
                return { body: String(value), content_type: 'application/json' };
            case 'text':
                return { body: String(value), content_type: 'text/plain;charset=UTF-8' };
            case 'bytes_base64':
                return {
                    body: decode_base64_to_bytes(String(value)),
                    content_type: 'application/octet-stream',
                };
            case 'bytes_base64url':
                return {
                    body: decode_base64url_to_bytes(String(value)),
                    content_type: 'application/octet-stream',
                };
            default:
                throw new Error(`rsjs request body kind is not supported: ${config.kind}`);
        }
    }
    if (typeof config === 'object') {
        return {
            body: JSON.stringify(config, bigint_safe_replacer),
            content_type: 'application/json',
        };
    }
    return { body: config, content_type: null };
}

function decode_base64_to_bytes(value) {
    const binary = atob(value);
    const bytes = new Uint8Array(binary.length);
    for (let i = 0; i < binary.length; i += 1) {
        bytes[i] = binary.charCodeAt(i);
    }
    return bytes;
}

function decode_base64url_to_bytes(value) {
    let base64 = value.replace(/-/g, '+').replace(/_/g, '/');
    const pad = base64.length % 4;
    if (pad) base64 += '='.repeat(4 - pad);
    return decode_base64_to_bytes(base64);
}

function build_fetch_init(cfg, fallback_json_body) {
    const headers = clone_headers(cfg.headers);
    const init = {
        method: cfg.method,
        credentials: cfg.credentials,
        headers,
    };
    if (!method_allows_body(init.method)) {
        return init;
    }

    const configured = request_body_from_config(cfg.body);
    if (configured) {
        init.body = configured.body;
        if (configured.content_type && !has_header(headers, 'Content-Type')) {
            set_header(headers, 'Content-Type', configured.content_type);
        }
        return init;
    }

    if (fallback_json_body !== NO_REQUEST_BODY) {
        init.body = JSON.stringify(fallback_json_body, bigint_safe_replacer);
        if (!has_header(headers, 'Content-Type')) {
            set_header(headers, 'Content-Type', 'application/json');
        }
    }
    return init;
}

/**
 * Fetch `url` and pass the response to `consume`, all under one deadline.
 *
 * The `timeout_ms` deadline starts with the request and covers the headers
 * and the body read inside `consume`, so a response that stalls after its
 * headers still times out. A chunked reader calls the `restart_deadline`
 * argument when the headers arrive and after every chunk, which turns the
 * deadline into an inactivity limit: a slow but steady stream may outlast
 * `timeout_ms`, and a silent one may not.
 */
async function fetch_with_timeout(url, init, timeout_ms, external_signal, consume) {
    async function request(signal, restart_deadline) {
        const response = await fetch(url, signal ? { ...init, signal } : init);
        return consume(response, restart_deadline, signal);
    }
    if (!timeout_ms || typeof AbortController === 'undefined') {
        return request(external_signal, null);
    }

    const controller = new AbortController();
    const abort_from_external = () => {
        controller.abort(external_signal?.reason);
    };
    if (external_signal?.aborted) {
        abort_from_external();
    } else if (typeof external_signal?.addEventListener === 'function') {
        external_signal.addEventListener('abort', abort_from_external, {
            once: true,
        });
    }
    const expire = () => controller.abort();
    let timer = setTimeout(expire, timeout_ms);
    const restart_deadline = () => {
        clearTimeout(timer);
        timer = setTimeout(expire, timeout_ms);
    };
    try {
        return await request(controller.signal, restart_deadline);
    } finally {
        clearTimeout(timer);
        if (typeof external_signal?.removeEventListener === 'function') {
            external_signal.removeEventListener('abort', abort_from_external);
        }
    }
}

/**
 * Read a response body to its end and drop it.
 *
 * `response: 'empty'` ignores the body, but leaving it unread is visible.
 * Chromium reports a fetch whose empty body (a `204`, a `205`, or a
 * zero-length `200`) was never read as a canceled load. The request then
 * carries its successful status and still fails with `net::ERR_ABORTED` in
 * DevTools and in `requestfailed` listeners. Reading the body lets the load
 * finish.
 */
function discard_response_body(res, on_progress, on_activity) {
    return read_response_bytes_with_progress(res, on_progress, on_activity, false);
}

async function decode_response(res, kind) {
    switch (String(kind || 'json').toLowerCase()) {
        case 'empty':
            return discard_response_body(res);
        case 'bytes':
            return new Uint8Array(await res.arrayBuffer());
        case 'text':
            return await res.text();
        case 'json': {
            const text = await res.text();
            return text ? JSON.parse(text) : null;
        }
        default:
            throw new Error(`rsjs response decoder is not supported: ${kind}`);
    }
}

function parse_content_length(res) {
    const raw =
        res.headers && typeof res.headers.get === 'function'
            ? res.headers.get('content-length')
            : null;
    if (raw == null || raw === '') return null;
    const total = Number(raw);
    return Number.isFinite(total) && total >= 0 ? total : null;
}

async function read_response_bytes_with_progress(res, on_progress, on_activity, keep_bytes = true) {
    const total = parse_content_length(res);
    let loaded = 0;
    if (on_activity) on_activity();
    if (on_progress) on_progress(loaded, total);

    const reader =
        res.body && typeof res.body.getReader === 'function'
            ? res.body.getReader()
            : null;
    if (!reader) {
        const buffer = await res.arrayBuffer();
        if (on_progress) on_progress(buffer.byteLength, total);
        return keep_bytes ? new Uint8Array(buffer) : null;
    }

    const chunks = keep_bytes ? [] : null;
    try {
        for (;;) {
            const { done, value } = await reader.read();
            if (done) break;
            const chunk = value instanceof Uint8Array ? value : new Uint8Array(value || []);
            loaded += chunk.byteLength;
            chunks?.push(chunk);
            if (on_activity) on_activity();
            if (on_progress) on_progress(loaded, total);
        }
    } finally {
        if (typeof reader.releaseLock === 'function') {
            reader.releaseLock();
        }
    }

    if (!chunks) return null;
    const bytes = new Uint8Array(loaded);
    let offset = 0;
    for (const chunk of chunks) {
        bytes.set(chunk, offset);
        offset += chunk.byteLength;
    }
    return bytes;
}

function decode_response_bytes(bytes, kind) {
    switch (String(kind || 'json').toLowerCase()) {
        case 'empty':
            return null;
        case 'bytes':
            return bytes;
        case 'text':
            return new TextDecoder().decode(bytes);
        case 'json': {
            const text = new TextDecoder().decode(bytes);
            return text ? JSON.parse(text) : null;
        }
        default:
            throw new Error(`rsjs response decoder is not supported: ${kind}`);
    }
}

async function read_response_text_stream(res, on_text, on_progress, on_activity, signal) {
    const total = parse_content_length(res);
    let loaded = 0;
    let text = '';
    const decoder = new TextDecoder();
    if (on_activity) on_activity();
    if (on_progress) on_progress(loaded, total);
    if (on_text) on_text(text, loaded, total);

    const reader =
        res.body && typeof res.body.getReader === 'function'
            ? res.body.getReader()
            : null;
    if (!reader) {
        text = await res.text();
        if (on_progress || total !== null) loaded = new TextEncoder().encode(text).byteLength;
        if (on_text) on_text(text, loaded, total);
        if (on_progress) on_progress(loaded, total);
        return text;
    }

    const cancel = () => { reader.cancel().catch(() => {}); };
    signal?.addEventListener('abort', cancel, { once: true });
    try {
        for (;;) {
            signal?.throwIfAborted();
            const { done, value } = await reader.read();
            signal?.throwIfAborted();
            if (done) break;
            const chunk = value instanceof Uint8Array ? value : new Uint8Array(value || []);
            loaded += chunk.byteLength;
            if (on_activity) on_activity();
            text += decoder.decode(chunk, { stream: true });
            if (on_text) on_text(text, loaded, total);
            if (on_progress) on_progress(loaded, total);
        }
        const tail = decoder.decode();
        if (tail) {
            text += tail;
            if (on_text) on_text(text, loaded, total);
        }
    } finally {
        signal?.removeEventListener('abort', cancel);
        if (signal?.aborted) cancel();
        if (typeof reader.releaseLock === 'function') {
            reader.releaseLock();
        }
    }
    return text;
}

// `restart_deadline` is non-null only when the request has a deadline. The
// chunked `stream_text` and `download_progress` reads restart it on every
// chunk, and a buffered read keeps the total deadline.
async function read_query_response(res, cfg, options, hooks, restart_deadline) {
    if (!res.ok) {
        throw new Error(`rsjs query fetch failed: ${res.status}`);
    }
    try {
        hooks.revision?.(res);
    } catch (error) {
        res.body?.cancel?.().catch(() => {});
        throw error;
    }
    if (options.stream_text) {
        if (String(cfg.response || 'json').toLowerCase() !== 'text') {
            throw new Error(
                'rsjs query stream_text requires FetchRequest.response = ResponseKind::Text',
            );
        }
        return await read_response_text_stream(
            res,
            hooks.on_stream_text,
            hooks.on_progress,
            restart_deadline,
        );
    }
    if (options.download_progress) {
        if (String(cfg.response || 'json').toLowerCase() === 'empty') {
            return discard_response_body(res, hooks.on_progress, restart_deadline);
        }
        const bytes = await read_response_bytes_with_progress(
            res,
            hooks.on_progress,
            restart_deadline,
        );
        return decode_response_bytes(bytes, cfg.response);
    }
    return await decode_response(res, cfg.response);
}

function retry_delay(ms, signal) {
    return new Promise((resolve, reject) => {
        signal?.throwIfAborted();
        const timer = setTimeout(() => {
            signal?.removeEventListener('abort', abort);
            resolve();
        }, ms);
        function abort() {
            clearTimeout(timer);
            reject(signal.reason);
        }
        signal?.addEventListener('abort', abort, { once: true });
    });
}

/**
 * Run a fetch with the configured retry policy. Resolves to the
 * decoded response body on success, rejects (after the retry budget)
 * on failure.
 */
async function execute_fetch(fetcher, options, hooks) {
    options = options || {};
    hooks = hooks || {};
    const cfg = parse_request_config(fetcher, 'GET', 'rsjs.register_query');
    hooks.on_response_kind?.(cfg.response);
    let attempts = 0;
    const max = (options.retry_count || 0) + 1;
    let delay_ms = 250;
    while (attempts < max) {
        attempts += 1;
        try {
            const init = build_fetch_init(cfg, NO_REQUEST_BODY);
            return await fetch_with_timeout(cfg.url, init, cfg.timeout_ms, hooks.signal,
                (res, restart_deadline) =>
                    read_query_response(res, cfg, options, hooks, restart_deadline));
        } catch (e) {
            if (hooks.signal?.aborted) throw e;
            if (attempts >= max) throw e;
            await retry_delay(delay_ms, hooks.signal);
            // Exponential backoff capped at 30s.
            delay_ms = Math.min(delay_ms * 2, 30_000);
        }
    }
}

function reset_download_progress(entry) {
    if (!entry.options || !entry.options.download_progress) return;
    entry.download_loaded = 0;
    entry.download_total = null;
    entry.download_percent = 0;
}

function set_download_progress(entry, loaded, total) {
    entry.download_loaded = Number.isFinite(loaded) && loaded > 0 ? loaded : 0;
    entry.download_total = Number.isFinite(total) && total >= 0 ? total : null;
    entry.download_percent =
        entry.download_total && entry.download_total > 0
            ? Math.min(1, entry.download_loaded / entry.download_total)
            : 0;
    notify(entry);
}

function set_stream_text(entry, text) {
    // Wait for actual text before replacing a cached value. An empty
    // response still commits at EOF. A failure before the first chunk keeps data.
    if (!text && entry.data !== undefined) return;
    entry.data = String(text ?? '');
    notify(entry);
}

function claim_client_query_entry(entry) {
    // Once browser work has touched this cache slot, asynchronously arriving
    // SSR fragments may still improve the page-level seed registry for future
    // consumers but must not roll this live entry backward.
    entry._rsjs_seed_rank = null;
}

/**
 * Mark a request promise whose failure the runtime has already recorded.
 *
 * A failed query or mutation request is stored in entry state and announced
 * to subscribers, so an island reads it through `status()` / `error()`. The
 * same request is also handed back as a promise, and most callers discard it:
 * a generated event handler lowers `query.refetch()` and `mutation.run(arg)`
 * to bare statements, and policy refetches have no caller at all. A discarded
 * rejecting promise makes the browser report the recorded failure a second
 * time, as `Uncaught (in promise)` plus an `unhandledrejection` event.
 *
 * A no-op handler on the promise itself marks it handled without consuming
 * the rejection. A caller that awaits or chains the promise still receives
 * the error, and a chain the caller leaves without a rejection handler is
 * still reported as that caller's own unhandled rejection.
 *
 * Pass only a promise whose every rejection is recorded in state, or belongs
 * to a disposed page generation or a request replaced by a later write.
 */
function mark_failure_recorded(promise) {
    promise.catch(() => {});
    return promise;
}

/**
 * Begin (or join) a fetch for `entry`. Returns the in-flight
 * promise so callers can await completion if they want to.
 */
function refetch(entry, trailing = false) {
    if (entry.in_flight) return entry.in_flight;
    if (entry.disposed || entry.generation !== QUERY_GENERATION) {
        return Promise.reject(
            new Error(
                'rsjs/query-disposed: this query handle belongs to a disposed page generation',
            ),
        );
    }
    if (entry.fetch_semantics === null) {
        return Promise.reject(
            new Error(
                'rsjs/query-unregistered: this cache entry has no fetch specification',
            ),
        );
    }
    // Claim the entry before starting I/O. Even a failed first read must
    // outrank any late SSR seed that arrives during or after this request.
    claim_client_query_entry(entry);
    const generation = entry.generation;
    const controller =
        typeof AbortController === 'undefined' ? null : new AbortController();
    entry.in_flight_controller = controller;
    const had_data = entry.data !== undefined;
    const before = entry.revision;
    // A local write has no server revision. Even after its optimistic
    // owner goes away, an earlier request cannot establish freshness.
    const version = entry.write_version;
    const catching_up = entry.is_stale;
    let revision = null;
    const older_response = () => entry.revision !== null && (revision === null || revision < entry.revision);
    const can_stream = () => !entry.disposed && entry.in_flight === request &&
        entry.write_version === version && !entry.optimistic_write && !older_response();
    entry.status = had_data ? 'refetching' : 'loading';
    reset_download_progress(entry);
    const streaming = entry.options.stream_text;
    if (streaming && !had_data) entry.data = '';
    const request = execute_fetch(
        entry.fetcher,
        entry.options,
        {
            on_response_kind: kind => { entry.response_kind = kind; },
            revision: (response) => {
                revision = null;
                if (!entry.sources && entry.revision === null) return;
                const value = response.headers?.get?.('x-proa-revision');
                revision = value == null ? null : parse_revision(value);
                if (before !== null && revision === null) {
                    throw new Error('rsjs: a versioned query needs an X-Proa-Revision response header');
                }
            },
            on_progress:
                entry.options && entry.options.download_progress
                    ? (loaded, total) => { if (can_stream()) set_download_progress(entry, loaded, total); }
                    : null,
            on_stream_text:
                streaming
                    ? (text) => { if (can_stream()) set_stream_text(entry, text); }
                    : null,
            signal: controller?.signal,
        },
    ).then(
        (data) => {
            if (entry.disposed || generation !== QUERY_GENERATION || entry.in_flight !== request) {
                return data;
            }
            if (entry.write_version !== version) {
                // A push after the last local write has already replaced it.
                // Prefer a strictly newer server revision, but keep the
                // catch-up policy since neither revision proves write order.
                if (!entry.optimistic_write && entry.snapshot_version === entry.write_version &&
                    revision !== null && revision > entry.revision) {
                    accept_snapshot(entry, data, revision);
                }
                finish_fetch(entry, version, trailing);
                return entry.data;
            }
            const superseded = older_response();
            // An optimistic writer still owns the value until it commits or rolls back.
            if (superseded || entry.optimistic_write) {
                if (!superseded) {
                    // Save the latest complete response for rollback. This
                    // includes empty text and replaces any streamed prefix.
                    let first = entry.optimistic_write;
                    // A confirmed edit is a rollback boundary. The version
                    // check above ensures this GET started after it committed.
                    while (first.previous && first.previous.confirmed_at_fetch_count === undefined) {
                        first = first.previous;
                    }
                    first.before.data = data;
                    first.before.data_updated_at = Date.now();
                    first.before.seeded_at = null;
                    first.before.reset_pending = false;
                    // Remember the server revision even while the draft is
                    // visible, so an older GET cannot replace this fallback.
                    entry.revision = revision;
                    entry.snapshot_version = version;
                }
                entry.status = entry.data === undefined ? 'idle' : 'success';
                entry.error = undefined;
                // A newer snapshot covers an older response unless a local
                // write has replaced that snapshot and still needs validation.
                entry.is_stale = entry.data === undefined || !!entry.optimistic_write ||
                    entry.snapshot_version !== version;
            } else {
                accept_snapshot(entry, data, revision);
            }
            finish_fetch(entry, version, trailing);
            return entry.data;
        },
        (error) => {
            if (!entry.disposed && generation === QUERY_GENERATION && entry.in_flight === request) {
                // A delayed push can precede the write that prompted this
                // catch-up. Retain its value but expose the failed recovery.
                if (entry.write_version === version && (catching_up || entry.revision === before)) {
                    if (catching_up) entry.is_stale = true;
                    entry.error = error;
                    entry.status = 'error';
                    entry.error_updated_at = Date.now();
                }
                finish_fetch(entry, version, trailing);
            }
            throw error;
        },
    );
    entry.in_flight = mark_failure_recorded(request);
    notify(entry);
    return request;
}

function accept_snapshot(entry, data, revision) {
    claim_client_query_entry(entry);
    entry.optimistic_write = undefined;
    entry.data = data;
    entry.revision = revision;
    entry.snapshot_version = entry.write_version;
    entry.error = undefined;
    entry.status = 'success';
    entry.is_stale = false;
    entry.data_updated_at = Date.now();
    entry.seeded_at = null;
    entry.reset_pending = false;
}

function finish_fetch(entry, version, trailing) {
    entry.fetch_count += 1;
    entry.in_flight = null;
    entry.in_flight_controller = null;
    const replaced = version !== entry.write_version;
    if (replaced && (entry.status === 'loading' || entry.status === 'refetching')) {
        entry.error = undefined;
        entry.status = entry.data === undefined ? 'idle' : 'success';
    }
    // A subscriber can echo values asynchronously or between two keys.
    // Limit a write to one automatic trailing read. A second conflict
    // remains stale for the next subscription, poll or explicit request.
    // Explicit invalidations still schedule their own catch-up.
    const again = entry.refresh_after_fetch || (replaced && !trailing);
    entry.refresh_after_fetch = false;
    if (again || replaced) entry.is_stale = true;
    notify(entry);
    if (again && !entry.optimistic_write && entry.is_stale && entry.subscribers.size > 0) {
        refetch_in_background(entry, replaced);
    }
}

/**
 * Mark an entry stale; schedule a refetch on the next read or
 * subscriber registration. M8 collapses the simple "invalidate"
 * model into "mark stale + refetch immediately if any subscribers
 * exist." Mutations (M9) flow through the same hook.
 */
function mark_stale(entry) {
    claim_client_query_entry(entry);
    entry.is_stale = true;
    // Joining the current request can lose a write committed after it started.
    // Coalesce a burst into a single trailing read, even on failure.
    if (entry.in_flight) entry.refresh_after_fetch = true;
}

function invalidate(entry) {
    mark_stale(entry);
    if (entry.fetch_semantics !== null && entry.subscribers.size > 0) {
        refetch_in_background(entry);
    }
}

function observer_is_stale(entry, observer, on_resume = false) {
    if (entry.is_stale || entry.reset_pending) return true;
    // A read started before a disconnect can still finish during backoff.
    // It cannot certify that this observer has caught up with the stream.
    const endpoint = observer?.options?.sse;
    if (endpoint && LIVE_SOURCES.get(endpoint)?.failures) return true;
    const stale_ms = observer?.options?.stale_time_ms;
    const updated_at = entry.seeded_at ?? entry.data_updated_at;
    if (stale_ms == null || updated_at === null) return false;
    // At the default zero window, preserve SSR state across bindings and
    // sibling mounts. Opted-in focus and online events may refetch immediately.
    if (entry.seeded_at !== null && stale_ms === 0) return on_resume;
    return Date.now() - updated_at >= stale_ms;
}

function observer_needs_fetch(entry, observer) {
    return entry.data === undefined || observer_is_stale(entry, observer);
}

/**
 * Policy-driven refetches (interval, focus, reconnect, invalidation, rebind)
 * have no caller to report to. `refetch` already marks a started request as
 * handled. This also covers the rejections it returns without starting one,
 * for a disposed or unregistered entry, so no policy path can raise an
 * unhandled promise rejection. Explicit `handle.refetch()` calls keep those
 * rejections loud, because nothing in handle state records them.
 */
function refetch_in_background(entry, trailing = false) {
    const request = refetch(entry, trailing);
    if (request && typeof request.catch === 'function') {
        request.catch(() => {});
    }
    return request;
}

function refetch_stale_if_observed(entry, observer) {
    if (
        entry.fetch_semantics !== null &&
        entry.subscribers.size > 0 &&
        observer.subscribers.size > 0 &&
        observer.entry === entry &&
        observer_needs_fetch(entry, observer)
    ) {
        refetch_in_background(entry);
    }
}

function active_query_observers(entry) {
    return Array.from(entry.active_observers).filter(
        (observer) =>
            observer.entry === entry &&
            !observer.disposed &&
            observer.subscribers.size > 0,
    );
}

// One native EventSource per resolved endpoint in this page generation.
// Only observed entries explicitly subscribed to that endpoint are eligible.
const LIVE_SOURCES = new Map();

function live_url({ path, apply_base_path }) {
    const url = new URL(apply_base_path ? app_url(path) : path, location.origin);
    if (!path.startsWith('/') || path.startsWith('//') || /[\\#\x00-\x1f]/.test(path) ||
        url.origin !== location.origin) {
        throw new Error('rsjs: expected a same-origin SSE path');
    }
    return url.href;
}

function parse_revision(value) {
    if (typeof value !== 'string' || !/^(0|[1-9]\d{0,19})$/.test(value)) {
        throw new Error('rsjs: invalid query revision');
    }
    const revision = BigInt(value);
    if (revision > 18446744073709551615n) throw new Error('rsjs: query revision exceeds u64');
    return revision;
}

function valid_key(key) {
    return Array.isArray(key) && key.length > 0 && key.every(
        part => typeof part === 'boolean' || typeof part === 'string' ||
            Number.isSafeInteger(part),
    );
}

function live_event(pool, event) {
    const { type } = event;
    if (event.origin && event.origin !== location.origin) return;
    if (type === 'open' || type === 'resync') {
        for (const entry of [...pool.entries]) {
            if (pool.entries.has(entry)) invalidate(entry);
        }
        return;
    }
    let frame;
    let revision;
    try {
        frame = JSON.parse(event.data);
        if (type === 'set') {
            if (!valid_key(frame?.key) || !has_own(frame, 'data')) return;
            revision = parse_revision(frame.revision);
        } else if (!valid_key(frame)) return;
    } catch {
        return; // A bad frame must never turn into a wildcard invalidation.
    }
    for (const entry of [...pool.entries]) {
        if (!pool.entries.has(entry)) continue;
        const key = Array.isArray(entry._raw_key) ? entry._raw_key : [entry._raw_key];
        if (type === 'set') {
            // Use the same structural integer equality as prefix invalidation.
            // A shared field may hydrate as 42n while the event carries 42.
            if (entry.response_kind !== 'json' || !key_eq(frame.key, key) ||
                (entry.revision !== null && revision <= entry.revision)) continue;
            const catching_up = entry.in_flight && entry.is_stale;
            accept_snapshot(entry, frame.data, revision);
            if (catching_up) entry.is_stale = true;
            notify(entry);
        } else if (any_prefix_matches([frame], key)) {
            invalidate(entry);
        }
    }
}

function connect_source(pool) {
    if (LIVE_SOURCES.get(pool.url) !== pool || pool.source) return;
    clearTimeout(pool.retry);
    pool.retry = null;
    let source;
    try {
        source = new EventSource(pool.url);
    } catch (error) {
        // Policy can disable EventSource without disabling ordinary fetch.
        console.warn('rsjs: live query connection unavailable', error);
        return;
    }
    pool.source = source;
    const current = () => pool.source === source && LIVE_SOURCES.get(pool.url) === pool;
    for (const type of ['open', 'invalidate', 'set', 'resync']) {
        source.addEventListener(type, event => {
            if (!current()) return;
            if (type === 'open') pool.failures = 0;
            live_event(pool, event);
        });
    }
    source.addEventListener('error', () => {
        // CONNECTING means the browser still owns the retry. A proxy's 503
        // can instead leave the source CLOSED. EventSource hides the status,
        // so bound retries even for a permanent denial or an intentional 204.
        if (!current() || source.readyState !== EventSource.CLOSED) return;
        pool.source = null;
        source.close();
        if (pool.failures < 7) {
            const delay = Math.min(60_000, 1000 * 2 ** pool.failures++);
            pool.retry = setTimeout(() => connect_source(pool), delay * (0.8 + 0.2 * Math.random()));
        }
        // Don't schedule a GET until open. A successful reconnect always
        // reads a snapshot, including when several observers share this key.
        for (const entry of [...pool.entries]) {
            if (!pool.entries.has(entry) || entry.is_stale) continue;
            entry.is_stale = true;
            notify(entry);
        }
    });
}

function update_sources(entry, observers) {
    if (!entry.sources && !observers.some(o => o.options.sse)) return;
    const urls = new Set(observers.map(o => o.options.sse).filter(Boolean));
    for (const pool of entry.sources || []) {
        if (urls.has(pool.url)) continue;
        entry.sources.delete(pool);
        pool.entries.delete(entry);
        if (!pool.entries.size) {
            LIVE_SOURCES.delete(pool.url);
            clearTimeout(pool.retry);
            pool.source?.close();
            globalThis.removeEventListener?.('online', pool.resume);
            globalThis.removeEventListener?.('focus', pool.resume);
        }
    }
    for (const url of urls) {
        let pool = LIVE_SOURCES.get(url);
        if (!pool) {
            if (typeof EventSource === 'undefined') continue;
            pool = { url, source: null, entries: new Set(), failures: 0, retry: null };
            pool.resume = () => {
                if (pool.source) return;
                pool.failures = 0;
                connect_source(pool);
            };
            LIVE_SOURCES.set(url, pool);
            globalThis.addEventListener?.('online', pool.resume);
            globalThis.addEventListener?.('focus', pool.resume);
        }
        if (!pool.entries.has(entry) || pool.retry === null) pool.resume();
        if (pool.entries.has(entry)) continue;
        (entry.sources ??= new Set()).add(pool);
        pool.entries.add(entry);
        // A late-hydrating island or a rebound key may have missed a frame.
        // The caller starts the read after the observer handoff is complete.
        if (pool.source && pool.source.readyState === EventSource.OPEN) mark_stale(entry);
    }
    if (!entry.sources?.size) entry.sources = null;
}

function stop_query_entry_policy(entry) {
    update_sources(entry, []);
    if (entry.policy_interval_handle != null) {
        clearInterval(entry.policy_interval_handle);
        entry.policy_interval_handle = null;
    }
    entry.policy_interval_ms = null;
    if (entry.policy_focus_listener != null) {
        if (
            entry.policy_focus_target != null &&
            typeof entry.policy_focus_target.removeEventListener === 'function'
        ) {
            entry.policy_focus_target.removeEventListener(
                'focus',
                entry.policy_focus_listener,
            );
        }
        entry.policy_focus_listener = null;
        entry.policy_focus_target = null;
    }
    if (entry.policy_reconnect_listener != null) {
        if (
            entry.policy_reconnect_target != null &&
            typeof entry.policy_reconnect_target.removeEventListener === 'function'
        ) {
            entry.policy_reconnect_target.removeEventListener(
                'online',
                entry.policy_reconnect_listener,
            );
        }
        entry.policy_reconnect_listener = null;
        entry.policy_reconnect_target = null;
    }
}

/**
 * Combine active observer policy without choosing a declaration-order winner.
 * One entry timer uses the minimum positive interval. Focus and reconnect each
 * use one listener and refetch when the union of enabled observers contains a
 * stale observer.
 */
function recompute_query_entry_policy(entry) {
    const observers = active_query_observers(entry);
    if (
        entry.disposed ||
        entry.fetch_semantics === null ||
        observers.length === 0
    ) {
        stop_query_entry_policy(entry);
        return;
    }

    update_sources(entry, observers);
    const intervals = observers
        .map((observer) => observer.options.interval_ms)
        .filter((interval) => interval != null && interval > 0);
    const minimum_interval =
        intervals.length === 0 ? null : Math.min(...intervals);
    if (minimum_interval !== entry.policy_interval_ms) {
        if (entry.policy_interval_handle != null) {
            clearInterval(entry.policy_interval_handle);
            entry.policy_interval_handle = null;
        }
        entry.policy_interval_ms = minimum_interval;
        if (minimum_interval != null) {
            entry.policy_interval_handle = setInterval(() => {
                if (
                    entry.disposed ||
                    entry.in_flight ||
                    active_query_observers(entry).length === 0
                ) {
                    return;
                }
                refetch_in_background(entry);
            }, minimum_interval);
        }
    }

    const focus_enabled = observers.some(
        (observer) => observer.options.refetch_on_focus,
    );
    if (
        focus_enabled &&
        entry.policy_focus_listener == null &&
        typeof window !== 'undefined' &&
        typeof window.addEventListener === 'function'
    ) {
        entry.policy_focus_target = window;
        entry.policy_focus_listener = () => {
            const should_refetch = active_query_observers(entry).some(
                (observer) =>
                    observer.options.refetch_on_focus &&
                    observer_is_stale(entry, observer, true),
            );
            if (should_refetch) refetch_in_background(entry);
        };
        entry.policy_focus_target.addEventListener(
            'focus',
            entry.policy_focus_listener,
        );
    } else if (!focus_enabled && entry.policy_focus_listener != null) {
        entry.policy_focus_target?.removeEventListener(
            'focus',
            entry.policy_focus_listener,
        );
        entry.policy_focus_listener = null;
        entry.policy_focus_target = null;
    }

    const reconnect_enabled = observers.some(
        (observer) => observer.options.refetch_on_reconnect,
    );
    if (
        reconnect_enabled &&
        entry.policy_reconnect_listener == null &&
        typeof window !== 'undefined' &&
        typeof window.addEventListener === 'function'
    ) {
        entry.policy_reconnect_target = window;
        entry.policy_reconnect_listener = () => {
            const should_refetch = active_query_observers(entry).some(
                (observer) =>
                    observer.options.refetch_on_reconnect &&
                    observer_is_stale(entry, observer, true),
            );
            if (should_refetch) refetch_in_background(entry);
        };
        entry.policy_reconnect_target.addEventListener(
            'online',
            entry.policy_reconnect_listener,
        );
    } else if (
        !reconnect_enabled &&
        entry.policy_reconnect_listener != null
    ) {
        entry.policy_reconnect_target?.removeEventListener(
            'online',
            entry.policy_reconnect_listener,
        );
        entry.policy_reconnect_listener = null;
        entry.policy_reconnect_target = null;
    }
}

// ---------------------------------------------------------------------------
// Per-island registration (called by emit_js output)
// ---------------------------------------------------------------------------

/**
 * Register an island-declared query. Looks up (or creates) the
 * shared cache entry, seeds it from the page-level query table by
 * structural key, creates one observer with the configured scheduling
 * policy, and returns a typed handle the island's bindings read from.
 * Active handles contribute to one entry-level scheduler; final observer
 * removal stops scheduling without discarding the generation-local cache.
 * Runtime-initialized queries may carry only their effective structural key
 * in the adjacent blob when the key depends on server locals that static
 * island JS cannot evaluate; older blobs that still carry full data remain a
 * fallback.
 *
 * Multiple islands declaring the same key share one entry and in-flight
 * fetch. Request/retry/decoder semantics must agree. Freshness, interval,
 * focus, and reconnect behavior are observer-local and may differ between
 * handles.
 */
function resolve_query_registration(
    { island, query_id, key, fetcher, options, root, live_key = false },
    rebinding = false,
) {
    if (!root) {
        seed_dehydrated_state();
    }

    if (rebinding && key == null) {
        throw new Error(
            'rsjs/query-rebind-key: a live query rebind requires its current structural key',
        );
    }

    // The declared and effective keys share one DOM discovery pass.
    seed_page_query_table();
    const static_seed = page_dehydrated_seed_for_key(key);
    const static_initial = static_seed?.state;
    // Adjacent dehydration describes only the SSR key. A live rebind must
    // never move that seed to a different identity.
    const adjacent_initial = rebinding
        ? undefined
        : dehydrated_state_for(island, query_id, root);
    // A late-hydrating live query may already evaluate to a key different
    // from the adjacent SSR locator. Preserve that SSR value under its
    // original identity, but never attach the current request snapshot to
    // the old entry. The generated live registration binds directly to
    // `key`; its immediate watcher then becomes a same-key no-op unless the
    // dependency changes during initialization.
    if (
        live_key &&
        !rebinding &&
        adjacent_initial &&
        adjacent_initial.key !== undefined
    ) {
        install_page_query_seed(
            adjacent_initial.key,
            adjacent_initial,
            normalized_seed_rank(adjacent_initial.rank, adjacent_initial),
        );
    }
    const locator = static_initial || (live_key ? undefined : adjacent_initial);
    const effective_key = rebinding || live_key
        ? key
        : locator && locator.key !== undefined
          ? decode_wire_key(locator.key)
          : key;
    const initial_seed = page_dehydrated_seed_for_key(effective_key) || static_seed;
    const initial = initial_seed?.state || (live_key ? undefined : adjacent_initial);
    const skey = stringify_key(effective_key);
    const fetch_options = query_fetch_options(options);
    const observer_options = query_observer_options(options);
    const fetch_semantics = query_fetch_semantics(fetcher, fetch_options);
    let entry = CACHE.get(skey);
    if (entry && entry.fetch_semantics !== null) {
        // One cache identity has one request/decoder contract. Scheduling
        // options are intentionally excluded: every observer owns those.
        if (!shallow_eq_options(entry.fetch_semantics, fetch_semantics)) {
            throw new Error(
                `rsjs.query: key ${skey} has incompatible fetch semantics. ` +
                    `Observers may vary stale_time_ms, interval_ms, ` +
                    `refetch_on_focus, and refetch_on_reconnect, but a shared ` +
                    `key must use one fetcher/retry/decoder contract.`,
            );
        }
    }
    // Split "create if missing" from "install if no fetcher yet" so a
    // stub entry created by an earlier `rsjs.query(key)` call (cross-
    // framework consumer running before our register_query) gets
    // upgraded with the fetcher / options / dehydrated seed instead of
    // staying permanently unfetchable. Mirrors the mutation path in
    // register_mutation below.
    if (!entry) {
        entry = make_entry(undefined);
        // Stash the raw structural key so M9's invalidation walker
        // can prefix-match without re-parsing the stringified form.
        entry._raw_key = effective_key;
        CACHE.set(skey, entry);
    }
    entry._raw_key ??= effective_key;
    if (entry.fetch_semantics === null) {
        // Pull the dehydrated state for this (island, query_id) and
        // seed any fields the stub entry didn't already populate. We
        // only overwrite when the stub has nothing useful: a real
        // value (set via `set_data` before registration, say) wins
        // over the SSR snapshot.
        if (initial_seed !== undefined) {
            reconcile_ranked_ssr_seed(skey, initial_seed);
        } else if (initial !== undefined) {
            const seeded = entry.data === undefined && initial.data !== undefined;
            if (seeded) {
                entry.optimistic_write = undefined;
                entry.data = initial.data;
                entry.status = 'success';
                entry.fetch_count = 1;
                entry.is_stale ||= Boolean(initial.is_stale);
                entry.data_updated_at = initial.data_updated_at || null;
                entry.seeded_at = entry.data_updated_at ? null : Date.now();
            }
            if (!entry.error_updated_at && initial.error_updated_at) {
                entry.error_updated_at = initial.error_updated_at;
            }
            // Round-3 review #1: a stub entry created by an earlier
            // `rsjs.query(key).subscribe(cb)` call has subscribers
            // attached before this registration ran. Notify them so
            // the seed value lands instead of waiting for the next
            // refetch / mutation.
            if (seeded && entry.subscribers.size > 0) {
                notify(entry);
            }
        }
        entry.fetcher = fetcher;
        entry.options = fetch_options;
        entry.fetch_semantics = fetch_semantics;
        entry.response_kind = fetch_semantics.fetcher.response;

        for (const observer of entry.active_observers) {
            refetch_stale_if_observed(entry, observer);
        }
        recompute_query_entry_policy(entry);
        // `stale_time_ms` is computed on demand in `is_stale()` (see
        // make_handle below) rather than via a one-shot setTimeout at
        // registration. The earlier timer-based approach failed to
        // re-arm: after firing once, `entry.is_stale` stayed true
        // forever and subsequent refetches (which reset is_stale to
        // false) were not retracked. The on-demand model compares
        // the age of the current data against the threshold
        // every read, so it naturally re-arms after every successful
        // refetch.
    }

    return { entry, observer_options };
}

export function register_query(options) {
    const { entry, observer_options } = resolve_query_registration(options);
    return make_handle(entry, observer_options);
}

/**
 * Build the typed accessor surface for an observer. Accessors resolve its
 * mutable current entry so a live-key rebind does not replace the handle.
 */
function make_handle(entry, options) {
    // Generated registrations have an explicit disposal contract. A public
    // handle is owned by its caller, so snapshot reads need no strong link
    // from the cache, and the last unsubscribe releases that link again.
    const observer = {
        entry,
        registered: options !== undefined,
        options: options ?? query_observer_options(),
        subscribers: new Set(),
        disposed: false,
    };
    if (observer.registered) entry.observers.add(observer);
    const handle = {
        data: () => read().data,
        status: () => read().status,
        is_loading: () => read().status === 'loading',
        is_success: () => read().status === 'success',
        is_error: () => read().status === 'error',
        is_refetching: () => read().status === 'refetching',
        // Staleness is computed on demand: an entry is stale if its
        // `is_stale` flag has been imperatively set (e.g. via
        // `invalidate()`), or if its `stale_time_ms` policy threshold
        // has elapsed since the last successful fetch. Computing this
        // on every read (rather than via a one-shot timer) means the
        // staleness window naturally re-arms after every refetch.
        is_stale: () => observer_is_stale(read(), observer),
        error: () => read().error,
        data_updated_at: () => read().data_updated_at ?? 0,
        error_updated_at: () => read().error_updated_at,
        fetch_count: () => read().fetch_count,
        download_loaded: () => read().download_loaded,
        download_total: () => read().download_total,
        download_percent: () => read().download_percent,
        // Imperative actions (M8). Mutations land in M9.
        refetch: () => refetch(observer.entry),
        invalidate: () => invalidate(observer.entry),
        // Subscription surface used by bind_text / bind_conditional
        // and by cross-framework consumers.
        subscribe: (cb) => {
            if (observer.disposed || observer.entry.disposed) {
                throw new Error(
                    'rsjs/query-disposed: cannot subscribe a handle from a disposed page generation',
                );
            }
            let active = true;
            const subscription = (value) => {
                if (!active || observer.disposed) return;
                // Both ordinary notifications and a live key move deliver a
                // snapshot here. An equal, synchronous echo is not a write.
                // Capture the entry because cb can move the handle again.
                const source = observer.entry;
                const previous = source.notifying;
                source.notifying = true;
                try {
                    cb(value);
                } finally {
                    source.notifying = previous;
                }
            };
            const current_entry = observer.entry;
            current_entry.observers.add(observer);
            current_entry.subscribers.add(subscription);
            observer.subscribers.add(subscription);
            current_entry.active_observers.add(observer);
            recompute_query_entry_policy(current_entry);
            refetch_stale_if_observed(current_entry, observer);
            return () => {
                if (!active) return;
                active = false;
                const subscribed_entry = observer.entry;
                subscribed_entry.subscribers.delete(subscription);
                observer.subscribers.delete(subscription);
                if (observer.subscribers.size === 0) {
                    subscribed_entry.active_observers.delete(observer);
                    if (!observer.registered) subscribed_entry.observers.delete(observer);
                }
                recompute_query_entry_policy(subscribed_entry);
            };
        },
        getSnapshot: () => read().data,
    };
    // Only a generated live key installs this hook. Other query handles
    // remain independent of the core scheduler.
    function read() {
        handle.__rsjs_before_read?.();
        return observer.entry;
    }
    QUERY_HANDLE_OBSERVERS.set(handle, observer);
    return handle;
}

/**
 * Dispose one query registration observer without evicting its page-scoped
 * cache entry.
 *
 * Generated component fragments call this when their mounted instance leaves
 * a reactive subtree. Every subscription owned by the handle is removed from
 * its current entry, observer-local policy is recomputed, and later
 * subscribe/rebind attempts fail through the ordinary disposed-handle checks.
 * Cache data and in-flight work remain available to other observers until the
 * page-generation disposer runs.
 *
 * Returns true only for the first disposal. Keeping the WeakMap record makes a
 * repeated call, including one after page teardown, an idempotent false.
 */
export function dispose_query(handle) {
    const observer = QUERY_HANDLE_OBSERVERS.get(handle);
    if (!observer) {
        throw new TypeError(
            'rsjs/query-dispose-handle: dispose_query requires a query handle from this runtime',
        );
    }
    if (observer.disposed || observer.entry.disposed) {
        return false;
    }

    observer.disposed = true;
    const entry = observer.entry;
    entry.active_observers.delete(observer);
    entry.observers.delete(observer);
    for (const subscription of observer.subscribers) {
        entry.subscribers.delete(subscription);
    }
    observer.subscribers.clear();
    recompute_query_entry_policy(entry);
    return true;
}

/**
 * Rebind a generated live-query handle to a newly evaluated structural key.
 * The handle object remains stable. Existing subscriptions move atomically,
 * old in-flight work remains owned by the old cache entry, and every
 * imperative method resolves the observer's current entry at call time.
 *
 * This is an internal compiler/runtime primitive. Generated code is
 * responsible for coalescing synchronous dependency writes before calling it.
 */
export function rebind_query(handle, options) {
    const observer = QUERY_HANDLE_OBSERVERS.get(handle);
    if (!observer || observer.disposed || observer.entry.disposed) {
        throw new Error(
            'rsjs/query-rebind-handle: rebind_query requires a live query handle from this page generation',
        );
    }

    const { entry: next_entry, observer_options } =
        resolve_query_registration(options, true);
    const previous_entry = observer.entry;
    observer.options = observer_options;
    if (next_entry === previous_entry) {
        recompute_query_entry_policy(previous_entry);
        // A generated watcher checks even a failed dependency on the
        // inactive side of a branch. Re-evaluating an identical key is
        // not a freshness trigger. Keep explicit rebind policy intact.
        if (!options.live_key || !handle.__rsjs_before_read) {
            refetch_stale_if_observed(previous_entry, observer);
        }
        return false;
    }

    const active = observer.subscribers.size > 0;
    if (active && observer_options.sse) {
        // Acquire the destination before releasing the old key. A shared
        // connection stays open, and the catch-up read can join the one below.
        update_sources(next_entry, [...active_query_observers(next_entry), observer]);
    }
    previous_entry.active_observers.delete(observer);
    previous_entry.observers.delete(observer);
    for (const subscription of observer.subscribers) {
        previous_entry.subscribers.delete(subscription);
    }
    recompute_query_entry_policy(previous_entry);

    observer.entry = next_entry;
    if (observer.registered || active) next_entry.observers.add(observer);
    if (active && observer_needs_fetch(next_entry, observer)) {
        // Start/join before attaching the moved callbacks. Existing observers
        // see the entry transition; the moved observer receives one explicit
        // notification for the identity change below.
        refetch_in_background(next_entry);
    }
    // A notification to an existing observer can synchronously detach or
    // rebind this handle. Do not put a disposed observer back into the pool.
    if (observer.disposed || observer.entry !== next_entry) return false;
    for (const subscription of observer.subscribers) {
        next_entry.subscribers.add(subscription);
    }
    if (observer.subscribers.size) next_entry.active_observers.add(observer);
    recompute_query_entry_policy(next_entry);

    if (active) notify(next_entry, observer.subscribers);
    return true;
}

/**
 * Dispose the complete page-generation query/mutation registry.
 *
 * Cache entries deliberately survive the departure of their final observer so
 * a later owner in the same page generation can reuse data and an already
 * started request may still populate that entry. This explicit generation
 * boundary is the deterministic retention/GC point: it cancels scheduling and
 * reads and streaming mutations, invalidates handles, and clears page-owned state.
 * Ordinary writes finish independently of the next page's cache.
 */
export function dispose_page_query_state() {
    QUERY_GENERATION += 1;
    for (const entry of CACHE.values()) {
        entry.disposed = true;
        stop_query_entry_policy(entry);
        if (entry.in_flight_controller != null) {
            entry.in_flight_controller.abort();
            entry.in_flight_controller = null;
        }
        for (const observer of entry.observers) {
            observer.disposed = true;
            observer.subscribers.clear();
        }
        entry.observers.clear();
        entry.active_observers.clear();
        entry.subscribers.clear();
        entry.in_flight = null;
    }
    CACHE.clear();
    PAGE_DEHYDRATED.clear();
    DEHYDRATED.clear();
    MUTATION_METADATA.clear();
    forget_page_seed_scan();
    PAGE_DEHYDRATED_TABLE_SOURCES = new WeakMap();
    initial_page_table = null;

    for (const entry of MUTATIONS.values()) {
        entry.subscribers.clear();
        if (entry.streaming) entry.controller?.abort();
    }
    MUTATIONS.clear();
}

// ---------------------------------------------------------------------------
// Cross-framework public API
// ---------------------------------------------------------------------------

/**
 * Public typed surface for cross-framework consumers (React via
 * useSyncExternalStore, Vue, Svelte, vanilla). See PLAN § Cross-
 * framework interop.
 *
 * Stability: this is an M8 stable public contract; breaking it
 * requires a major version bump.
 */
export const rsjs = {
    /** Look up (or create-if-missing) a handle for the given key. */
    query(key) {
        seed_dehydrated_state();
        seed_page_query_table();
        const initial_seed = page_dehydrated_seed_for_key(key);
        const skey = stringify_key(key);
        let entry = CACHE.get(skey);
        if (!entry) {
            entry = make_entry(undefined);
            // Round-3 review #2: stash the raw structural key so the
            // M9 invalidation walker can prefix-match without
            // reparsing. Mirrors register_query / register_mutation.
            entry._raw_key = key;
            CACHE.set(skey, entry);
            if (initial_seed !== undefined) {
                reconcile_ranked_ssr_seed(skey, initial_seed);
            }
        }
        // A failed speculative insert must leave this page-scoped slot
        // reachable by a handle that has yet to subscribe.
        entry.public_lookup = true;
        return make_handle(entry);
    },

    // Projection helpers used by emit_js's lowering. Exposed on the
    // public namespace so consumers writing custom JS can reuse the
    // same shape-tolerant primitives (e.g. when bridging through
    // useSyncExternalStore).

    /**
     * Walk `target` along `path` (an array of segments). Returns
     * `null` on any null/undefined / missing-key step.
     */
    __project(target, path) {
        let v = target;
        for (const seg of path) {
            if (v == null) return null;
            v = v[seg];
        }
        return v ?? null;
    },

    /**
     * Cast helpers: each returns the projected value if and only if
     * its JS shape matches the asserted type. Otherwise returns the
     * type-appropriate empty per PLAN § Projection over query state.
     */
    __as_str(v) {
        return typeof v === 'string' ? v : '';
    },
    __as_f64(v) {
        return typeof v === 'number' ? v : 0.0;
    },
    __as_i64(v) {
        let integer;
        if (typeof v === 'bigint') {
            integer = v;
        } else if (typeof v === 'number' && Number.isSafeInteger(v)) {
            integer = BigInt(v);
        } else if (typeof v === 'string' && /^(?:0|-?[1-9][0-9]*)$/.test(v)) {
            integer = BigInt(v);
        } else {
            return 0n;
        }
        return integer >= -9223372036854775808n && integer <= 9223372036854775807n
            ? integer
            : 0n;
    },
    __as_bool(v) {
        return typeof v === 'boolean' ? v : false;
    },
    __as_array(v) {
        return Array.isArray(v) ? v : [];
    },
    __as_object(v) {
        return v != null && typeof v === 'object' && !Array.isArray(v)
            ? v
            : {};
    },

    /**
     * Predicates. Match the PLAN's narrow-predicate vocabulary;
     * never JS truthiness.
     */
    __is_present(v) {
        return v != null;
    },
    __eq(target, value) {
        return deep_eq(target, value);
    },
    __neq(target, value) {
        return !deep_eq(target, value);
    },
    __coalesce(target, fallback) {
        return target == null ? fallback : target;
    },
};

/**
 * Structural deep-equality used by the `eq` / `neq` predicates.
 * Compares numbers / strings / bools by value; arrays and objects
 * by deep walk.
 *
 * Round-3 review #7: cycle detection. A naive deep walk recurses
 * forever on user data that contains back-references (caches, tree
 * structures with parent pointers). The `seen` WeakSet records every
 * object/array we are currently inspecting; revisiting one returns
 * `true` (assume equal — conservative; throwing would be hostile to
 * cache-style structures that legitimately emit cycles). Entries are
 * removed on exit so independent siblings aren't penalised.
 */
function deep_eq(a, b, seen) {
    if (Object.is(a, b)) return true;
    // A BigInt and a Number denoting the same integer are equal for rsjs's
    // purposes: shared fields are representation-pinned by the page seed, and
    // `rsjs.__eq(5n, 5)` must agree with the compiled `num_eq(5n, 5)`.
    if (
        (typeof a === 'bigint' && typeof b === 'number') ||
        (typeof a === 'number' && typeof b === 'bigint')
    ) {
        // eslint-disable-next-line eqeqeq
        return a == b;
    }
    if (typeof a !== typeof b) return false;
    if (a == null || b == null) return false;
    if (Array.isArray(a) && Array.isArray(b)) {
        if (a.length !== b.length) return false;
        const s = seen || new WeakSet();
        if (s.has(a) || s.has(b)) return true;
        s.add(a);
        s.add(b);
        try {
            for (let i = 0; i < a.length; i += 1) {
                if (!deep_eq(a[i], b[i], s)) return false;
            }
            return true;
        } finally {
            s.delete(a);
            s.delete(b);
        }
    }
    if (typeof a === 'object' && typeof b === 'object') {
        const ka = Object.keys(a);
        const kb = Object.keys(b);
        if (ka.length !== kb.length) return false;
        const s = seen || new WeakSet();
        if (s.has(a) || s.has(b)) return true;
        s.add(a);
        s.add(b);
        try {
            for (const k of ka) {
                if (!deep_eq(a[k], b[k], s)) return false;
            }
            return true;
        } finally {
            s.delete(a);
            s.delete(b);
        }
    }
    return false;
}

// ---------------------------------------------------------------------------
// M9 hooks (left in place so the mutation runtime can plug in
// without re-opening this module)
// ---------------------------------------------------------------------------

/**
 * Look up an existing entry by key. Returns undefined if the key
 * has no cache entry. Used by the M9 mutation runtime to invalidate
 * affected keys without going through `rsjs.query()` (which would
 * lazily create a stub entry).
 */
export function get_entry(key) {
    return CACHE.get(stringify_key(key));
}

/**
 * Imperatively replace cached data. Even an equal value supersedes older
 * requests. Compare structurally to preserve snapshot identity and avoid
 * duplicate notifications when the visible value and status are unchanged.
 */
export function set_data(key, data) {
    write_query_data(key, data);
}

function write_query_data(key, data, changes) {
    const skey = stringify_key(key);
    let entry = CACHE.get(skey);
    const created = !entry;
    if (created) {
        entry = make_entry();
        entry._raw_key = key;
        CACHE.set(skey, entry);
    }
    const equal = !created && deep_eq(entry.data, data);
    // A subscriber echoing its current snapshot during notification is not a
    // new write. Otherwise every trailing request can supersede itself.
    if (equal && !changes && entry.notifying) return;
    // Record the exact fields this write changes before notifying subscribers.
    let change;
    if (changes) {
        change = {
            skey, entry, created, previous: entry.optimistic_write,
            counted_initial_data: created && data !== undefined,
            before: {
                data: entry.data,
                status: entry.status,
                error: entry.error,
                data_updated_at: entry.data_updated_at,
                seeded_at: entry.seeded_at,
                reset_pending: entry.reset_pending,
                fetch_count: entry.fetch_count,
            },
        };
        changes.push(change);
    }
    claim_client_query_entry(entry);
    entry.optimistic_write = change;
    entry.reset_pending = false;
    if (!change) entry.write_version += 1;
    if (created) {
        entry.data = data;
        entry.status = data !== undefined ? 'success' : 'idle';
        entry.data_updated_at = Date.now();
        entry.seeded_at = null;
        entry.fetch_count = data !== undefined ? 1 : 0;
        notify(entry);
        return;
    }
    const recovered = entry.status !== 'success' || entry.error !== undefined;
    if (!equal) entry.data = data;
    entry.error = undefined;
    entry.status = 'success';
    entry.data_updated_at = Date.now();
    entry.seeded_at = null;
    if (!equal || recovered) notify(entry);
}

// Concurrent mutations may touch the same query. Only its current writer can
// change it back, and a later failed write must skip any earlier failed writes.
function finish_optimistic_writes(changes, failed, defer_read = false) {
    for (const write of changes.reverse()) {
        write.finished = true;
        write.failed = failed;
        const entry = write.entry;
        // A confirmation can arrive underneath another provisional writer.
        // Its value is still the rollback target if that newer write fails.
        if (!failed) {
            // A reset, push or independent write can revoke the whole chain.
            // Its replacement must not lose a later refetch to this old save.
            let owner = entry.optimistic_write;
            while (owner && owner !== write) owner = owner.previous;
            if (!owner) continue;
            entry.write_version += 1;
            write.confirmed_at_fetch_count = entry.fetch_count;
        }
        if (entry.optimistic_write !== write) continue;
        if (!failed) {
            entry.optimistic_write = undefined;
            // A GET may have failed while this value was provisional.
            if (entry.status === 'error') {
                entry.status = 'success';
                entry.error = undefined;
                notify(entry);
            }
            continue;
        }
        let restore = write;
        // Restore an error cleared by the speculative write, but retain
        // the result of any fetch that completed after that write.
        for (;;) {
            if (entry.fetch_count === restore.before.fetch_count) entry.error = restore.before.error;
            if (!restore.previous?.failed) break;
            restore = restore.previous;
        }
        entry.optimistic_write = restore.previous?.finished ? undefined : restore.previous;
        if (restore.created && !entry.public_lookup && !entry.fetch_semantics &&
            !entry.subscribers.size && !entry.observers.size) {
            if (CACHE.get(write.skey) === entry) CACHE.delete(write.skey);
            continue;
        }
        entry.data = restore.before.data;
        entry.data_updated_at = restore.before.data_updated_at;
        entry.seeded_at = restore.before.seeded_at;
        entry.reset_pending = restore.before.reset_pending;
        if (restore.counted_initial_data) entry.fetch_count -= 1;
        // An earlier save may have committed while hidden underneath this
        // edit. Only an error from a fetch after that commit can survive.
        const confirmed = restore.previous?.confirmed_at_fetch_count === entry.fetch_count;
        if (confirmed) entry.error = undefined;
        if (entry.in_flight) {
            entry.status = entry.data === undefined ? 'loading' : 'refetching';
        } else if (confirmed || entry.fetch_count !== restore.before.fetch_count) {
            // A discarded old revision also increments the fetch count while
            // leaving the optimistic write in place.
            entry.status = entry.error !== undefined ? 'error'
                : entry.data === undefined ? 'idle' : 'success';
        } else {
            entry.status = restore.before.status;
        }
        notify(entry);
        // Reconciliation below will refresh all matching prefixes together.
        if (defer_read || entry.optimistic_write) continue;
        // An observer that subscribed while the optimistic value was visible
        // saw fresh data and skipped its fetch. Judge the restored data again.
        for (const observer of entry.active_observers) {
            refetch_stale_if_observed(entry, observer);
        }
    }
}

// ---------------------------------------------------------------------------
// M9: mutations + cross-island invalidation
// ---------------------------------------------------------------------------

// Page-scoped mutation registry. One slot per unique stringified key.
// Like the query cache, three islands declaring the same mutation
// key share one state slot; firing `run()` from any of them updates
// every subscriber.
const MUTATIONS = new Map();
let invalidating_queries = false;

/**
 * State machine slot for a single mutation. Tracks the four
 * canonical states (`idle` / `pending` / `success` / `error`) plus
 * the most recent data / error payload.
 */
function make_mutation_entry() {
    return {
        generation: QUERY_GENERATION,
        controller: null,
        progress: 0,
        owners: 0,
        run_id: 0,
        streaming: false,
        status: 'idle',
        data: undefined,
        error: undefined,
        subscribers: new Set(),
        // Configured policy + runner (set on first registration).
        runner: null,
        invalidates: null,
        options: null,
        // Concurrent run() coalescence: while a run is in flight,
        // every additional run() call returns the same Promise.
        in_flight_promise: null,
    };
}

/**
 * Notify every subscriber of a mutation entry that its state changed.
 * Each subscriber receives the full state object so React's
 * useSyncExternalStore (and equivalent) can shallow-compare.
 */
function notify_mutation(entry) {
    const run = entry.run_id;
    const snapshot = {
        progress: entry.progress,
        status: entry.status,
        data: entry.data,
        error: entry.error,
    };
    const subs = Array.from(entry.subscribers);
    for (const fn of subs) {
        // A subscriber can synchronously start the next run. Its pending
        // notification supersedes the previous run's terminal snapshot.
        if (entry.run_id !== run || entry.generation !== QUERY_GENERATION) break;
        try {
            fn(snapshot);
        } catch (e) {
            console.warn('rsjs: mutation subscriber threw', e);
        }
    }
}

function response_mime(res) {
    return res.headers?.get?.('content-type')?.split(';', 1)[0].trim().toLowerCase();
}

// An explicit rejection can roll back locally. A transport error or a
// truncated reply leaves the outcome of a dispatched write unknown.
class MutationRejected extends Error {}

// A mutation owns one finite response. Native EventSource would reconnect
// and issue a GET, so parse this POST's bytes with the original fetch signal.
async function read_mutation_events(res, publish, on_activity, signal) {
    if (response_mime(res) !== 'text/event-stream' || !res.body) {
        res.body?.cancel?.().catch(() => {});
        throw new Error('rsjs: expected a text/event-stream mutation response');
    }
    const reader = res.body.getReader();
    const decoder = new TextDecoder('utf-8', { fatal: true });
    let result = '';
    let line = '';
    let cr = false;
    let size = 0;
    let type = '';
    let fields = [];
    function consume_line() {
        if (line !== '') {
            const sep = line.indexOf(':');
            const field = sep < 0 ? line : line.slice(0, sep);
            const value = sep < 0 ? '' : line.slice(sep + 1).replace(/^ /, '');
            if (field === 'event') type = value;
            if (field === 'data') fields.push(value);
            line = '';
            return false;
        }
        size = 0;
        if (fields.length || type) {
            // Only application events count as progress. Proxy keep-alive
            // comments must not keep a stalled mutation pending forever.
            on_activity?.();
            const value = JSON.parse(fields.join('\n'));
            if (type === 'delta' && typeof value === 'string') {
                result += value;
                publish(result);
            } else if (type === 'progress' && Number.isInteger(value) && value >= 0 && value <= 100) {
                publish(result, value);
            } else if (type === 'done' && value === 1) {
                return true;
            } else if (type === 'error' && typeof value === 'string') {
                throw new MutationRejected(value);
            } else {
                throw new Error('rsjs: invalid mutation event');
            }
        }
        fields = [];
        type = '';
        return false;
    }

    const cancel = () => { reader.cancel().catch(() => {}); };
    signal?.addEventListener('abort', cancel, { once: true });
    try {
        on_activity?.();
        for (;;) {
            signal?.throwIfAborted();
            const { done, value } = await reader.read();
            signal?.throwIfAborted();
            if (done) throw new Error('rsjs: mutation stream ended before done');
            // CR, LF and CRLF delimit lines even across chunk boundaries.
            for (const part of decoder.decode(value, { stream: true }).matchAll(/[^\r\n]+|[\r\n]/g)) {
                const token = part[0];
                if (cr && token === '\n') {
                    cr = false;
                    continue;
                }
                cr = token === '\r';
                size += token.length;
                if (size > 1024 * 1024) throw new Error('rsjs: mutation event exceeds 1 Mi characters');
                if (cr || token === '\n') {
                    if (consume_line()) return result;
                } else {
                    line += token;
                }
            }
        }
    } finally {
        signal?.removeEventListener('abort', cancel);
        cancel();
        reader.releaseLock();
    }
}

function is_mutation_stream(kind) {
    return kind === 'stream_text' || kind === 'event_stream';
}

function parse_runner(runner) {
    return parse_request_config(runner, 'POST', 'rsjs.register_mutation');
}

/**
 * Execute a mutation with the configured retry policy. Resolves to
 * the decoded response body on success, rejects (after the retry
 * budget) on failure.
 */
async function execute_mutation(cfg, init, options, signal, publish) {
    const generation = QUERY_GENERATION;
    let attempts = 0;
    let uncertain = false;
    const max = (options.retry_count || 0) + 1;
    let delay_ms = 250;
    while (attempts < max) {
        attempts += 1;
        try {
            signal.throwIfAborted();
            if (generation !== QUERY_GENERATION) throw new Error('rsjs: disposed mutation');
            return await fetch_with_timeout(cfg.url, init, cfg.timeout_ms, signal, (res, activity, request_signal) => {
                if (!res.ok) {
                    res.body?.cancel?.().catch(() => {});
                    // A gateway can fail after the write committed. A conflict
                    // or failed precondition also warrants a fresh snapshot:
                    // the transport can replay a POST before fetch sees a reply.
                    const message = `rsjs mutation failed: ${res.status}`;
                    const conflict = res.status === 409 || res.status === 412;
                    if (!uncertain && !conflict && res.status >= 400 && res.status < 500) {
                        throw new MutationRejected(message);
                    }
                    throw new Error(message);
                }
                if (cfg.response === 'event_stream') {
                    return read_mutation_events(res, publish, activity, request_signal);
                }
                if (cfg.response === 'stream_text') {
                    if (response_mime(res) === 'text/event-stream') {
                        res.body?.cancel?.().catch(() => {});
                        throw new Error('rsjs: use ResponseKind::EventStream for an SSE response');
                    }
                    return read_response_text_stream(res, (text, loaded, total) => {
                        const percent = total > 0 ? Math.min(99, Math.floor(100 * loaded / total)) : 0;
                        publish(text, percent);
                    }, null, activity, request_signal);
                }
                return decode_response(res, cfg.response);
            });
        } catch (e) {
            if (signal.aborted || attempts >= max || generation !== QUERY_GENERATION) throw e;
            if (!(e instanceof MutationRejected)) uncertain = true;
            await retry_delay(delay_ms, signal);
            delay_ms = Math.min(delay_ms * 2, 30_000);
        }
    }
}

/**
 * Walk every cache entry and invalidate any whose key matches the
 * mutation's `invalidates: QueryKey[]` list. v0.1 matching rule:
 * an entry matches a target key iff the target is a prefix of the
 * entry's key (so target `["cart"]` matches `["cart", userId]`).
 * Bare strings are treated as a single-element prefix.
 *
 * Successful writes use `'refetch'` (default) or `'reset'` (clear data).
 * An uncertain write uses `'reconcile'` to check the server after rollback.
 *
 * Edge cases:
 * - A target key with no matching cache entry: silently no-op
 *   (the user may have invalidated a key no live island subscribes
 *   to; we don't want a console warning to flood the page).
 * - A matching entry with no subscribers: still invalidated, but
 *   `refetch` defers until a subscriber registers (the existing
 *   `invalidate(entry)` helper already encodes this).
 */
function invalidate_keys(targets, strategy) {
    const target_keys = targets.map((t) => {
        if (typeof t === 'string') return [t];
        if (Array.isArray(t)) return t;
        return [t];
    });
    const generation = QUERY_GENERATION;
    for (const entry of CACHE.values()) {
        // A notification can navigate synchronously and repopulate the map.
        if (generation !== QUERY_GENERATION) break;
        // BigInt cache identities are not JSON. Every entry retains its
        // original structural key, including entries created by set_data.
        const entry_key = entry._raw_key;
        if (any_prefix_matches(target_keys, entry_key)) {
            if (strategy === 'reconcile' && entry.optimistic_write) {
                // The remaining writer owns this value. Its success or
                // rollback will reconcile the stale query when it settles.
                mark_stale(entry);
            } else if (strategy === 'reset') {
                claim_client_query_entry(entry);
                entry.optimistic_write = undefined;
                entry.in_flight_controller?.abort();
                entry.in_flight = null;
                entry.in_flight_controller = null;
                entry.refresh_after_fetch = false;
                // Reset the visible value, not the server's revision history.
                entry.error = undefined;
                entry.data = undefined;
                // An empty cache can recover on resume. Unlike explicit
                // invalidation, a reset is satisfied by a local write too.
                entry.seeded_at = null;
                entry.data_updated_at = null;
                entry.reset_pending = true;
                entry.status = 'idle';
                entry.fetch_count = 0;
                notify(entry);
            } else {
                invalidate(entry);
            }
        }
    }
}

/**
 * Check whether `entry_key` starts with any of the `targets`
 * (each itself an array of segments).
 */
function any_prefix_matches(targets, entry_key) {
    const entry_arr = Array.isArray(entry_key) ? entry_key : [entry_key];
    for (const target of targets) {
        const t_arr = Array.isArray(target) ? target : [target];
        if (t_arr.length > entry_arr.length) continue;
        let ok = true;
        for (let i = 0; i < t_arr.length; i += 1) {
            if (!key_eq(t_arr[i], entry_arr[i])) {
                ok = false;
                break;
            }
        }
        if (ok) return true;
    }
    return false;
}

/**
 * Register an island-declared mutation. Looks up (or creates) the
 * shared mutation slot, attaches the runner config + policy, and
 * returns a typed handle the island bindings (and cross-framework
 * consumers) read from. Generated islands pass their root so static
 * server-emitted mutation metadata can override the fallback JS
 * fields without losing signal-backed fields the server blob cannot
 * encode.
 *
 * Multiple islands declaring the same key share the same state slot;
 * only the first registration installs the runner / policy.
 */
export function register_mutation({ island, mutation_id, key, runner, invalidates, options, root }) {
    const metadata = mutation_metadata_for(island, mutation_id, root);
    const effective_key = has_own(metadata, 'key') ? decode_wire_key(metadata.key) : key;
    const effective_runner = has_own(metadata, 'runner') ? metadata.runner : runner;
    const effective_invalidates = has_own(metadata, 'invalidates')
        ? decode_wire_key(metadata.invalidates)
        : invalidates;
    const effective_options = has_own(metadata, 'options') ? metadata.options : options;

    const skey = stringify_key(effective_key);
    let entry = MUTATIONS.get(skey);
    if (entry && entry.runner) {
        // Same cross-island contract as register_query: islands
        // sharing a mutation key must agree on the runner +
        // invalidates + options. Mismatches almost always indicate a
        // bug (e.g. two islands targeting different endpoints).
        const invalidates_eq = key_eq(entry.invalidates || [], effective_invalidates || []);
        if (
            !shallow_eq_fetcher(entry.runner, effective_runner) ||
            !invalidates_eq ||
            !shallow_eq_options(entry.options, effective_options || {})
        ) {
            // Round-3 review #9: escalate to console.error (see the
            // matching note in register_query above).
            console.error(
                `rsjs.mutation: key ${skey} registered twice with different runner/invalidates/options. ` +
                    `Keeping first registration; second registration ignored. ` +
                    `(Two islands sharing a mutation key must use identical runner + invalidates + options.)`,
            );
        }
    }
    if (!entry) {
        entry = make_mutation_entry();
        entry._raw_key = effective_key;
        MUTATIONS.set(skey, entry);
    }
    // First-registration-wins for the runner config. Subsequent
    // registrations are a no-op (the cross-island contract: every
    // island agrees on the runner, like every island agrees on the
    // query fetcher).
    if (!entry.runner) {
        entry.runner = effective_runner;
        entry.invalidates = effective_invalidates || [];
        entry.options = effective_options || {};
    }
    // Touch the island id so future debug surfaces (e.g. devtools)
    // can correlate a mutation back to the islands that declared it.
    // Round-3 review #10: v0.1 keeps these as plain Sets that grow
    // monotonically as islands re-register on each navigation; v0.2
    // will switch to a WeakSet of registration tokens so unmounted
    // islands drop out automatically. The leak is bounded by the
    // number of distinct islands * mutations on the page, which is
    // small in practice.
    entry._islands = entry._islands || new Set();
    entry._islands.add(island);
    entry._mutation_ids = entry._mutation_ids || new Set();
    entry._mutation_ids.add(mutation_id);

    const handle = make_mutation_handle(entry);
    entry.owners++;
    let disposed = false;
    handle._dispose = () => {
        if (disposed) return;
        disposed = true;
        // One owner leaving must not interrupt another island's response.
        if (--entry.owners === 0 && entry.streaming) entry.controller?.abort();
    };
    return handle;
}

/**
 * Build the typed accessor surface for a mutation entry. Each
 * accessor is a closure over the entry so consumers can call them
 * as methods on the handle.
 */
function make_mutation_handle(entry) {
    return {
        // Public mutation-handle contract.
        run: (args) => run_mutation_entry(entry, args),
        cancel: () => entry.controller?.abort(),
        is_cancelled: () => entry.status === 'cancelled',
        progress: () => entry.progress,
        subscribe: (cb) => {
            entry.subscribers.add(cb);
            return () => entry.subscribers.delete(cb);
        },
        getSnapshot: () => ({
            progress: entry.progress,
            status: entry.status,
            data: entry.data,
            error: entry.error,
        }),
        // Per-accessor methods used by emit_js's MutationRead lowering.
        status: () => entry.status,
        is_idle: () => entry.status === 'idle',
        is_pending: () => entry.status === 'pending',
        is_success: () => entry.status === 'success',
        is_error: () => entry.status === 'error',
        data: () => entry.data,
        error: () => entry.error,
        // Internal: identity hook used by `rsjs.mutation()` for
        // cross-framework consumers (so React's useSyncExternalStore
        // gets a stable reference).
        _entry: entry,
    };
}

/**
 * Fire a mutation. Snapshots the previous data for every
 * invalidation target (so optimistic updates can roll back on
 * rejection), applies the optimistic update if configured, executes
 * the runner, and on success walks the invalidation list.
 *
 * Concurrency contract: concurrent `run()` calls on the same
 * mutation key coalesce to a single in-flight request; every
 * caller receives the same Promise. Without this, two simultaneous
 * `m.run(args)` calls would fire two HTTP requests, only the last
 * `notify_mutation` would stick, and the rollback path could run
 * twice (once per snapshot taken). Coalescing keeps the runtime
 * correct under double-submits.
 */
function run_mutation_entry(entry, args) {
    if (entry.generation !== QUERY_GENERATION) {
        return mark_failure_recorded(Promise.reject(new Error('rsjs: disposed mutation')));
    }
    if (entry.in_flight_promise) return entry.in_flight_promise;

    // Install the shared promise before notifying subscribers. A callback
    // can synchronously submit the same mutation again or cancel this one.
    let resolve, reject;
    const promise = mark_failure_recorded(new Promise((yes, no) => {
        resolve = yes;
        reject = no;
    }));
    entry.in_flight_promise = promise;
    entry.controller = new AbortController();
    perform_mutation(entry, args, entry.controller.signal).then(resolve, reject);
    return promise;
}

async function perform_mutation(entry, args, signal) {
    const rollback = [];
    const run = ++entry.run_id;
    let data;
    let dispatched = false;
    let reconcile = false;
    const check_active = () => {
        signal.throwIfAborted();
        if (entry.generation !== QUERY_GENERATION) throw new Error('rsjs: disposed mutation');
    };
    entry.status = 'pending';
    entry.error = undefined;
    entry.progress = 0;
    try {
        const cfg = parse_runner(entry.runner);
        entry.streaming = is_mutation_stream(cfg.response);
        if (entry.streaming) entry.data = '';
        notify_mutation(entry);
        // A query subscriber may start a write in the middle of a multi-key
        // reset. Let the synchronous invalidation finish before applying it.
        if (invalidating_queries) await Promise.resolve();
        check_active();
        const options = entry.options || {};
        if (entry.streaming && (options.retry_count || !method_allows_body(cfg.method))) {
            throw new Error('rsjs: streaming mutations require a write method and no automatic retries');
        }
        if (options.optimistic_update !== undefined) {
            const opt = options.optimistic_update;
            const value = typeof opt === 'function' ? opt(args) : opt;
            for (const target of entry.invalidates || []) {
                check_active();
                write_query_data(typeof target === 'string' ? [target] : target, value, rollback);
            }
        }
        const publish = (data, progress = entry.progress) => {
            if (signal.aborted || entry.generation !== QUERY_GENERATION) return;
            if (entry.data === data && entry.progress === progress) return;
            entry.data = data;
            entry.progress = progress;
            notify_mutation(entry);
        };
        // Serialize the single argument before dispatch. A local encoding
        // failure or synchronous cancellation cannot have committed a write.
        const init = build_fetch_init(cfg, args);
        if (entry.streaming) init.redirect = 'error';
        check_active();
        dispatched = true;
        data = await execute_mutation(cfg, init, options, signal, publish);
        signal.throwIfAborted();
        if (entry.generation !== QUERY_GENERATION) return data;
        finish_optimistic_writes(rollback, false);
        entry.status = 'success';
        entry.data = data;
        entry.progress = 100;
    } catch (err) {
        if (entry.generation === QUERY_GENERATION) {
            reconcile = dispatched && !(err instanceof MutationRejected);
            finish_optimistic_writes(rollback, true, reconcile);
            entry.status = signal.aborted ? 'cancelled' : 'error';
            entry.error = signal.aborted ? undefined : err;
        }
        throw signal.reason ?? err;
    } finally {
        entry.controller = null;
        entry.streaming = false;
        entry.in_flight_promise = null;
        // Invalidate before exposing success to a subscriber that may start a
        // new optimistic write. A query callback can itself start the next run.
        if (entry.generation === QUERY_GENERATION && (entry.status === 'success' || reconcile) &&
            entry.invalidates?.length) {
            invalidating_queries = true;
            try {
                const strategy = reconcile ? 'reconcile' : entry.options?.on_success_invalidate_strategy || 'refetch';
                invalidate_keys(entry.invalidates, strategy);
            } finally {
                invalidating_queries = false;
            }
        }
        if (entry.generation === QUERY_GENERATION && entry.run_id === run) notify_mutation(entry);
    }
    return data;
}

/**
 * Public mutation lookup. Symmetrical with `rsjs.query(key)`: the
 * caller provides the structural mutation key, the runtime returns
 * a handle whose `run` / `subscribe` / `getSnapshot` methods remain
 * stable for the lifetime of the entry.
 *
 * If no island has registered a mutation under this key yet, the
 * runtime creates a stub state slot in the `idle` state. The first
 * island registration to follow installs the runner config without
 * disturbing existing subscribers.
 */
function rsjs_mutation(key) {
    const skey = stringify_key(key);
    let entry = MUTATIONS.get(skey);
    if (!entry) {
        entry = make_mutation_entry();
        entry._raw_key = key;
        MUTATIONS.set(skey, entry);
    }
    return make_mutation_handle(entry);
}

// Splice the mutation API into the public namespace.
rsjs.mutation = rsjs_mutation;

/**
 * Internal hook called by emit_js's HandlerStatement::RunMutation
 * lowering. Looks up the mutation by id (for the local island) and
 * fires `run()`.
 *
 * Exposed because the per-island JS the emitter produces references
 * the mutation handle by its dense local id (`__rsjs_mutation_<N>`),
 * not by its structural key. The mapping is established at
 * registration time; this helper is the bridge for emit_js's
 * imperative-fire shape.
 */
rsjs.__run_mutation = (handle, args) => {
    if (!handle || typeof handle.run !== 'function') {
        console.warn('rsjs: __run_mutation called with non-handle', handle);
        return;
    }
    return handle.run(args);
};

// The query runtime is optional, so the core page runtime must not statically
// import it. Register the generation disposer through the additive router
// bridge when available. The shared Symbol-backed Set is the order-independent
// fallback when this module evaluates before the core runtime.
function register_query_page_generation_disposer() {
    if (typeof globalThis === 'undefined' || typeof Symbol === 'undefined') {
        return;
    }
    const page_runtime = globalThis[Symbol.for('rsjs.page-runtime')];
    if (typeof page_runtime?.registerPageDisposer === 'function') {
        page_runtime.registerPageDisposer(dispose_page_query_state);
        return;
    }

    const registry_symbol = Symbol.for('rsjs.page-generation-disposers');
    let registry = globalThis[registry_symbol];
    if (!(registry instanceof Set)) {
        registry = new Set();
        globalThis[registry_symbol] = registry;
    }
    registry.add(dispose_page_query_state);
}

register_query_page_generation_disposer();
