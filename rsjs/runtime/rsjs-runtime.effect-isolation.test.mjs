// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

import assert from 'node:assert/strict';
import test from 'node:test';
import { dispose_page_query_state, get_entry, rebind_query, register_query, set_data } from './rsjs-runtime-query.js';
import {
    batch, bind_component_lifecycle, bind_conditional, bind_list, bind_text, memo, signal, watch_query_key,
} from './rsjs-runtime.js';

// Catch the exception that would otherwise escape a real microtask. Keep this
// interception synchronous so it never affects the host or another test.
function withScheduler(run) {
    const enqueue = globalThis.queueMicrotask;
    const jobs = [];
    globalThis.queueMicrotask = fn => jobs.push(fn);
    try {
        const flush = () => {
            assert.equal(jobs.length, 1, 'expected one scheduled flush');
            jobs.shift()();
        };
        run(flush, () => {
            let remaining = 16;
            while (jobs.length) {
                assert.ok(remaining--, 'reactive jobs never settled');
                flush();
            }
        });
        assert.equal(jobs.length, 0, 'unexpected queued work');
    } finally {
        globalThis.queueMicrotask = enqueue;
    }
}

function subscribe(cell, run) {
    return cell._subscribe({ active: true, deps: new Set(), run });
}

test('a middle failure preserves the exception, later jobs, disposal and the next microtask', () => {
    withScheduler(flush => {
        const source = signal(0);
        const nested = signal(0);
        const sentinel = new RangeError('division by zero');
        const order = [];
        subscribe(source, () => order.push('first'));
        subscribe(source, () => {
            order.push('throw');
            nested.set(1);
            throw sentinel;
        });
        subscribe(source, () => {
            order.push('dispose');
            dispose();
        });
        const node = {};
        const dispose = bind_text(node, () => source.get(), [source]);
        subscribe(source, () => order.push('last'));
        subscribe(nested, () => order.push('next'));
        batch(() => { source.set(1); source.set(2); });
        assert.throws(flush, error => error === sentinel);
        assert.deepEqual(order, ['first', 'throw', 'dispose', 'last']);
        assert.equal(node.textContent, '0');
        flush();
        assert.equal(order.at(-1), 'next');
    });
});

test('multiple failures reach the host together in execution order, including non-Error values', () => {
    withScheduler(flush => {
        const source = signal(0);
        const sentinel = new Error('first');
        for (const value of [sentinel, null, undefined]) {
            subscribe(source, () => { throw value; });
        }
        const node = {};
        bind_text(node, () => source.get());
        source.set(1);
        assert.throws(flush, error => {
            assert.ok(error instanceof AggregateError);
            assert.deepEqual(error.errors, [sentinel, null, undefined]);
            return true;
        });
        assert.equal(node.textContent, '1');
    });
});

test('tracked and explicit memo consumers wait for all failed inputs and recover on equal output', () => {
    withScheduler(flush => {
        const a = signal(1);
        const b = signal(1);
        const row = signal(1);
        const divide = v => {
            if (!v) throw new RangeError('zero');
            return 4 / v;
        };
        const first = memo(() => divide(a.get()));
        const second = memo(() => divide(b.get()), [b]);
        const total = memo(() => first.get() + second.get(), [first, second]);
        const seen = [];
        const display = {};
        bind_text(display, () => {
            seen.push([row.get(), total.get()]);
            return total.get();
        });
        a.set(0);
        b.set(0);
        row.set(2);
        assert.throws(flush, AggregateError);
        a.set(1);
        flush();
        flush();
        row.set(3);
        flush();
        assert.deepEqual(seen, [[1, 8]]);
        b.set(1);
        flush();
        flush();
        flush();
        assert.deepEqual(seen, [[1, 8], [3, 8]]);
        a.set(2);
        flush();
        flush();
        flush();
        assert.equal(display.textContent, '6');
    });
});

