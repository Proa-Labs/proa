// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

import { assert, assetIdFromSnapshot, finish, importSnapshot, installDocument, makeElement } from './harness.mjs';

const snapshot = 'rsjs_conformance/snapshots/expressions/reactive_text.island.js';
const id = await assetIdFromSnapshot(snapshot);
const root = makeElement('rsjs-island', { id });
const section = makeElement('section');
const button = makeElement('button', { 'data-rsjs-handler': '1' });
const subtotal = makeElement('p', { 'data-rsjs-bind': '3' });
const mixed = makeElement('p', { 'data-rsjs-attr': '4' });
const slot = makeElement('span', { 'data-rsjs-bind': '6' });
const conditional = makeElement('p', { 'data-rsjs-bind': '8' });
const constants = makeElement('p', { 'data-rsjs-bind': '9' });
const ratio = makeElement('p', { 'data-rsjs-bind': '10' });
const size = makeElement('p', { 'data-rsjs-bind': '11' });
const transformed = makeElement('p', { 'data-rsjs-bind': '12', 'data-rsjs-attr': '12' });
const sampled = makeElement('p', { 'data-rsjs-bind': '13' });
const boolText = makeElement('p', { 'data-rsjs-bind': '14', 'data-rsjs-attr': '14' });
const boolAlias = makeElement('p', { 'data-rsjs-bind': '15', 'data-rsjs-attr': '15' });
mixed.textContent = 'Before / After'; // Static sibling content must stay owned by this parent.
mixed.appendChild(slot);
for (const child of [button, subtotal, mixed, conditional, constants, ratio, size, transformed, sampled, boolText, boolAlias]) section.appendChild(child);
root.appendChild(section);
const host = makeElement('body');
host.appendChild(root);
const seed = makeElement('script', { type: 'application/json', 'data-rsjs-island': id });
seed.textContent = '{"signals":[1,"<tag & value>",true,"fallback",0,1,0,"1",1.25,true]}';
host.appendChild(seed);
installDocument(root);
await importSnapshot(snapshot, 'reactive-text.mjs');

assert(subtotal.textContent === 'Subtotal: $1.05', `initial cents formatting: ${subtotal.textContent}`);
assert(slot.textContent === '{<tag & value>} 1 <tag & value>', `raw DOM text: ${slot.textContent}`);
assert(mixed.getAttribute('title') === 'Quantity 1', 'formatted attributes hydrate');
assert(conditional.textContent === '<tag & value> <tag & value>', 'conditional signal reads can repeat without moving their SSR values');
assert(constants.textContent === '1 05 ffffffff 0xFFFFFFFFFFFFFFFF', `literal Rust widths survive formatting: ${constants.textContent}`);
assert(ratio.textContent === 'Ratio 0.0', `bare float preserves server spelling: ${ratio.textContent}`);
assert(size.textContent === 'Size 1.2 MB    +1.250|00001.25', `float precision, sign and padding: ${size.textContent}`);
assert(transformed.getAttribute('title') === '        <tag & v', 'conditional formatted strings retain precision and width');
assert(sampled.textContent === '1 1', 'opaque String seeds are safe in conditional arguments');
assert(boolText.getAttribute('title') === 'Active: ', 'native bool attribute matches SSR');
assert(boolAlias.getAttribute('title') === 'Active: ' && boolAlias.getAttribute('data-state') === 'Active: ', 'unknown bool alias attributes match SSR');
button.dispatchEvent({ type: 'click', target: button });
await Promise.resolve();
assert(boolText.textContent === 'false', 'body text displays false');
assert(boolAlias.textContent === 'Active: false', 'body alias displays false');
assert(boolText.getAttribute('title') === 'Active: ', 'attribute suppresses false');
assert(boolAlias.getAttribute('title') === 'Active: ', 'unknown alias suppresses false');
assert(subtotal.textContent === 'Subtotal: $2.10', `updated cents formatting: ${subtotal.textContent}`);
assert(slot.textContent === '{<new & value>} 2 <new & value>', 'both signal dependencies update');
assert(mixed.getAttribute('title') === 'Quantity 2', 'formatted attributes stay reactive');
assert(mixed.textContent === 'Before / After', 'updates leave static sibling content alone');
assert(conditional.textContent === 'fallback <new & value>', 'conditional reads update to the other signal');
assert(transformed.textContent === 'FALLBACK <new & value>', 'owned string transform branches stay reactive');
assert(transformed.getAttribute('title') === '        FALLBACK', 'owned string transforms keep attribute formatting');
assert(ratio.textContent === 'Ratio inf', `positive infinity keeps Rust spelling: ${ratio.textContent}`);
assert(sampled.textContent === '<new & value> 1', 'opaque String seeds can select another live signal');
button.dispatchEvent({ type: 'click', target: button });
await Promise.resolve();
assert(boolText.textContent === 'true' && boolAlias.textContent === 'Active: true', 'body text displays true after update');
assert(boolText.getAttribute('title') === 'Active: ' && boolAlias.getAttribute('title') === 'Active: ', 'attributes suppress true after update');
assert(ratio.textContent === 'Ratio -inf', `negative infinity keeps Rust spelling: ${ratio.textContent}`);
assert(transformed.textContent === '<new & value> <new & value>', 'owned branches can switch back to borrowed signal text');
assert(sampled.textContent === '1 1', 'opaque conditional branches preserve sampled signal state');
for (let i = 0; i < 7; i++) button.dispatchEvent({ type: 'click', target: button });
await Promise.resolve();
assert(subtotal.textContent === 'Subtotal: $10.50', `batched formatting across digit widths: ${subtotal.textContent}`);
assert(constants.textContent === '10 05 ffffffff 0xFFFFFFFFFFFFFFFF', 'typed constant formatting survives updates');

