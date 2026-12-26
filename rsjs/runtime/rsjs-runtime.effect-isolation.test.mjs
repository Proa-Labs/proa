// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

import assert from 'node:assert/strict';
import test from 'node:test';
import {
    batch, bind_component_lifecycle, bind_conditional, bind_list, bind_text, memo, signal,
} from './rsjs-runtime.js';

// Catch the exception that would otherwise escape a real microtask. Keep this
// interception synchronous so it never affects the host or another test.
function withScheduler(run) {
    const enqueue = globalThis.queueMicrotask;
    const jobs = [];
    globalThis.queueMicrotask = fn => jobs.push(fn);
    try {
        run(() => {
            assert.equal(jobs.length, 1, 'expected one scheduled flush');
            jobs.shift()();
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