test('a synchronous handle update cannot bypass suspension or double-run a recovering binding', () => {
    withScheduler(flush => {
        const source = signal(1);
        const other = signal(0);
        const derived = memo(() => {
            if (!source.get()) throw new RangeError('zero');
            return source.get();
        }, [source]);
        const node = {};
        let notify;
        const handle = { subscribe(callback) { notify = callback; } };
        let runs = 0;
        let payload = 'old';
        bind_text(node, () => {
            const value = derived.get();
            runs += 1;
            return [value, other.get(), payload].join(':');
        }, [derived, other], [handle]);
        source.set(0);
        assert.throws(flush, RangeError);
        payload = 'new';
        notify();
        assert.equal(node.textContent, '1:0:old');
        source.set(1);
        other.set(2);
        flush();
        flush();
        assert.equal(node.textContent, '1:2:new');
        assert.equal(runs, 2);
    });
});

for (const explicit of [true, false]) {
    test(`a conditional can leave a failed branch with ${explicit ? 'explicit' : 'tracked'} dependencies`, () => {
        withScheduler(flush => {
            const value = signal(2);
            const show = signal(true);
            const derived = memo(() => {
                if (!value.get()) throw new RangeError('zero');
                return 8 / value.get();
            });
            const node = {};
            bind_text(node, () => show.get() ? derived.get() : 'hidden', explicit ? [show, derived] : undefined);
            value.set(0);
            assert.throws(flush, RangeError);
            show.set(false);
            flush();
            assert.equal(node.textContent, 'hidden');
            show.set(true);
            flush();
            assert.equal(node.textContent, 'hidden');
            value.set(4);
            flush();
            flush();
            assert.equal(node.textContent, '2');
        });
    });
}

test('bindings mounted during a failure cannot publish stale combinations on later writes', () => {
    withScheduler(flush => {
        const value = signal(1);
        const row = signal(1);
        const q = memo(() => {
            if (!value.get()) throw new RangeError('zero');
            return 4;
        });
        value.set(0);
        assert.throws(flush, RangeError);
        const node = {};
        bind_text(node, () => [row.get(), q.get()].join(':'), [row, q]);
        const old = node.textContent;
        row.set(2);
        flush();
        assert.equal(node.textContent, old);
        value.set(1);
        flush();
        flush();
        assert.equal(node.textContent, '2:4');
    });
});

test('visibility and component lifetime can switch away from a failed predicate', () => {
    withScheduler(flush => {
        const value = signal(1);
        const show = signal(true);
        const version = signal(0);
        const valid = memo(() => {
            if (!value.get()) throw new RangeError('zero');
            return true;
        });
        const get = () => show.get() && valid.get() && version.get() >= 0;
        const deps = [show, valid, version];
        const node = { style: { display: '' } };
        const events = [];
        const hide = bind_conditional(get, deps, [node], []);
        const dispose = bind_component_lifecycle({ get, deps, handles: [] }, 'then', () => {
            events.push('mount');
            return () => events.push('dispose');
        }, 'guard');
        value.set(0);
        version.set(1);
        assert.throws(flush, RangeError);
        assert.deepEqual(events, ['mount']);
        show.set(false);
        flush();
        assert.equal(node.style.display, 'none');
        assert.deepEqual(events, ['mount', 'dispose']);
        show.set(true);
        flush();
        assert.equal(node.style.display, 'none');
        value.set(1);
        flush();
        flush();
        assert.equal(node.style.display, '');
        assert.deepEqual(events, ['mount', 'dispose', 'mount']);
        hide();
        dispose();
        assert.deepEqual(events, ['mount', 'dispose', 'mount', 'dispose']);
    });
});

