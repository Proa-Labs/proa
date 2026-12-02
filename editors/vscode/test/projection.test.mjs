// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: MIT OR Apache-2.0

import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { project, applyChanges, safeRange } from '../src/projection.mjs';
import { Bridge } from '../src/protocol.mjs';

const source = 'fn show() { md_sync! { r###"**{a.user_name.as_str()}** · via {client}"### }; }';
const uri = 'file:///project/src/lib.rs';

test('CommonMark code contexts match the shared compiler corpus', () => {
  const cases = JSON.parse(readFileSync(new URL('../../../proa_dsl/tests/fixtures/markdown_contexts.json', import.meta.url), 'utf8'));
  for (const fixture of cases) {
    const text = 'md_sync! { r#####"' + fixture.markdown + '"##### }';
    const projection = project(text);
    const actual = projection.templates.flatMap(template => template.expressions.map(range => text.slice(range.start + 1, range.end - 1).trim().replace(/\s+/gu, ' ')));
    assert.deepEqual(actual, fixture.slots.map(slot => slot.replace(/\s+/gu, ' ')), fixture.name);
    assert.equal(projection.text.length, text.length, fixture.name);
    assert.deepEqual([...projection.text.matchAll(/\r?\n/g)].map(match => match.index), [...text.matchAll(/\r?\n/g)].map(match => match.index), fixture.name);
  }
});
function range(start, end = start) { return { start: { line: 0, character: start }, end: { line: 0, character: end } }; }
function bridgeFor(text = source) {
  const bridge = new Bridge();
  bridge.fromClient({ method: 'textDocument/didOpen', params: { textDocument: { uri, text, version: 1 } } });
  return bridge;
}

test('exposes expressions as token composition at their original positions', () => {
  const result = project(source);
  assert.equal(result.text, source.replace('r###"**', '       ').replace('** · via ', '         ').replace('"###', '    '));
  assert.equal(result.text.indexOf('a.user_name'), source.indexOf('a.user_name'));
  assert.equal(result.templates.length, 1);
  assert.equal(result.templates[0].expressions.length, 2);
});

test('preserves UTF-16 positions, CRLF, and surrounding Rust', () => {
  const text = 'fn show() {\r\n  proa_macros::md! [r#"🦀 café · {data.名}\r\n{next}"#];\r\n}\r\n';
  const result = project(text);
  assert.equal(result.text.length, text.length);
  assert.deepEqual([...result.text.matchAll(/\r?\n/g)].map(x => x.index), [...text.matchAll(/\r?\n/g)].map(x => x.index));
  assert.equal(result.text.indexOf('data.名'), text.indexOf('data.名'));
  assert.ok(result.text.startsWith('fn show() {\r\n  proa_macros::md! ['));
});

test('ignores Markdown fences, inline code, and escaped braces', () => {
  const text = 'md_sync! { r###"\n```rust\n{not_rust}\n```\n~~~\n{also_literal}\n~~~\n`{literal}` `` `{other}` `` {{escaped}} {a.name}\n"### }';
  const result = project(text);
  assert.equal(result.templates[0].expressions.length, 1);
  assert.ok(result.text.includes('{a.name}'));
  assert.ok(!result.text.includes('literal'));
  assert.ok(!result.text.includes('escaped'));
});

test('balances nested Rust blocks, raw strings, chars, and nested comments', () => {
  const text = 'md! { r###"{foo({ let x = r#"}"#; /* } /* { */ */ x }, \'}\')} {&\'a_ref}"### }';
  const result = project(text);
  assert.equal(result.templates[0].expressions.length, 2);
  assert.ok(result.text.includes('foo({ let x = r#"}"#; /* } /* { */ */ x }, \'}\')'));
});

