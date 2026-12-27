// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

// Browser-runtime acceptance coverage for linked-component SeedOnce props.
// Run with:
//
//     node rsjs/runtime/rsjs-runtime.seed-once-fragment.test.mjs
//
// The two-compilation Rust fixture proves that `signal(self.initial)` is
// classified as SeedOnce and that the linked owner does not install a live
// signal alias for it. This test executes the corresponding fragment
// initialization shape: the child reads its adjacent SSR seed into a new
// child-owned signal. It intentionally covers a static direct component site;
// dynamic/generic sites remain outside the supported contract.

import {
    bind_event,
    bind_input,
    bind_text,
    checked_int_add,
    dispose_all,
    inferred_signal,
    integer_signal,
    json_f32,
    read_signal_initials,
    signal_initial_integer,
} from './rsjs-runtime.js';

let failed = 0;
function assert(condition, message) {
    if (!condition) {
        console.error('FAIL:', message);
        failed += 1;
    }
}

function tick() {
    return Promise.resolve();
}

function seed_wrapper(name, initial, f32, wide) {
    const script = {
        tagName: 'SCRIPT',
        textContent: JSON.stringify({ signals: [initial], f32, wide }),
        getAttribute(attribute) {
            if (attribute === 'type') return 'application/json';
            if (attribute === 'data-rsjs-island') return name;
            return null;
        },
    };
    return {
        nextElementSibling: script,
        getAttribute(attribute) {
            if (attribute === 'data-rsjs-island-root') return name;
            return null;
        },
    };
}

function button() {
    const listeners = new Map();
    return {
        textContent: '',
        addEventListener(name, handler) {
            if (!listeners.has(name)) listeners.set(name, []);
            listeners.get(name).push(handler);
        },
        removeEventListener(name, handler) {
            listeners.set(
                name,
                (listeners.get(name) ?? []).filter((entry) => entry !== handler),
            );
        },
        dispatchEvent(event) {
            event.target ??= this;
            for (const handler of [...(listeners.get(event.type) ?? [])]) {
                handler(event);
            }
        },
    };
}

// This is the exact state-ownership shape emitted for the SeededCounter
// fragment in the linked-site fixture. In particular, `options.signals` is
// reserved for LiveRead aliases. A SeedOnce edge leaves this map empty, so the
// nullish fallback creates a fresh signal from the occurrence's adjacent seed.
function mount_seeded_counter(root, options = {}) {
    const disposers = [];
    const initials = read_signal_initials(options.seedRoot ?? root);
    const signal_overrides = options.signals ?? {};
    const local = signal_overrides[0] ?? integer_signal(
        signal_initial_integer(initials, 0, 0, 'u32'),
        'u32',
    );

    disposers.push(bind_text(root, () => local.get(), [local]));
    disposers.push(bind_event(root, 'click', () => {
        local.update((value) => checked_int_add(value, 1, 'u32'));
    }));

    return () => dispose_all(disposers, 'SeedOnce fragment bindings');
}

// A supplied SeedOnce value wins over the SSR value but still has the
// destination field's width. Remounting must construct a fresh local cell.
const floatRoot = seed_wrapper('untyped-float', 'inf', [0]);
const localFloat = inferred_signal(floatRoot, 0, null, { 0: -325377.12 });
assert(localFloat.get() === -325377.12, 'local reads preserve numeric query keys');
assert(localFloat._display_f32() === '-325377.13', 'attributes display the supplied f32');
// This shortest decimal would round to the adjacent f32 through Math.fround.
const tiny = new Float32Array(new Uint32Array([0x15ae43fd]).buffer)[0];
localFloat.set(json_f32(tiny));
assert(localFloat.peek() === json_f32(tiny), 'copying an f32 through its JSON digits preserves the original value');
localFloat.set(-0);
assert(localFloat._text_f32() === '-0.0' && localFloat._display_f32() === '-0',
    'a write keeps the signed zero for each renderer');
assert(inferred_signal(floatRoot, 0, null).get() === Infinity, 'a fresh mount decodes the original float');
assert(inferred_signal(seed_wrapper('string', 'inf'), 0, null).get() === 'inf',
    'unmarked strings keep their original type');

const optionalWide = inferred_signal(seed_wrapper('optional-wide', null, undefined, { 0: true }), 0, null);
assert(optionalWide.get() === null, 'a wide optional can start absent');
optionalWide.set(42);
assert(optionalWide.get() === 42n, 'the first present value keeps the optional integer representation');

const wideRoot = seed_wrapper('wide', '18446744073709551615', undefined, { 0: true });
const wide = inferred_signal(wideRoot, 0, null);
assert(wide.get() === 18446744073709551615n, 'an inferred u64 field retains its exact integer identity');
wide.set(42);
assert(wide.get() === 42n, 'small writes preserve the integer representation');
wide.update(n => n + 1n);
assert(wide.get() === 43n, 'updates receive the same integer representation');
wide.update(() => 7);
assert(wide.get() === 7n, 'updates normalize safe integer results');
let rejected = false;
try {
    wide.set(2 ** 53);
} catch (error) {
    rejected = error instanceof RangeError;
}
assert(rejected && wide.get() === 7n, 'an unsafe Number cannot replace an exact ID');
wide.set(null);
assert(wide.get() === null, 'an absent optional value stays null');
wide.set('9007199254740993');
assert(wide.get() === 9007199254740993n, 'a form control writes decimal digits without rounding');
assert(inferred_signal(wideRoot, 0, 1n, { 0: null }).get() === null,
    'an absent SeedOnce override wins over a present wide seed');