const floatSnapshot = 'rsjs_conformance/snapshots/expressions/formatted_float.island.js';
const floatId = await assetIdFromSnapshot(floatSnapshot);

async function hydrateFloats(signals, inputValue = '', defaultValue = inputValue) {
  const host = makeElement('body');
  const root = makeElement('rsjs-island', { 'data-rsjs-island-root': floatId });
  const section = makeElement('section');
  const button = makeElement('button', { 'data-rsjs-handler': '1' });
  section.appendChild(button);
  const fields = ['difference', 'sum', 'conditional', 'product', 'conditionalSum', 'comparison', 'threshold', 'branches', 'special'];
  const nodes = {};
  for (const [index, name] of fields.entries()) {
    nodes[name] = makeElement('p', { 'data-rsjs-bind': String(index + 3) });
    section.appendChild(nodes[name]);
  }
  nodes.difference.setAttribute('data-rsjs-attr', '3');
  nodes.special.setAttribute('data-rsjs-attr', '11');
  const input = makeElement('input', { 'data-rsjs-input-value': '12' });
  input.value = inputValue;
  input.defaultValue = defaultValue;
  section.appendChild(input);
  const doubleInput = makeElement('input', { 'data-rsjs-input-value': '13' });
  section.appendChild(doubleInput);
  const price = makeElement('input', { type: 'number', 'data-rsjs-input-value': '14' });
  price.value = price.defaultValue = '10.0';
  section.appendChild(price);
  root.appendChild(section);
  host.appendChild(root);
  const seed = makeElement('script', { type: 'application/json', 'data-rsjs-island': floatId });
  seed.textContent = JSON.stringify({ signals: [...signals, 10] });
  host.appendChild(seed);
  installDocument(root);
  await importSnapshot(floatSnapshot, 'formatted-float.mjs');
  assert(price.value === '10.0', 'a literal f64 input keeps its server spelling at hydration');
  return { button, input, doubleInput, ...nodes };
}

// The wire decimal for the next f32 above 1 is inexact in JavaScript.
// The first subtraction must see the reconstructed f32, even before a write.
const floats = await hydrateFloats([1.0000001, 1, 'NaN', true]);
assert(floats.difference.textContent === '+0.00000011920929', 'hydrate f32 seeds before subtraction');
assert(floats.sum.textContent === '+2', 'round the sum of adjacent f32 values to even');
assert(floats.product.textContent === '0.300000042', 'round nested f32 arithmetic before multiplication');
assert(floats.threshold.textContent === '+1', 'compare against an f32 literal expression');
assert(floats.branches.textContent === '1.000000000|1.000000119', 'infer f32 for either conditional comparison operand');
assert(floats.special.textContent === 'NaN', 'restore a NaN seed');
floats.button.dispatchEvent({ type: 'click', target: floats.button });
await Promise.resolve();
assert(floats.branches.textContent === '1.000000238|1.000000000', 're-evaluate both comparisons after a write');
assert(floats.conditionalSum.textContent === '0.300000012', 'infer f32 in the selected literal-only arm');

const even = await hydrateFloats([1, 1, 'inf', true]);
assert(even.input.value === '1.0' && even.difference.getAttribute('data-level') === '1',
  'input values and ordinary attributes retain their distinct server spellings');
even.button.dispatchEvent({ type: 'click', target: even.button });
await Promise.resolve();
assert(even.difference.textContent === '+0', 'two half-ULP additions must each round back to 1');
assert(even.special.textContent === '+inf', 'restore a positive infinity seed');

const tiny = await hydrateFloats([1e-45, 1e-45, '-inf', false]);
assert(tiny.sum.textContent === `+0.${'0'.repeat(44)}3`, 'add two minimum f32 subnormals after hydration');
assert(tiny.special.textContent === '-inf', 'restore a negative infinity seed');

const edited = await hydrateFloats([0.1, 1, 0, true], '0.1');
assert(edited.difference.getAttribute('data-level') === '0.1', 'attributes use f32 Display digits');
assert(edited.input.value === '0.1', 'hydration keeps the server input value');
for (const value of ['0.70', '', '-']) {
  edited.input.value = value;
  edited.input.dispatchEvent({ type: 'input', target: edited.input });
  await Promise.resolve();
  assert(edited.input.value === value, 'do not replace a partial or padded edit');
  assert(edited.difference.getAttribute('data-level') === '0.7', 'only numeric edits update the f32 signal');
}
const saved = new Map();
globalThis.window = { localStorage: { setItem: (k, v) => saved.set(k, v), removeItem: k => saved.delete(k) } };
edited.button.dispatchEvent({ type: 'click', target: edited.button });
await Promise.resolve();
assert(saved.get('current') === '0.7', 'a local keeps f32 comparison width and storage digits');
assert(saved.get('matched') === '0.7', 'match literals take f32 width from the scrutinee');
assert(edited.input.value === '0.7000001', 'a subsequent signal update refreshes the input');
const dirty = await hydrateFloats([1, 1, 0, true], '0.10', '1.0');
assert(dirty.input.value === '0.10' && dirty.difference.getAttribute('data-level') === '0.1',
  'adopt edits made before hydration without moving the caret');
for (const value of ['2.50', '', '-']) {
  dirty.doubleInput.value = value;
  dirty.doubleInput.dispatchEvent({ type: 'input', target: dirty.doubleInput });
  await Promise.resolve();
  assert(dirty.doubleInput.value === value, 'preserve the f64 input while editing');
  assert(dirty.special.textContent === '+2.5', 'preserve the last valid f64 value');
  assert(dirty.special.getAttribute('title') === '3.50', 'f64 input plus one adds numerically');
}
finish('rsjs conformance runtime reactive text');
