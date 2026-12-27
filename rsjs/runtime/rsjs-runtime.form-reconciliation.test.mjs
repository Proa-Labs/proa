// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

// Dirty form-control reconciliation before deferred owner activation.
//
// Run with:
//
//     node rsjs/runtime/rsjs-runtime.form-reconciliation.test.mjs

let failed = 0;

function assert(condition, message) {
    if (!condition) {
        console.error('FAIL:', message);
        failed += 1;
    }
}

function control(initial, defaults = {}) {
    const listeners = new Map();
    let value = initial;
    let writes = 0;
    const node = {
        defaultValue: defaults.defaultValue ?? initial,
        checked: defaults.checked ?? false,
        defaultChecked: defaults.defaultChecked ?? defaults.checked ?? false,
        selected: defaults.selected ?? false,
        defaultSelected: defaults.defaultSelected ?? defaults.selected ?? false,
        textContent: defaults.textContent ?? '',
        options: defaults.options,
        addEventListener(name, listener) {
            let set = listeners.get(name);
            if (set === undefined) {
                set = new Set();
                listeners.set(name, set);
            }
            set.add(listener);
        },
        removeEventListener(name, listener) {
            listeners.get(name)?.delete(listener);
        },
        getAttribute(name) {
            return name === 'data-rsjs-ssr-text'
                ? (defaults.ssrText ?? null)
                : null;
        },
        edit(next) {
            value = next;
            for (const listener of listeners.get('input') ?? []) listener();
        },
        listenerCount() {
            let count = 0;
            for (const set of listeners.values()) count += set.size;
            return count;
        },
        writes() {
            return writes;
        },
    };
    Object.defineProperty(node, 'value', {
        get() {
            return value;
        },
        set(next) {
            writes += 1;
            value = String(next);
        },
        enumerable: true,
    });
    return node;
}

const root = {};
globalThis.document = {
    readyState: 'complete',
    body: root,
    documentElement: root,
    addEventListener() {},
    removeEventListener() {},
    querySelectorAll(selector) {
        return selector.includes('FormOwner') ? [root] : [];
    },
};

const {
    bind_input,
    integer_signal,
    dispose_hydrated,
    hydrate,
    signal,
} = await import('./rsjs-runtime.js');

{
    const node = control('Andy', { defaultValue: 'Andrew' });
    const value = signal('Andrew');
    const dispose = bind_input(node, 'value', value);
    assert(value.peek() === 'Andy', 'dirty input value is adopted into the signal');
    assert(node.value === 'Andy', 'dirty input value is not restored to the SSR seed');
    assert(node.writes() === 0, 'dirty matching input does not receive a no-op write');
    dispose();
}

{
    const node = control('Andrew', { defaultValue: 'Andrew' });
    const value = signal('Amy');
    const dispose = bind_input(node, 'value', value);
    assert(value.peek() === 'Amy', 'untouched input keeps the current cell value');
    assert(node.value === 'Amy', 'current cell value wins for an untouched input');
    dispose();
}

{
    const node = control('', {
        checked: true,
        defaultChecked: false,
    });
    const value = signal(false);
    const dispose = bind_input(node, 'checked', value);
    assert(value.peek() === true, 'dirty checked state is adopted');
    assert(node.checked === true, 'dirty checkbox is not reset');
    dispose();
}

{
    const options = [
        { selected: false, defaultSelected: true },
        { selected: true, defaultSelected: false },
    ];
    const node = control('b', { defaultValue: 'a', options });
    const value = signal('a');
    const dispose = bind_input(node, 'value', value);
    assert(value.peek() === 'b', 'dirty select option state is adopted');
    dispose();
}

{
    const options = [
        { value: '1', selected: true, defaultSelected: true },
        { value: '0.70', selected: false, defaultSelected: false },
    ];
    const node = control('1', { options });
    const value = signal(1, Math.fround);
    const dispose = bind_input(node, 'value', value, undefined, true, 'f32');
    assert(node.writes() === 0, 'hydration preserves the selected option spelling');
    value.set(0.7);
    await Promise.resolve();
    assert(node.value === '0.70', 'a float update selects the matching option by its exact string');
    dispose();
}

// A partial edit is local to the input. Equal signal writes remain no-ops.
for (const draft of ['', '-', '10.00']) {
    const price = signal(10);
    const field = control(draft, { defaultValue: '10.0' });
    const dispose = bind_input(field, 'value', price, undefined, true, 'f64');
    assert(price.peek() === 10, 'a partial edit keeps the last valid number');
    price.set(10);
    await Promise.resolve();
    assert(field.value === draft && field.writes() === 0, 'an equal write leaves the edit in place');
    price.set(12);
    await Promise.resolve();
    assert(field.value === '12.0', 'a changed number refreshes the control');
    dispose();
}

