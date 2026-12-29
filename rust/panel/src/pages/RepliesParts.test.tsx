import { describe, expect, it } from 'vitest';
import { screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { mockFetch, renderAt } from '@/test/render';
import { inboxAnswers } from '@/test/inbox';
import { legacyModules } from '@/test/modules';
import type { CommunityOut, CommunityRecord } from '@/api/community';

const row = (kind: CommunityRecord['kind'], id: string, data: CommunityRecord['data'], extra: Partial<CommunityRecord> = {}): CommunityRecord => ({
  id, kind, data, opened_at: '2026-12-26T10:00:00Z', due_at: null, closed_at: null, updated_at: '2026-12-26T10:00:00Z', ...extra,
});
const community: CommunityOut = {
  settings: {
    guard: { words: ['dolandırıcı'], links: false, hide_labelled: true, people: [], rule: '' },
    replies: [
      { key: 'p', situation: 'praise', text: 'Teşekkür ederiz', approved: false },
      { key: 'k', situation: 'crisis_product', text: 'İnceliyoruz', approved: false },
    ],
    crisis: { thresholds: [3, 8, 20], stop_posts_from: 2, decides: null, backup: null },
    away: { on: false, text: '' }, review_places: [], recovery: [], engage_per_day: 5, follow_up_days: 2, mail: true,
  },
  gaps: ['guard_rule', 'deciders'],
  cases: [row('case', 'c1', { title: 'Kargo gelmedi', topic: 'kargo' })],
  crises: [row('crisis', 'k1', { title: 'Ürün şikâyetleri', level: 2, posts_stopped: true })],
  hands: [row('hand', 'h1', { title: 'En iyi yorumu sabitle', job: 'pin', url: 'https://example.com/p/1' })],
  outside: [], checks: {}, unlabelled: 0, signals: { now: 8, before: 1, level: 2 }, hours_set: false,
};
const registry = {
  ...legacyModules,
  modules: [...legacyModules.modules, {
    blueprint: { id: 'replies', name: 'Comment replies', description: '', version: '1', requirements: [], workflow: [], builtin: true, consumes: [], produces: [] },
    installed: true, required: false, revision: 1, config: { brief: '', agent_ids: [], capability_ids: [] },
  }],
};
const answers = (over: Partial<CommunityOut> = {}) => ({ ...inboxAnswers, 'GET /api/workspace/modules': registry, 'GET /api/inbox/community': { ...community, ...over }, 'PUT /api/inbox/community': community });

describe('Yorum yanıtlayıcı: the parts beside the comments', () => {
  it('counts what waits on each tab and leads to what is not prepared', async () => {
    mockFetch(answers());
    renderAt('/replies');
    expect(await screen.findByRole('tab', { name: /Complaints\s*1/ })).toBeInTheDocument();
    await userEvent.click(screen.getByRole('button', { name: 'Blocking rule' }));
    expect(await screen.findByLabelText('Whom do we block?')).toBeInTheDocument();
    expect(screen.getByLabelText('Hide when these words appear')).toHaveValue('dolandırıcı');
  });

  it('closes a complaint only with how it ended', async () => {
    const calls = mockFetch({ ...answers(), 'POST /api/inbox/community/records/c1': community.cases[0] });
    renderAt('/replies?tab=cases');
    await screen.findByText('Kargo gelmedi');
    await userEvent.click(screen.getByRole('button', { name: 'Close the complaint' }));
    const dialog = await screen.findByRole('dialog');
    expect(within(dialog).getByRole('button', { name: 'Close the complaint' })).toBeDisabled();
    await userEvent.type(within(dialog).getByLabelText('How did it end?'), 'Yenisi gönderildi');
    await userEvent.click(within(dialog).getByRole('button', { name: 'Close the complaint' }));
    await waitFor(() => expect(calls.find((c) => c.path.endsWith('/records/c1'))?.body).toEqual({ action: 'close', outcome: 'Yenisi gönderildi' }));
  });

  it('shows an open crisis with its level and raises it', async () => {
    const calls = mockFetch({ ...answers(), 'POST /api/inbox/community/records/k1': community.crises[0] });
    renderAt('/replies?tab=crisis');
    await screen.findByText('Ürün şikâyetleri');
    expect(screen.getByText('Posts are stopped')).toBeInTheDocument();
    await userEvent.click(screen.getByRole('button', { name: 'Raise to level 3' }));
    await waitFor(() => expect(calls.find((c) => c.path.endsWith('/records/k1'))?.body).toEqual({ action: 'raise', level: 3 }));
  });

  it('approves a crisis statement as it is written', async () => {
    const calls = mockFetch(answers());
    renderAt('/replies?tab=answers');
    await screen.findByText('İnceliyoruz');
    await userEvent.click(screen.getByRole('button', { name: 'Approve' }));
    await waitFor(() => expect(calls.find((c) => c.method === 'PUT')?.body).toEqual({
      replies: [community.settings.replies[0], { ...community.settings.replies[1], approved: true }],
    }));
  });

  it('starts from examples: ten answers and the three crisis statements, none approved yet', async () => {
    const calls = mockFetch(answers({ settings: { ...community.settings, replies: [] } }));
    renderAt('/replies?tab=answers');
    await userEvent.click(await screen.findByRole('button', { name: 'Start with examples' }));
    await waitFor(() => expect(calls.some((c) => c.method === 'PUT')).toBe(true));
    const { replies } = calls.find((c) => c.method === 'PUT')!.body as { replies: { situation: string; approved: boolean }[] };
    expect(replies).toHaveLength(13);
    expect(replies.filter((r) => r.situation.startsWith('crisis_'))).toHaveLength(3);
    expect(replies.some((r) => r.approved)).toBe(false);
  });

  it('leads to the working hours when the after-hours text has none to go by', async () => {
    mockFetch(answers({ settings: { ...community.settings, away: { on: true, text: 'Kapalıyız' } } }));
    renderAt('/replies?tab=answers');
    expect(await screen.findByRole('link', { name: 'Choose working hours' })).toHaveAttribute('href', '/capabilities');
  });

  it('finishes a job left to the phone', async () => {
    const calls = mockFetch({ ...answers(), 'POST /api/inbox/community/records/h1': community.hands[0] });
    renderAt('/replies?tab=hands');
    await userEvent.click(await screen.findByRole('button', { name: 'Done' }));
    await waitFor(() => expect(calls.find((c) => c.path.endsWith('/records/h1'))?.body).toEqual({ action: 'close' }));
  });
});