test('quoted fences preserve braces and stop at their containing quote boundary', () => {
  for (const body of [
    '> ~~~text\n> {{literal}} {not_rust\n> ~~~\n{a.name}',
    '> ```text\n> {{literal}} {not_rust\n> ```\n{a.name}',
    '> > ~~~text\n> > {{literal}} {not_rust\n> > ~~~\n{a.name}',
    '> ~~~text\n> {{literal}} {not_rust\n{a.name}',
    '> > ~~~text\n> > {{literal}} {not_rust\n> {a.name}',
    '> ~~~~text\n> ~~~\n> {{literal}} {not_rust\n> ~~~~\n{a.name}',
    '> ~~~text\n> ~~~\u00a0\n> {{literal}} {not_rust\n> ~~~\n{a.name}',
  ]) {
    for (const newline of ['\n', '\r\n']) {
      const text = ('md_sync! { r###"\n    ' + body.replaceAll('\n', '\n    ') + '\n    "### }').replaceAll('\n', newline);
      const result = project(text);
      assert.equal(result.templates[0].expressions.length, 1, body);
      assert.equal(result.text.indexOf('{a.name}'), text.indexOf('{a.name}'));
      assert.ok(!result.text.includes('literal'));
      assert.ok(!result.text.includes('not_rust'));
    }
  }
});

test('brace escapes, backslashes, and block slots match the compiler', () => {
  const text = 'md_sync! { r#"{{name}} {{{name}}} \\{name} \\{{name}} `{{name}}` {{ name }} { { name } }"# }';
  const result = project(text);
  assert.equal(result.templates[0].expressions.length, 3);
  assert.equal(result.text.length, text.length);
  for (const slot of result.templates[0].expressions) {
    assert.equal(result.text.slice(slot.start, slot.end), text.slice(slot.start, slot.end));
  }
});

test('leaves comments, unrelated literals/macros, and token composition alone', () => {
  for (const text of [
    '// md_sync! { r#"{x}"# }', '/* outer /* md! { r#"{x}"# } */ */',
    'let s = r###"md! { r#"{x}"# }"###;', 'other! { r#"{x}"# }',
    'md! { "prefix" {x} }', 'md! { "{x}" }', 'md! { r#"{name}"#, name = a.name }',
    'my_md! { r#"{x}"# }',
  ]) assert.equal(project(text).text, text, text);
});

test('projects control-flow slots verbatim and hides the Markdown around them', () => {
  const text = 'md! { r#"Intro {for x in xs { md! { "- " {x.name} " " {if x.ready { md! { "Yes " {x.value} } } else if flag { other } else { "No" }} } }} done"# }';
  const result = project(text);
  assert.equal(result.text.length, text.length);
  for (const expr of ['for x in xs', 'x.name', 'if x.ready', 'x.value', 'else if flag', 'other']) {
    assert.equal(result.text.indexOf(expr), text.indexOf(expr));
    assert.ok(safeRange(result, range(text.indexOf(expr), text.indexOf(expr) + expr.length)));
  }
  assert.ok(!result.text.includes('Intro'));
  assert.ok(!result.text.includes('done'));
  assert.ok(!safeRange(result, range(text.indexOf('Intro'))));
  assert.equal(project('md! { r#"{unfinished"# }').text, 'md! { r#"{unfinished"# }');
});

test('keeps if-let bindings and incomplete Rust expressions inside control flow visible', () => {
  const text = 'md_sync! { r#"{if let Some(a) = value { a. } else { "None" }}"# }';
  const result = project(text);
  assert.ok(result.text.includes('if let Some(a) = value'));
  assert.ok(!result.text.includes('md_sync'));
  assert.ok(result.text.includes('{ a. }'));
  assert.equal(result.text.indexOf('a.'), text.indexOf('a.'));
});

test('uses a position-preserving Rust block for incomplete fields until the macro can expand', () => {
  for (const macro of ['md_sync!', 'proa_macros::md!', '::proa_macros::md_sync!']) {
    const text = `fn f() { ${macro}[r###"🦀 {a.} {for row in rows { md_sync! { "- " {row.name} } }}"###]; }`;
    const projection = project(text);
    assert.equal(projection.text.length, text.length);
    assert(!projection.text.includes('md') || projection.text.indexOf('md') > text.indexOf('{for'));
    assert.equal(projection.text.indexOf('a.;'), text.indexOf('a.}'));
    assert.equal(projection.text.indexOf('row.name'), text.indexOf('row.name'));
    assert(projection.text.includes('for row in rows'));
    assert(project(text.replace('{a.}', '{a.name}')).text.includes(macro));
  }
  assert(project('return ::proa_macros::md_sync! { r#"{a.}"# };').text.startsWith('return '));
});

