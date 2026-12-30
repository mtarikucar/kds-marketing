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
const answers = (over: Partial<CommunityOut> = {}) => ({ ...inboxAnswers, 'GET /api/workspace/modules': legacyModules, 'GET /api/inbox/community': { ...community, ...over }, 'PUT /api/inbox/community': community });

const unconnected = { ...legacyModules, modules: legacyModules.modules.filter((m) => m.blueprint.id === 'inbox'), availability: { inbox: { ready: false, missing: ['messaging|social_account'] } } };

describe('the inbox holds comments, complaints and crises beside the messages', () => {
  it('shows what waits without a conversation in the one list, a crisis first, with no tab of its own', async () => {
    mockFetch(answers());
    renderAt('/inbox');
    const rows = await screen.findAllByTestId('record-row');
    expect(rows).toHaveLength(3);
    expect(rows[0]).toHaveTextContent('Ürün şikâyetleri');
    expect(rows.map((r) => r.getAttribute('href'))).toEqual(expect.arrayContaining(['/inbox?record=k1', '/inbox?record=c1', '/inbox?record=h1']));
    expect(screen.queryByRole('tab')).not.toBeInTheDocument();
  });

  it('keeps a crisis over one platform\'s list, and the rest out of it', async () => {
    mockFetch(answers());
    renderAt('/inbox?platform=whats_app');
    await screen.findByTestId('platform-filter');
    const rows = await screen.findAllByTestId('record-row');
    expect(rows).toHaveLength(1);
    expect(rows[0]).toHaveTextContent('Ürün şikâyetleri');
  });

  it('leads an old address of the comments\' screen to its place in the inbox', async () => {
    mockFetch(answers());
    const { router } = renderAt('/replies?tab=answers');
    await screen.findByText('İnceliyoruz');
    expect(router.state.location.pathname).toBe('/inbox/setup');
  });

  it('opens without an account', async () => {
    mockFetch({ ...answers(), 'GET /api/workspace/modules': unconnected });
    renderAt('/inbox');
    expect(await screen.findAllByTestId('record-row')).toHaveLength(3);
    expect(screen.queryByTestId('module-missing')).not.toBeInTheDocument();
  });

  it('takes the first complaint before any account is connected, and offers to connect one', async () => {
    mockFetch({ ...answers({ cases: [], crises: [], hands: [] }), 'GET /api/workspace/modules': unconnected,
      'GET /api/inbox/platforms': { items: [], keys: [] }, 'GET /api/inbox/conversations': { items: [], next_cursor: null } });
    renderAt('/inbox');
    expect(within(await screen.findByTestId('list-empty')).getByRole('link')).toHaveAttribute('href', '/capabilities?new=1&for=inbox');
    await userEvent.click(screen.getByRole('button', { name: 'Add' }));
    expect(await screen.findByRole('menuitem', { name: 'Complaint' })).toBeInTheDocument();
  });

  it('keeps an answered comment of another site under the numbers', async () => {
    mockFetch(answers({ outside: [row('outside', 'o1', { title: 'Harika', platform: 'Google' }, { closed_at: '2026-12-27T10:00:00Z' })] }));
    renderAt('/inbox/numbers');
    expect(await screen.findByText('Harika')).toBeInTheDocument();
  });

  it('adds a complaint from the one Add button', async () => {
    const calls = mockFetch({ ...answers(), 'POST /api/inbox/community/records': community.cases[0] });
    renderAt('/inbox');
    await userEvent.click(await screen.findByRole('button', { name: 'Add' }));
    await userEvent.click(await screen.findByRole('menuitem', { name: 'Complaint' }));
    await userEvent.type(await screen.findByLabelText('What happened?'), 'Kutu ezik geldi');
    await userEvent.click(within(screen.getByRole('dialog')).getByRole('button', { name: 'Add' }));
    await waitFor(() => expect(calls.find((c) => c.method === 'POST')?.body).toMatchObject({ kind: 'case', title: 'Kutu ezik geldi' }));
  });

  it('closes a complaint only with how it ended', async () => {
    const calls = mockFetch({ ...answers(), 'POST /api/inbox/community/records/c1': community.cases[0] });
    renderAt('/inbox?record=c1');
    await screen.findByRole('button', { name: 'Close the complaint' });
    await userEvent.click(screen.getByRole('button', { name: 'Close the complaint' }));
    const dialog = await screen.findByRole('dialog');
    expect(within(dialog).getByRole('button', { name: 'Close the complaint' })).toBeDisabled();
    await userEvent.type(within(dialog).getByLabelText('How did it end?'), 'Yenisi gönderildi');
    await userEvent.click(within(dialog).getByRole('button', { name: 'Close the complaint' }));
    await waitFor(() => expect(calls.find((c) => c.path.endsWith('/records/c1'))?.body).toEqual({ action: 'close', outcome: 'Yenisi gönderildi' }));
  });

  it('shows an open crisis with its level and raises it', async () => {
    const calls = mockFetch({ ...answers(), 'POST /api/inbox/community/records/k1': community.crises[0] });
    renderAt('/inbox?record=k1');
    expect(await screen.findByText('Posts are stopped')).toBeInTheDocument();
    await userEvent.click(screen.getByRole('button', { name: 'Raise to level 3' }));
    await waitFor(() => expect(calls.find((c) => c.path.endsWith('/records/k1'))?.body).toEqual({ action: 'raise', level: 3 }));
  });

  it('approves a crisis statement as it is written', async () => {
    const calls = mockFetch(answers());
    renderAt('/inbox/setup');
    await screen.findByText('İnceliyoruz');
    await userEvent.click(screen.getByRole('button', { name: 'Approve' }));
    await waitFor(() => expect(calls.find((c) => c.method === 'PUT')?.body).toEqual({
      replies: [community.settings.replies[0], { ...community.settings.replies[1], approved: true }],
    }));
  });

  it('starts from examples: ten answers and the three crisis statements, none approved yet', async () => {
    const calls = mockFetch(answers({ settings: { ...community.settings, replies: [] } }));
    renderAt('/inbox/setup');
    await userEvent.click(await screen.findByRole('button', { name: 'Start with examples' }));
    await waitFor(() => expect(calls.some((c) => c.method === 'PUT')).toBe(true));
    const { replies } = calls.find((c) => c.method === 'PUT')!.body as { replies: { situation: string; approved: boolean }[] };
    expect(replies).toHaveLength(13);
    expect(replies.filter((r) => r.situation.startsWith('crisis_'))).toHaveLength(3);
    expect(replies.some((r) => r.approved)).toBe(false);
  });

  it('leads to the working hours when the after-hours text has none to go by', async () => {
    mockFetch(answers({ settings: { ...community.settings, away: { on: true, text: 'Kapalıyız' } } }));
    renderAt('/inbox/setup');
    expect(await screen.findByRole('link', { name: 'Choose working hours' })).toHaveAttribute('href', '/capabilities');
  });

  it('finishes a job left to the phone', async () => {
    const calls = mockFetch({ ...answers(), 'POST /api/inbox/community/records/h1': community.hands[0] });
    renderAt('/inbox?record=h1');
    await userEvent.click(await screen.findByRole('button', { name: 'Done' }));
    await waitFor(() => expect(calls.find((c) => c.path.endsWith('/records/h1'))?.body).toEqual({ action: 'close' }));
  });

  it('stands an open complaint over its own conversation and marks its row', async () => {
    const [conversation] = (inboxAnswers['GET /api/inbox/conversations'] as { items: { id: string }[] }).items;
    mockFetch(answers({ cases: [row('case', 'c2', { title: 'Yanlış renk' }, { conversation_id: conversation.id })], crises: [], hands: [] }));
    renderAt(`/inbox/${conversation.id}`);
    expect(await screen.findByRole('button', { name: 'Close the complaint' })).toBeInTheDocument();
    expect(screen.getByTestId('mark-complaint')).toBeInTheDocument();
    expect(screen.queryByTestId('record-row')).not.toBeInTheDocument();
  });
});