test('a memo mounted during a failure seeds from the last value but waits on later reads', () => {
    withScheduler(flush => {
        const value = signal(1);
        const row = signal(1);
        const parent = memo(() => {
            if (!value.get()) throw new RangeError('zero');
            return 4;
        });
        value.set(0);
        assert.throws(flush, RangeError);
        const label = memo(() => parent.get() + 1);
        const node = {};
        bind_text(node, () => [row.get(), label.get()].join(':'));
        assert.equal(node.textContent, '1:5');
        row.set(2);
        flush();
        assert.equal(node.textContent, '1:5');
        value.set(1);
        flush();
        flush();
        flush();
        assert.equal(node.textContent, '2:5');
    });
});

test('a child mount does not inherit the lifecycle predicate’s read guard', () => {
    withScheduler(flush => {
        const value = signal(1);
        const show = signal(false);
        const valid = memo(() => {
            if (!value.get()) throw new RangeError('zero');
            return value.get() > 1;
        });
        const get = () => show.get() || valid.get();
        const deps = [show, valid];
        const node = {};
        const dispose = bind_component_lifecycle({ get, deps, handles: [] }, 'then',
            () => bind_text(node, () => valid.get(), [valid]), 'nested panel');
        value.set(0);
        assert.throws(flush, RangeError);
        show.set(true);
        flush();
        assert.equal(node.textContent, 'false');
        value.set(2);
        flush();
        flush();
        assert.equal(node.textContent, 'true');
        dispose();
    });
});

test('a new list row mounts from the last good value and a suspended row update retries', () => {
    withScheduler(flush => {
        const rows = signal([]);
        const value = signal(1);
        const derived = memo(() => {
            if (!value.get()) throw new RangeError('zero');
            return value.get();
        });
        const container = { firstChild: null, insertBefore(node) { this.firstChild = node; } };
        const dispose = bind_list(container, () => rows.get(), {
            deps: [rows, derived],
            key: item => item.id,
            create(item) {
                const node = {};
                const update = row => { node.textContent = [row.name, derived.get()].join(':'); };
                update(item);
                return { node, update };
            },
        });
        value.set(0);
        assert.throws(flush, RangeError);
        rows.set([{ id: 1, name: 'first' }]);
        flush();
        assert.equal(container.firstChild.textContent, 'first:1');
        rows.set([{ id: 1, name: 'changed' }]);
        flush();
        assert.equal(container.firstChild.textContent, 'first:1');
        value.set(2);
        flush();
        flush();
        assert.equal(container.firstChild.textContent, 'changed:2');
        dispose();
    });
});

for (const remove of [true, false]) {
    test(`a row created before a later suspension is released on ${remove ? 'removal' : 'teardown'}`, () => {
        withScheduler(flush => {
            const original = { id: 1 };
            const rows = signal([original]);
            const value = signal(1);
            const derived = memo(() => {
                if (!value.get()) throw new RangeError('zero');
                return 1;
            });
            const released = [];
            const container = { firstChild: null, insertBefore(node) { this.firstChild = node; } };
            const dispose = bind_list(container, () => rows.get(), {
                deps: [rows, derived],
                key: row => row.id,
                create: row => ({
                    node: {},
                    update: () => derived.get(),
                    dispose: () => released.push(row.id),
                }),
            });
            value.set(0);
            assert.throws(flush, RangeError);
            rows.set([{ id: 2 }, { id: 1 }]);
            flush();
            if (remove) {
                rows.set([]);
                flush();
                assert.deepEqual(released.sort(), [1, 2]);
            }
            dispose();
            assert.deepEqual(released.sort(), [1, 2]);
        });
    });
}

test('initial list rollback releases earlier rows and preserves the mount exception', () => {
    for (const deps of [undefined, []]) {
        const error = new Error('second row failed');
        const released = [];
        assert.throws(() => bind_list({}, () => [1, 2], {
            deps,
            key: row => row,
            create(row) {
                if (row === 2) throw error;
                return { node: {}, dispose: () => released.push(row) };
            },
        }), caught => caught === error);
        assert.deepEqual(released, [1]);
    }
});