test('dots inside Rust strings, characters, and comments do not mark a slot unfinished', () => {
  for (const text of [
    'md_sync! { r#"{format!("a.}")}"# }',
    'md_sync! { r#"{value /* a. */ .name}"# }',
    "md_sync! { r#\"{name.trim_end_matches('.')}\"# }",
    'md_sync! { r#"{if ready { r"end." } else { "none" }}"# }',
  ]) {
    assert.ok(project(text).text.includes('md_sync!'), text);
  }
  assert.ok(!project('md_sync! { r#"{value /* a.} */ .}"# }').text.includes('md_sync!'));
  assert.ok(!project('md_sync! { r#"{if ready { value. } else { "none" }}"# }').text.includes('md_sync!'));
});

test('nested template literals inside a slot stay verbatim while outer prose is hidden', () => {
  const text = 'md_sync! { r#"Read on. {for item in items { md_sync! { r"[docs](https://example.com) — don\'t forget " {item.name} } }}"# }';
  const result = project(text);
  assert.ok(result.templates.length);
  assert.ok(result.text.includes('https'));
  assert.ok(!result.text.includes('Read on.'));
  assert.equal(result.text.indexOf('item.name'), text.indexOf('item.name'));
});

test('recognizes fences after template indentation and ignores backticks in invalid fence info', () => {
  const text = 'md! { r#"\n    ```rust\n    {literal}\n    ```\n    {a.name}\n    "# }';
  assert.equal(project(text).templates[0].expressions.length, 1);
  const invalid = 'md! { r#"\n```rust `info`\n{x.name}\n"# }';
  assert.ok(project(invalid).text.includes('{x.name}'));
});

test('retains the source document across incremental edits and removes stale projections', () => {
  const bridge = bridgeFor();
  const start = source.indexOf('user_name');
  const change = { range: range(start, start + 9), text: 'note' };
  const expected = applyChanges(source, [change]);
  const result = bridge.fromClient({ method: 'textDocument/didChange', params: { textDocument: { uri, version: 2 }, contentChanges: [change] } });
  assert.equal(bridge.documents.get(uri).source, expected);
  assert.equal(result.forward.params.contentChanges[0].text, project(expected).text);
  bridge.fromClient({ method: 'textDocument/didChange', params: { textDocument: { uri, version: 3 }, contentChanges: [{ text: 'fn main() {}' }] } });
  assert.equal(bridge.documents.get(uri).templates.length, 0);
  bridge.fromClient({ method: 'textDocument/didClose', params: { textDocument: { uri } } });
  assert.equal(bridge.documents.size, 0);
});

test('forwards definition requests and results at the original cursor position', () => {
  const bridge = bridgeFor();
  const request = { id: 1, method: 'textDocument/definition', params: { textDocument: { uri }, position: range(source.indexOf('user_name') + 2).start } };
  assert.deepEqual(bridge.fromClient(structuredClone(request)).forward, request);
  const response = { id: 1, result: [{ targetUri: uri, targetRange: range(3, 5) }] };
  assert.deepEqual(bridge.fromServer(response).forward, response);
});

test('blocks formatting and Rust requests inside literal Markdown', () => {
  const bridge = bridgeFor();
  for (const method of ['textDocument/formatting', 'textDocument/rangeFormatting', 'textDocument/onTypeFormatting', 'textDocument/willSaveWaitUntil']) {
    assert.equal(bridge.fromClient({ id: 1, method, params: { textDocument: { uri } } }).reply.result, null);
  }
  assert.equal(bridge.fromClient({ id: 2, method: 'textDocument/completion', params: { textDocument: { uri }, position: range(source.indexOf('via')).start } }).reply.result, null);
});

test('accepts field edits but rejects edits that include Markdown or delimiters', () => {
  const document = project(source);
  const start = source.indexOf('user_name');
  assert.ok(safeRange(document, range(start, start + 9)));
  assert.ok(safeRange(document, range(0)));
  assert.ok(!safeRange(document, range(source.indexOf('via'), source.indexOf('via') + 3)));
  assert.ok(!safeRange(document, range(0, source.length)));
  assert.ok(!safeRange(document, range(source.indexOf('{a'), source.indexOf('{a') + 1)));
});

