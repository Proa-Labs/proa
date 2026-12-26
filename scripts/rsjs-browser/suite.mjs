// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

// Keep linked cases in one Node test process so they reuse the same Cargo
// workspace. A single test file can still run on its own with node --test.
import { readdirSync } from 'node:fs';

const directory = new URL('.', import.meta.url);
const files = readdirSync(directory).filter(name => name.endsWith('.test.mjs')).sort();
if (!files.length) throw new Error('No linked browser fixtures found');
for (const file of files) await import(new URL(file, directory));