test('reverting a partially rendered row repaints even when the old object is reused', () => {
    withScheduler(flush => {
        const original = { title: 'first' };
        const rows = signal([original]);
        const value = signal(1);
        const suffix = memo(() => {
            if (!value.get()) throw new RangeError('zero');
            return value.get();
        });
        const container = { firstChild: null, insertBefore(node) { this.firstChild = node; } };
        const dispose = bind_list(container, () => rows.get(), {
            deps: [rows, suffix],
            key: () => 1,
            create(row) {
                const node = {};
                const update = item => {
                    node.title = item.title;
                    node.textContent = String(suffix.get());
                };
                update(row);
                return { node, update };
            },
        });
        value.set(0);
        assert.throws(flush, RangeError);
        rows.set([{ title: 'temporary' }]);
        flush();
        rows.set([original]);
        flush();
        value.set(2);
        flush();
        flush();
        assert.deepEqual(container.firstChild, { title: 'first', textContent: '2' });
        dispose();
    });
});

for (const depth of [1, 2, 8]) {
    test('key waits for ' + depth + ' memo levels even when it was queued first', () => {
        withScheduler(flush => {
            const source = signal(1);
            const tag = signal('old');
            let current = source;
            for (let i = 0; i < depth; i++) {
                const previous = current;
                current = memo(() => previous.get() * 2, i % 2 ? [previous] : undefined);
            }
            const seen = [];
            const off = watch_query_key(
                () => seen.push([tag.get(), source.get(), current.get()]),
                [tag, source, current],
            );
            batch(() => {
                tag.set('new');
                source.set(2);
                source.set(3);
            });
            assert.equal(current.get(), 2 ** depth, 'synchronous reads keep the last result');
            for (let step = 0; step < depth; step++) {
                flush();
                assert.deepEqual(seen, []);
            }
            flush();
            assert.deepEqual(seen, [['new', 3, 3 * (2 ** depth)]]);
            off();
        });
    });
}

test('a key waits across a diamond even when the final result is unchanged', () => {
    withScheduler(flush => {
        const source = signal(1);
        const left = memo(() => source.get() * 2, [source]);
        const right = memo(() => source.get() * 2, [source]);
        const difference = memo(() => left.get() - right.get(), [left, right]);
        const seen = [];
        watch_query_key(() => seen.push([source.get(), difference.get()]), [source, difference]);
        source.set(5);
        flush();
        assert.deepEqual(seen, []);
        flush();
        assert.deepEqual(seen, [[5, 0]]);
    });
});

test('an unrelated key can rebind and dispose another watcher while its memo is pending', () => {
    withScheduler(flush => {
        const source = signal(1);
        const one = memo(() => source.get() + 1);
        const two = memo(() => one.get() + 1);
        const seen = [];
        const dispose = watch_query_key(() => seen.push(two.get()), [source, two]);
        watch_query_key(() => {
            seen.push(source.get());
            dispose();
        }, [source]);
        source.set(2);
        flush();
        assert.deepEqual(seen, [2]);
        flush();
        assert.deepEqual(seen, [2]);
    });
});

test('a failed memo suspends the key until equal recovery, without blocking other queries', () => {
    withScheduler(flush => {
        const divisor = signal(1);
        const tag = signal('old');
        const check = memo(() => {
            if (!divisor.get()) throw new RangeError('zero');
            return 42;
        });
        const valid = memo(() => check.get() + 1);
        const seen = [];
        watch_query_key(() => seen.push([tag.get(), valid.get()]), [tag, valid]);
        watch_query_key(() => seen.push(tag.get()), [tag]);
        tag.set('new');
        divisor.set(0);
        assert.throws(flush, /zero/);
        assert.deepEqual(seen, ['new']);
        divisor.set(1);
        flush();
        flush();
        flush();
        assert.deepEqual(seen, ['new', ['new', 43]]);
    });
});