test('rejects an entire rename/applyEdit rather than partially applying unsafe edits', () => {
  const bridge = bridgeFor();
  const edits = { changes: { [uri]: [{ range: range(source.indexOf('user_name'), source.indexOf('user_name') + 9), newText: 'name' }, { range: range(0, source.length), newText: 'lost Markdown' }] } };
  bridge.fromClient({ id: 1, method: 'textDocument/rename', params: { textDocument: { uri }, position: range(source.indexOf('user_name')).start } });
  assert.ok(bridge.fromServer({ id: 1, result: edits }).forward.error);
  assert.equal(bridge.fromServer({ id: 2, method: 'workspace/applyEdit', params: { edit: edits } }).reply.result.applied, false);
});

test('guards completion resolve using the original document URI', () => {
  const bridge = bridgeFor();
  const position = range(source.indexOf('user_name')).start;
  bridge.fromClient({ id: 1, method: 'textDocument/completion', params: { textDocument: { uri }, position } });
  const item = { label: 'name', data: { resolve: 1 } };
  bridge.fromServer({ id: 1, result: { items: [item] } });
  bridge.fromClient({ id: 2, method: 'completionItem/resolve', params: item });
  assert.equal(bridge.fromServer({ id: 2, result: { ...item, additionalTextEdits: [{ range: range(0, source.length), newText: 'bad' }] } }).forward.result, null);
});

test('preserves ordinary Rust formatting and command actions', () => {
  const bridge = bridgeFor('fn main() {}');
  const request = { id: 1, method: 'textDocument/formatting', params: { textDocument: { uri } } };
  assert.deepEqual(bridge.fromClient(request).forward, request);
  bridge.fromClient({ id: 2, method: 'textDocument/codeAction', params: { textDocument: { uri } } });
  const action = { title: 'Run', command: { title: 'Run', command: 'rust-analyzer.runSingle' } };
  assert.deepEqual(bridge.fromServer({ id: 2, result: [action] }).forward.result, [action]);
});

test('guards completion-list default edit ranges and inherited resolve data', () => {
  const bridge = bridgeFor();
  const params = { textDocument: { uri }, position: range(source.indexOf('user_name')).start };
  bridge.fromClient({ id: 1, method: 'textDocument/completion', params });
  const unsafe = bridge.fromServer({ id: 1, result: {
    itemDefaults: { editRange: range(0, source.length) }, items: [{ label: 'name', textEditText: 'name' }],
  } });
  assert.deepEqual(unsafe.forward.result.items, []);
  const start = source.indexOf('user_name');
  const defaults = { editRange: { insert: range(start), replace: range(start, start + 9) }, data: { resolve: 'default' } };
  bridge.fromClient({ id: 2, method: 'textDocument/completion', params });
  const safe = bridge.fromServer({ id: 2, result: { itemDefaults: defaults, items: [{ label: 'name', textEditText: 'name' }] } });
  assert.equal(safe.forward.result.items.length, 1);
  bridge.fromClient({ id: 3, method: 'completionItem/resolve', params: { label: 'name', data: defaults.data } });
  assert.equal(bridge.fromServer({ id: 3, result: { additionalTextEdits: [{ range: range(0, source.length), newText: '' }] } }).forward.result, null);
});

test('guards workspace file-operation edits in unopened template files', () => {
  const bridge = new Bridge(() => source);
  for (const method of ['workspace/willRenameFiles', 'workspace/willCreateFiles', 'workspace/willDeleteFiles']) {
    bridge.fromClient({ id: 1, method, params: { files: [] } });
    const response = bridge.fromServer({ id: 1, result: { changes: { [uri]: [{ range: range(0, source.length), newText: '' }] } } });
    assert.equal(response.forward.error.code, -32803);
  }
});

test('backtick runs and escapes match the compiler slot boundaries', () => {
  for (const body of ['a `` {value} ` end', 'Escaped \\`{value}`', 'Odd \\\\\\`{value}`']) {
    const text = 'md_sync! { r#"' + body + '"# }';
    const result = project(text);
    assert.equal(result.templates[0].expressions.length, 1, body);
    assert.ok(result.text.includes('{value}'), body);
  }
  for (const body of ['a `` {literal} `` end', 'Even \\\\`{literal}`']) {
    const result = project('md_sync! { r#"' + body + '"# }');
    assert.equal(result.templates.length, 0, body);
  }
});
