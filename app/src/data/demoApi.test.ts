import { describe, expect, it } from 'vitest';

import { createDemoApi } from './demoApi';

describe('demo workspace API', () => {
  it('echoes the requested deployment settings', async () => {
    const api = createDemoApi();

    const full = await api.reviewDeploy('full');
    expect(full.preview.settings).toBe('full');

    const assets = await api.reviewDeploy('assets_only');
    expect(assets.preview.settings).toBe('assets_only');

    const fallback = await api.reviewDeploy();
    expect(fallback.preview.settings).toBe('assets_only');
  });
});