test('reentrant writes and watcher failures keep their ordinary scheduler boundaries', () => {
    withScheduler(flush => {
        const a = signal(0);
        const b = signal(0);
        const seen = [];
        watch_query_key(() => {
            b.set(2);
            throw new RangeError('invalid key');
        }, [a]);
        watch_query_key(() => seen.push(a.get()), [a]);
        watch_query_key(() => seen.push(b.get()), [b]);
        a.set(1);
        assert.throws(flush, /invalid key/);
        assert.deepEqual(seen, [1]);
        flush();
        assert.deepEqual(seen, [1, 2]);
    });
});

test('a ready key retains its place before a conditional component can read old data', () => {
    withScheduler(flush => {
        const page = signal(1);
        const events = [];
        let data = 'page one';
        watch_query_key(() => {
            data = undefined;
            events.push('key');
        }, [page]);
        subscribe(page, () => events.push('binding'));
        const dispose = bind_component_lifecycle({
            get: () => page.get() === 2 && data !== undefined,
            deps: [page], handles: [],
        }, 'then', () => {
            events.push('mount');
            return () => events.push('dispose');
        }, 'child');
        page.set(2);
        flush();
        dispose();
        assert.deepEqual(events, ['key', 'binding']);
    });
});

for (const mixed of [true, false]) {
    test('a conditional child waits for the new result, mixed key=' + mixed, () => {
        withScheduler(flush => {
            const count = signal(1);
            const pairs = memo(() => count.get() * 2);
            const total = memo(() => pairs.get() * 2);
            const events = [];
            const subscribers = new Set();
            const query = {
                value: 'initial',
                data() { this.__rsjs_before_read?.(); return this.value; },
                subscribe(fn) { subscribers.add(fn); return () => subscribers.delete(fn); },
            };
            const stop = watch_query_key(() => {
                events.push([count.get(), total.get()]);
                query.value = undefined;
                for (const notify of subscribers) notify();
            }, mixed ? [count, total] : [total], query);
            const dispose = bind_component_lifecycle({
                get: () => count.get() === 3 && query.data() !== undefined,
                deps: [count], handles: [query],
            }, 'then', () => {
                events.push('mount');
                return () => events.push('dispose');
            }, 'child');
            count.set(3);
            flush();
            flush();
            flush();
            assert.deepEqual(events, [[3, 12]]);
            query.value = 'fresh';
            for (const notify of subscribers) notify();
            dispose();
            stop();
            assert.deepEqual(events, [[3, 12], 'mount', 'dispose']);
        });
    });
}

for (const direct of [true, false]) {
    for (const recovery of ['same', 'different', 'disposed']) {
        test('a failed live key holds conditional mounts, direct=' + direct + ', recovery=' + recovery, () => {
            withScheduler((flush, drain) => {
                const count = signal(1);
                const divisor = signal(1);
                const pairs = memo(() => count.get() * 2);
                const total = memo(() => {
                    if (pairs.get() !== 6) return pairs.get();
                    if (divisor.get() === 0) throw new RangeError('zero');
                    return pairs.get() / divisor.get();
                });
                const events = [];
                const subscribers = new Set();
                const query = {
                    value: 'initial',
                    data() { this.__rsjs_before_read?.(); return this.value; },
                    subscribe(fn) { subscribers.add(fn); return () => subscribers.delete(fn); },
                };
                const stop = watch_query_key(() => {
                    const value = total.get();
                    events.push(value);
                    if (value === 2) return false; // No publication for an unchanged key.
                    query.value = undefined;
                    for (const notify of subscribers) notify();
                }, direct ? [count, total] : [total], query);
                const dispose = bind_component_lifecycle({
                    get: () => count.get() === 3 && query.data() !== undefined,
                    deps: [count], handles: [query],
                }, 'then', () => {
                    events.push('mount');
                    return () => events.push('dispose');
                }, 'child');
                count.set(3);
                divisor.set(0);
                flush();
                assert.throws(flush, /zero/);
                drain();
                for (const notify of subscribers) notify();
                drain();
                assert.deepEqual(events, []);
                if (recovery === 'disposed') dispose();
                divisor.set(recovery === 'different' ? 1 : 3);
                drain();
                if (recovery === 'different') {
                    assert.deepEqual(events, [6]);
                    query.value = 'fresh';
                    for (const notify of subscribers) notify();
                    drain();
                }
                dispose();
                stop();
                const expected = recovery === 'different' ? 6 : 2;
                assert.deepEqual(events, recovery === 'disposed' ? [2] : [expected, 'mount', 'dispose']);
            });
        });
    }
}