assert(inferred_signal(wideRoot, 0, null, { 0: 42n }).get() === 42n,
    'a supplied wide value wins over the server seed');
assert(inferred_signal(seed_wrapper('code', '18446744073709551615'), 0, null).get() === '18446744073709551615',
    'decimal strings are never promoted by their spelling');

// Numeric IDs and text IDs can have identical wire digits in the same row.
const entries = [{ id: '9007199254740993', code: '9007199254740993' }];
const rows = inferred_signal(seed_wrapper('rows', entries, undefined, { 0: [['*', 'id']] }), 0, null);
assert(rows.get()[0].id === 9007199254740993n && rows.get()[0].code === '9007199254740993',
    'nested wide paths do not promote string fields');
const current = rows.get();
rows.update(items => items);
assert(rows.get() === current, 'a no-op update keeps the original array');
rows.set([{ id: 42, code: '42' }]);
assert(rows.get()[0].id === 42n && rows.get()[0].code === '42', 'a row replacement preserves field types');
rejected = false;
try {
    rows.set([{ id: 2 ** 53, code: '42' }]);
} catch (error) {
    rejected = error instanceof RangeError;
}
assert(rejected && rows.get()[0].id === 42n, 'a rounded Number cannot replace a nested integer');

// An inferred float binding receives no width argument from the compiler.
// A pre-hydration edit wins, then partial inputs keep their exact spelling.
const amount = inferred_signal(seed_wrapper('amount', 5, [0]), 0, null);
const input = Object.assign(button(), { value: '0.70', defaultValue: '5.0' });
const disposeInput = bind_input(input, 'value', amount);
assert(input.value === '0.70' && amount.peek() === 0.7, 'a dirty inferred float is adopted without rewriting it');
for (const [text, expected] of [['', 0.7], ['-', 0.7], ['-3', -3], ['0.70', 0.7]]) {
    input.value = text;
    input.dispatchEvent({ type: 'input' });
    await tick();
    assert(input.value === text && amount.peek() === expected, 'preserve the edit ' + JSON.stringify(text));
}
const select = Object.assign(button(), {
    value: '1',
    selectedIndex: 0,
    size: 0,
    options: [
        { value: '1', selected: true, defaultSelected: false },
        { value: '0.70', selected: false, defaultSelected: false },
    ],
});
const disposeSelect = bind_input(select, 'value', amount);
assert(select.value === '0.70', 'implicit selection must not overwrite the edit from the text field');
amount.set(1);
await tick();
assert(select.value === '1' && input.value === '1.0', 'programmatic writes use each control’s spelling');
amount.set(0.7);
await tick();
assert(select.value === '0.70' && input.value === '0.7', 'compare option values at f32 width');
disposeSelect();
disposeInput();

const changed = inferred_signal(seed_wrapper('changed', 1, [0]), 0, null);
select.selectedIndex = 1;
select.options[0].selected = false;
select.options[1].selected = true;
const disposeChanged = bind_input(select, 'value', changed);
assert(changed.peek() === 0.7 && select.value === '0.70', 'adopt a real pre-hydration selection');
disposeChanged();

// Browsers can start either on the first option of a disabled optgroup
// or on the first enabled option after it. Neither is a user edit.
for (const selectedIndex of [0, 1]) {
    const grouped = Object.assign(button(), {
        value: selectedIndex === 0 ? '2' : '1', selectedIndex, size: 0,
        options: [
            { value: '2', parentElement: { tagName: 'OPTGROUP', disabled: true } },
            { value: '1' },
            { value: '0.70' },
        ],
    });
    const dispose = bind_input(grouped, 'value', changed);
    assert(grouped.value === '0.70' && changed.peek() === 0.7, 'ignore implicit selection in a grouped select');
    dispose();
}

const parent = integer_signal(7, 'u32');

const first_root = button();
const dispose_first = mount_seeded_counter(first_root, {
    seedRoot: seed_wrapper('seeded-counter-1', parent.get()),
    signals: Object.create(null),
});

assert(first_root.textContent === '7', 'the first child samples the parent value at mount');

// A control mount uses the same fragment machinery with an explicit LiveRead
// override. Its output must follow the parent, proving the harness would catch
// an accidental SeedOnce-to-LiveRead alias.
const live_control_root = button();
const dispose_live_control = mount_seeded_counter(live_control_root, {
    seedRoot: seed_wrapper('live-control', 0),
    signals: { 0: parent },
});
assert(live_control_root.textContent === '7', 'the LiveRead control observes the parent signal');

first_root.dispatchEvent({ type: 'click' });
await tick();
assert(first_root.textContent === '8', 'the child mutates its independently owned local signal');

parent.set(40);
await tick();
assert(
    first_root.textContent === '8',
    'a later parent write must not reset or alias the mounted child local signal',
);
assert(
    live_control_root.textContent === '40',
    'the LiveRead control must observe the same parent write',
);

dispose_first();

const second_root = button();
const dispose_second = mount_seeded_counter(second_root, {
    seedRoot: seed_wrapper('seeded-counter-2', parent.get()),
    signals: Object.create(null),
});
assert(
    second_root.textContent === '40',
    'a fresh occurrence samples the then-current parent value into fresh local state',
);

parent.set(41);
await tick();
assert(
    second_root.textContent === '40',
    'the fresh occurrence also stops observing the parent after initialization',
);
assert(
    live_control_root.textContent === '41',
    'the control keeps proving parent writes and scheduler flushes are observable',
);

dispose_second();
dispose_live_control();

if (failed > 0) process.exit(1);
console.log('rsjs SeedOnce fragment runtime tests passed');
