// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

import assert from 'node:assert/strict';
import { linkedTest } from './linked.mjs';

linkedTest('settings-tabs', async ({ page, hydrate }) => {
    const checkPanel = async tab => {
        const selected = page.getByRole('tab', { selected: true });
        const name = (await tab.innerText()).trim();
        const panel = page.getByRole('tabpanel', { name, exact: true });
        const id = await tab.getAttribute('id');
        assert.ok(id);
        assert.equal(await selected.getAttribute('id'), id);
        assert.equal(await panel.getAttribute('aria-labelledby'), id);
        assert.equal(await panel.getAttribute('id'), await tab.getAttribute('aria-controls'));
    };

    const tabs = page.getByRole('tab');
    assert.equal(await tabs.count(), 3);
    await checkPanel(tabs.first());
    await hydrate();
    for (const index of [1, 2, 0]) {
        const tab = tabs.nth(index);
        await tab.press('Enter');
        await checkPanel(tab);
    }
});