test('a query can still publish while an unread branch of its key has failed', () => {
    withScheduler((flush, drain) => {
        const count = signal(1);
        const enabled = signal(false);
        const total = memo(() => {
            if (count.get() === 0) throw new RangeError('zero');
            return count.get();
        });
        const node = {};
        let publish;
        const query = { data() { this.__rsjs_before_read?.(); return data; }, subscribe(fn) { publish = fn; } };
        let data = 'before';
        const stop = watch_query_key(() => enabled.get() ? total.get() : 0, [enabled, total], query);
        const dispose = bind_text(node, () => query.data(), [], [query]);
        count.set(0);
        assert.throws(flush, /zero/);
        drain();
        data = 'after';
        publish();
        drain();
        assert.equal(node.textContent, 'after');
        dispose();
        stop();
    });
});

for (const from of ['write', 'rebind']) {
    test('a nested key change stops notifications from the previous ' + from, () => {
        try {
            const cfg = key => ({ key: [key], fetcher: '/quote', options: { stale_time_ms: 60000 } });
            for (const key of [1, 2, 3]) set_data([key], key);
            const query = register_query(cfg(1));
            const resident = register_query(cfg(3));
            const other = [];
            resident.subscribe(value => other.push(value));
            const seen = [];
            query.subscribe(value => {
                if (value === 2) rebind_query(query, cfg(3));
            });
            query.subscribe(value => seen.push([value, query.data()]));
            if (from === 'write') set_data([1], 2);
            else rebind_query(query, cfg(2));
            assert.deepEqual(seen, [[3, 3]]);
            assert.deepEqual(other, []);
            set_data([3], 4);
            assert.deepEqual(seen, [[3, 3], [4, 4]]);
            assert.deepEqual(other, [4]);
        } finally {
            dispose_page_query_state();
        }
    });
}

test('a query rebind isolates a throwing subscriber and still publishes the response', async () => {
    const fetch = globalThis.fetch;
    const warn = console.warn;
    const problem = new Error('missing data');
    const errors = [];
    try {
        globalThis.fetch = async () => Response.json('new');
        console.warn = (_, error) => errors.push(error);
        const cfg = key => ({ key: [key], fetcher: '/quote', options: { stale_time_ms: 60000 } });
        set_data([1], 'initial');
        const query = register_query(cfg(1));
        const page = signal(1);
        const first = {}, second = {};
        const stop = watch_query_key(() => rebind_query(query, cfg(page.get())), [page], query);
        const off = bind_text(first, () => {
            if (query.data() === undefined) throw problem;
            return query.data();
        }, [], [query]);
        const other = bind_text(second, () => query.data(), [], [query]);
        withScheduler(flush => {
            page.set(2);
            flush();
        });
        assert.equal(second.textContent, '');
        await query.refetch();
        assert.deepEqual(errors, [problem]);
        assert.equal(first.textContent, 'new');
        assert.equal(second.textContent, 'new');
        other();
        off();
        stop();
    } finally {
        globalThis.fetch = fetch;
        console.warn = warn;
        dispose_page_query_state();
    }
});