// A range can expose "10" for the server's value="10.0". Only a slider
// that actually moved should supersede an earlier edit to its sibling.
for (const [defaultValue, position, expected] of [['10.0', '10', 7], ['10.5', '11', 7], ['10.0', '8', 8]]) {
    const price = signal(Number(defaultValue));
    const field = control('7.00', { defaultValue });
    const slider = control(position, { defaultValue });
    slider.type = 'range';
    // Model a native slider with min=0 and step=1.
    slider.cloneNode = () => ({
        get value() { return String(this.valueAsNumber); },
        set value(raw) { this.valueAsNumber = Math.round(Number(raw)); },
    });
    const unregister = hydrate('FormOwner', (_root, resources) => {
        resources.push(bind_input(field, 'value', price, undefined, true, 'f64'));
        resources.push(bind_input(slider, 'value', price, undefined, true, 'f64'));
    });
    assert(price.peek() === expected, 'only a moved slider changes the shared float on hydration');
    assert(field.value === (expected === 7 ? '7.00' : '8.0'), 'keep the typed spelling until a real change');
    assert(Number(slider.value) === expected, 'the slider follows the reconciled number');
    unregister();
}

{
    const node = control('', {
        textContent: 'edited',
        ssrText: 'server',
    });
    const value = signal('server');
    const dispose = bind_input(node, 'textContent', value);
    assert(value.peek() === 'edited', 'dirty contenteditable text is adopted');
    assert(node.textContent === 'edited', 'dirty contenteditable text is preserved');
    dispose();
}

{
    const edited = control('typed', { defaultValue: 'server' });
    const untouched = control('server', { defaultValue: 'server' });
    const shared = signal('server');
    let first_binding_deferred = false;

    const unregister = hydrate('FormOwner', (_root, resources) => {
        resources.push(bind_input(edited, 'value', shared));
        first_binding_deferred = untouched.value === 'server';
        resources.push(bind_input(untouched, 'value', shared));
    });

    assert(first_binding_deferred, 'owner defers first DOM commits until every control reconciles');
    assert(shared.peek() === 'typed', 'owner reconciliation adopts dirty state synchronously');
    assert(edited.value === 'typed', 'owner preserves the edited control');
    assert(edited.writes() === 0, 'owner performs no no-op write to the edited control');
    assert(untouched.value === 'typed', 'owner updates untouched controls from final state');
    assert(edited.listenerCount() === 2, 'owner installed edit listeners');

    unregister();
    assert(edited.listenerCount() === 0, 'owner disposal removes edited-control listeners');
    assert(untouched.listenerCount() === 0, 'owner disposal removes untouched-control listeners');
}

// Integer edits never pass a string into a checked setter, including
// before hydration. Keep the user's spelling until a different write.
for (const [domain, initial, low, high, below, above] of [
    ['i32', 7, -2147483648, 2147483647, '-2147483649', '2147483648'],
    ['u32', 7, 0, 4294967295, '-1', '4294967296'],
    ['i64', 7n, -9223372036854775808n, 9223372036854775807n,
        '-9223372036854775809', '9223372036854775808'],
    ['u64', 7n, 0n, 18446744073709551615n, '-1', '18446744073709551616'],
]) {
    const node = control('-', { defaultValue: '7' });
    const cell = integer_signal(initial, domain);
    const dispose = bind_input(node, 'value', cell);
    assert(cell.peek() === initial && node.value === '-', domain + ' preserves a partial edit');
    for (const invalid of ['', '-', '+', '1e3', '0x10', '3.0', ' 4', below, above, '9'.repeat(500)]) {
        node.edit(invalid);
        assert(cell.peek() === initial && node.value === invalid, domain + ' rejects ' + invalid);
    }
    node.edit('+' + '0'.repeat(200) + high);
    const spelling = node.value;
    const writes = node.writes();
    await Promise.resolve();
    assert(cell.peek() === high && node.value === spelling && writes === node.writes(), domain + ' keeps caret');
    node.edit(String(low));
    await Promise.resolve();
    assert(cell.peek() === low, domain + ' accepts lower bound');
    node.edit('');
    cell.set(initial);
    await Promise.resolve();
    assert(node.value === '7', domain + ' later write replaces partial edit');
    dispose();
    node.edit('5');
    assert(cell.peek() === initial, domain + ' disposed binding ignores edits');
}

