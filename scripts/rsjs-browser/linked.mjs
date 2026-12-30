// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

// End-to-end fixtures use the linked CLI, including descriptor selection and final
// Rust codegen. Playwright supplies the document and serves only the exported files.
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { copyFileSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import test, { after } from 'node:test';
import { fileURLToPath } from 'node:url';
import { chromium, firefox, webkit } from 'playwright';

const repo = fileURLToPath(new URL('../../', import.meta.url));

// All linked cases in this process share one temporary Cargo workspace.
// Each is still a distinct binary with its own linked plan and browser.
const app = mkdtempSync(join(tmpdir(), 'rsjs-linked-app-'));
after(() => rmSync(app, { recursive: true, force: true }));
mkdirSync(join(app, 'src'));
for (const file of ['rust-toolchain.toml', 'Cargo.lock']) {
    copyFileSync(join(repo, file), join(app, file));
}
// Test the real settings panel without linking every showcase into each fixture.
copyFileSync(join(repo, 'proa_showcase/src/settings_console.rs'), join(app, 'src/settings_console.rs'));
const dependencies = ['rsjs', 'rsjs_macros', 'proa_core', 'proa_macros'].map(
    crate => `${crate} = { path = ${JSON.stringify(join(repo, crate))} }`,
);
// The navigation fixture exports real out-of-order stream frames.
dependencies.push(`proa_stream = { path = ${JSON.stringify(join(repo, 'proa_stream'))}, default-features = false }`);
const binary = source => `rsjs_${source.replaceAll('-', '_')}`;
const bins = [];
for (const file of readdirSync(new URL('.', import.meta.url)).filter(name => name.endsWith('.rs')).sort()) {
    copyFileSync(new URL(file, import.meta.url), join(app, 'src', file));
    if (file !== 'fixture.rs') {
        bins.push(`[[bin]]\nname = "${binary(file.slice(0, -3))}"\npath = "src/${file}"`);
    }
}
writeFileSync(join(app, 'Cargo.toml'), `[package]
name = "rsjs_browser_fixtures"
version = "0.0.0"
edition = "2024"
publish = false
autobins = false

[workspace]

[dependencies]
${dependencies.join('\n')}

${bins.join('\n\n')}
`);

function compile(source) {
    const dir = mkdtempSync(join(tmpdir(), 'rsjs-linked-'));
    try {
        const bin = join(dir, process.platform === 'win32' ? 'fixture.exe' : 'fixture');
        const args = [
            'build', '--root', app, '--bin', binary(source), '--profile', 'dev',
            '--no-check', '--no-assets', '--artifact-out', bin,
        ];
        // The workspace path is part of the linked cache key. Its Cargo
        // outputs must be removed with it, including in CI with a shared target.
        const options = {
            cwd: repo, stdio: 'inherit',
            env: { ...process.env, CARGO_TARGET_DIR: join(app, 'target') },
        };
        if (process.env.PROA_CLI) {
            execFileSync(resolve(process.env.PROA_CLI), args, options);
        } else {
            // Reuse the CLI itself across runs, outside the fixture workspace.
            const cliTarget = process.env.CARGO_TARGET_DIR || join(repo, 'target');
            execFileSync('cargo', [
                'run', '--locked', '--target-dir', cliTarget, '-p', 'proa-cli', '--bin', 'proa', '--', ...args,
            ], options);
        }
        const out = join(dir, 'output');
        mkdirSync(out);
        execFileSync(bin, [], { cwd: out, stdio: 'inherit' });
        return new Map(readdirSync(out).map(f => [f, readFileSync(join(out, f), 'utf8')]));
    } finally {
        rmSync(dir, { recursive: true, force: true });
    }
}

export function linkedTest(source, check) {
    test(source, async t => {
        const files = compile(source);
        const seeds = files.has('seeds.json')
            ? `<script type="application/json" id="rsjs-query-seed-table">${files.get('seeds.json')}</script>`
            : '';
        const html = `<!doctype html><meta charset="utf-8"><body>${files.get('body.html')}${seeds}</body>`;
        for (const name of (process.env.RSJS_BROWSERS ?? 'chromium').split(',').map(s => s.trim())) {
            await t.test(name, async () => {
                const browser = name === 'chrome'
                    ? await chromium.launch({ channel: 'chrome' })
                    : await ({ chromium, firefox, webkit })[name].launch();
                try {
                    const page = await browser.newPage();
                    page.setDefaultTimeout(5000);
                    const errors = [];
                    page.on('pageerror', e => errors.push(e.message));
                    page.on('console', m => {
                        if (m.type() === 'error') errors.push(m.text());
                    });
                    await page.route('**/*', route => {
                        const path = new URL(route.request().url()).pathname.slice(1);
                        if (!path) return route.fulfill({ body: html, contentType: 'text/html; charset=utf-8' });
                        if (files.has(path)) return route.fulfill({ body: files.get(path), contentType: 'text/javascript' });
                        return route.abort();
                    });
                    await page.goto('http://localhost/');
                    const hydrate = () => page.evaluate(async () => {
                        const ids = new Set([...document.querySelectorAll('rsjs-island')].map(
                            node => node.dataset.rsjsIslandRoot,
                        ));
                        if (!ids.size) throw new Error('missing linked owner');
                        await Promise.all([...ids].map(id => import(`/${id}.js`)));
                    });
                    await check({ page, hydrate, errors, files });
                    assert.deepEqual(errors, []);
                } finally {
                    await browser.close();
                }
            });
        }
    });
}