test('an unread failed query allows short-circuiting and other queries to update', () => {
    withScheduler((flush, drain) => {
        const divisor = signal(1);
        const open = signal(true);
        const total = memo(() => {
            if (!divisor.get()) throw new RangeError('zero');
            return divisor.get();
        });
        set_data(['quote'], 'old');
        set_data(['other'], 'before');
        const query = register_query({ key: ['quote'], fetcher: '/quote', options: { stale_time_ms: 60000 } });
        const other = register_query({ key: ['other'], fetcher: '/other', options: { stale_time_ms: 60000 } });
        const stop = watch_query_key(() => total.get(), [total], query);
        const predicate = () => open.get() && query.is_success();
        const events = [];
        const node = { style: { display: '' } };
        const label = {};
        const hide = bind_conditional(predicate, [open], [node], [], [query]);
        const text = bind_text(label, () => open.get() ? query.data() : other.data(), [open], [query, other]);
        const child = bind_component_lifecycle({
            get: predicate, deps: [open], handles: [query],
        }, 'then', () => {
            events.push('mount');
            return () => events.push('dispose');
        }, 'child');
        divisor.set(0);
        assert.throws(flush, /zero/);
        drain();
        set_data(['quote'], 'hidden');
        assert.equal(label.textContent, 'old');
        open.set(false);
        drain();
        set_data(['other'], 'after');
        assert.equal(node.style.display, 'none');
        assert.deepEqual(events, ['mount', 'dispose']);
        assert.equal(label.textContent, 'after');
        open.set(true);
        drain();
        assert.equal(node.style.display, 'none');
        assert.deepEqual(events, ['mount', 'dispose']);
        divisor.set(1);
        drain();
        assert.equal(label.textContent, 'hidden');
        assert.equal(node.style.display, '');
        assert.deepEqual(events, ['mount', 'dispose', 'mount']);
        child();
        hide();
        text();
        stop();
        dispose_page_query_state();
    });
});

test('an unread failed memo does not refetch an unchanged stale live key', () => {
    const fetch = globalThis.fetch;
    let reads = 0;
    globalThis.fetch = async () => { reads++; return Response.json('fresh'); };
    try {
        withScheduler((flush, drain) => {
            const enabled = signal(false), count = signal(1);
            const total = memo(() => {
                if (!count.get()) throw new RangeError('zero');
                return count.get();
            });
            const registration = () => ({
                key: [enabled.get() ? total.get() : 0], live_key: true,
                fetcher: '/quote', options: { stale_time_ms: 60000 },
            });
            set_data([0], 'initial');
            const query = register_query(registration());
            const stop = watch_query_key(() => rebind_query(query, registration()), [enabled, total], query);
            const off = query.subscribe(() => {});
            get_entry([0]).is_stale = true;
            count.set(0);
            assert.throws(flush, /zero/);
            drain();
            assert.equal(reads, 0);
            count.set(2);
            drain();
            assert.equal(reads, 0);
            enabled.set(true);
            drain();
            assert.equal(reads, 1, 'a different uncached key still starts a read');
            off();
            stop();
        });
    } finally {
        globalThis.fetch = fetch;
        dispose_page_query_state();
    }
});

test('a watcher attached during failure holds updates until its key recovers', () => {
    withScheduler((flush, drain) => {
        const n = signal(1), tag = signal('a'), node = {};
        const total = memo(() => {
            if (!n.get()) throw new RangeError('zero');
            return n.get();
        });
        n.set(0);
        assert.throws(flush, /zero/);
        const cfg = () => ({
            key: [total.get()], live_key: true, fetcher: '/quote',
            options: { stale_time_ms: 60000 },
        });
        set_data([1], 'old');
        const query = register_query(cfg());
        const stop = watch_query_key(() => rebind_query(query, cfg()), [total], query);
        const off = bind_text(node, () => tag.get() + query.data(), [tag], [query]);
        tag.set('b');
        drain();
        assert.equal(node.textContent, 'aold');
        n.set(1);
        drain();
        assert.equal(node.textContent, 'bold');
        off();
        stop();
        dispose_page_query_state();
    });
});