// A pending reset cannot affect a disposed or replacement owner. Each tree
// releases its capture listeners after the last binding goes away.
{
    const form = {};
    const listeners = new Map();
    const doc = {
        addEventListener(name, fn) { listeners.set(name, fn); },
        removeEventListener(name, fn) {
            if (listeners.get(name) === fn) listeners.delete(name);
        },
    };
    const node = Object.assign(control('old'), { form, ownerDocument: doc });
    const old = signal('old');
    const dispose = bind_input(node, 'value', old);
    listeners.get('reset')({ target: form });
    dispose();
    assert(!listeners.size, 'last binding releases its capture listeners');
    const current = signal('current');
    const cleanup = bind_input(node, 'value', current, undefined, false);
    node.value = 'default';
    await new Promise(resolve => setTimeout(resolve, 0));
    assert(old.peek() === 'old' && current.peek() === 'current', 'stale reset skipped');
    const reset = listeners.get('reset');
    const wait = () => new Promise(resolve => setTimeout(resolve, 0));
    const event = { target: form };
    reset(event);
    current.set('later');
    event.defaultPrevented = true;
    await wait();
    assert(node.value === 'later', 'a canceled reset still mirrors pending writes');
    node.edit('dirty');
    reset({ target: form });
    node.value = 'default';
    reset({ target: form, defaultPrevented: true });
    await wait();
    assert(current.peek() === 'default', 'a pending mirror never overwrites a native reset');
    reset({ target: form });
    node.value = 'default';
    current.set('next');
    await wait();
    assert(node.value === 'next', 'a later write takes precedence over a reset');
    reset({ target: form });
    node.value = 'default';
    current.set('intermediate');
    current.set('next');
    await wait();
    assert(current.peek() === 'next' && node.value === 'next', 'two later writes can return to the starting value');
    reset({ target: form });
    node.value = 'default';
    current.set('next');
    await wait();
    assert(current.peek() === 'default', 'a no-op set does not cancel a native reset');
    cleanup();

    const failed = signal('old');
    const problem = new Error('custom cell');
    failed.set = () => { throw problem; };
    const sibling = signal('old');
    const fields = [failed, sibling].map(cell => {
        const field = Object.assign(control('old'), { form, ownerDocument: doc });
        const off = bind_input(field, 'value', cell);
        field.value = 'default';
        return { field, off };
    });
    const native_timer = globalThis.setTimeout;
    let task;
    try {
        globalThis.setTimeout = fn => { task = fn; };
        listeners.get('reset')({ target: form });
    } finally {
        globalThis.setTimeout = native_timer;
    }
    let reported;
    try { task(); } catch (error) { reported = error; }
    assert(reported === problem, 'reset reports a custom cell failure');
    assert(sibling.peek() === 'default', 'other reset controls still reconcile');
    sibling.set('next');
    await Promise.resolve();
    assert(fields[1].field.value === 'next', 'a failed peer does not leave a pending reset');
    for (const { off } of fields) off();

    const options = [{ value: '' }, { value: '23' }];
    const select = Object.assign(control('23', { options }), { form, ownerDocument: doc });
    const selection = integer_signal(23, 'i32');
    const release = bind_input(select, 'value', selection);
    listeners.get('reset')({ target: form });
    select.value = '';
    await wait();
    assert(selection.peek() === 23 && select.value === '', 'a blank placeholder keeps the last valid number');
    release();

    // Setting the signal to its default and resetting in the same handler
    // must retire the previous edit, even when the restored DOM is exact.
    for (const [cell, width] of [[integer_signal(2, 'u32'), null], [signal(2), 'f64']]) {
        const field = Object.assign(control('2'), { form, ownerDocument: doc });
        const off = bind_input(field, 'value', cell, undefined, true, width);
        field.edit('3');
        await Promise.resolve();
        cell.set(2);
        listeners.get('reset')({ target: form });
        field.value = '2';
        await wait();
        cell.set(3);
        await Promise.resolve();
        assert(field.value === (width ? '3.0' : '3'), 'reset retires the earlier numeric edit');
        field.edit('009');
        await Promise.resolve();
        cell.set(5);
        listeners.get('reset')({ target: form });
        field.value = '2';
        cell.set(9);
        await wait();
        assert(field.value === (width ? '9.0' : '9'), 'a post-reset write can return to the prior edit');
        off();
    }

    for (const initial of [null, 7]) {
        const cell = signal(initial);
        const control_node = Object.assign(control(String(initial ?? '')), { form, ownerDocument: doc });
        const off = bind_input(control_node, 'value', cell);
        listeners.get('reset')({ target: form });
        await wait();
        assert(cell.peek() === initial, 'an untouched value keeps its type after a reset');
        off();
    }
}

dispose_hydrated();

if (failed > 0) {
    process.exit(1);
}

console.log('All form reconciliation tests passed.');
