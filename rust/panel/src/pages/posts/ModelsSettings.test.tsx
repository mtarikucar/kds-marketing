import { describe, expect, it, vi } from 'vitest';
import { screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import en from '@/i18n/en.json';
import type { MeOut } from '@/api/types';
import { me } from '@/test/fixtures';
import { mockFetch, renderAt, withStatus, type FetchCall } from '@/test/render';
import { postsAnswers, setViewport } from '@/test/postsPage';
import { MODELS } from '@/test/postsStudio';

// Each test mounts the whole page (its lazy studio chunk too): a busy machine needs more than five seconds.
vi.setConfig({ testTimeout: 20_000 });

// Ayarlar › Modeller (design 2026-11-29 §9.3, §11.6, §14.5): a line per job kind with the live
// declared models and `Ajan seçsin`; set by an owner or a manager; one sentence when no agent
// declared any.

const M = en.postsStudio.models;
const section = async () => {
  const dialog = await screen.findByRole('dialog', { name: en.postsPage.settings.title }, { timeout: 5000 });
  return within(dialog).findByRole('region', { name: en.postsPage.settings.models });
};

function open(models = MODELS, who: MeOut = me) {
  setViewport('desk');
  const calls: FetchCall[] = mockFetch(postsAnswers(undefined, {
    'GET /api/auth/me': who,
    'GET /api/content/models': models,
    'PUT /api/content/models/defaults': { ...models, revision: (models.revision ?? 0) + 1 },
  }));
  renderAt('/posts?settings=1&section=models');
  return calls;
}

describe('Modeller', () => {
  it('lists each job kind with the live models of that kind and Ajan seçsin', async () => {
    open();
    const s = await section();
    const video = await within(s).findByRole('combobox', { name: M.kind.video_gen });
    expect(within(video).getAllByRole('option').map((o) => o.textContent)).toEqual([M.agentPicks, 'Kil-1 · Örnek Video · TRY\u00a00.40 / second']);
    expect(video).toHaveValue('md1');
    expect(within(s).getAllByRole('combobox')).toHaveLength(7);
    expect(within(s).getByRole('combobox', { name: M.kind.voice })).toHaveValue('');
    expect(within(s).getByText(M.agentSide)).toBeInTheDocument();
  });

  it('sets a default at once, naming the revision it read', async () => {
    const user = userEvent.setup();
    const calls = open();
    const s = await section();
    await user.selectOptions(await within(s).findByRole('combobox', { name: M.kind.text }), 'md2');
    await waitFor(() => expect(calls.find((c) => c.method === 'PUT' && c.path === '/api/content/models/defaults')?.body).toEqual({ expected_revision: 4, defaults: { text: 'md2' } }));
  });

  it('says plainly that the content module is not installed, not as an error', async () => {
    open(withStatus(409, { code: 'MODULE_NOT_INSTALLED', message: 'x', details: {} }) as never);
    const s = await section();
    expect(await within(s).findByText(en.postsPage.composer.noModule)).toBeInTheDocument();
    expect(within(s).queryByRole('alert')).not.toBeInTheDocument();
  });

  it('says only one sentence when the agents declared nothing', async () => {
    open({ ...MODELS, declared: [], defaults: {} });
    const s = await section();
    expect(await within(s).findByText(M.none)).toBeInTheDocument();
    expect(within(s).queryByRole('combobox')).not.toBeInTheDocument();
  });

  it('shows the defaults to a member who is not an owner or a manager, without a way to change them', async () => {
    open(MODELS, { ...me, memberships: [{ ...me.memberships[0], role_key: 'rep', permissions: ['content.work', 'content.manage'] }] });
    const s = await section();
    const video = await within(s).findByRole('combobox', { name: M.kind.video_gen });
    expect(video).toBeDisabled();
    expect(within(s).getByText(M.readOnly)).toBeInTheDocument();
  });
});
