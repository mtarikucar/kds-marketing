import { describe, expect, it } from 'vitest';
import { screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { board, campaignForm } from '@/test/board';
import { me } from '@/test/fixtures';
import { LOADED } from '@/test/leads';
import { ideasRoutes } from '@/test/modules';
import { mockFetch, renderAt } from '@/test/render';

const as = (...permissions: ('content.manage' | 'flow.work')[]) => ({
  ...me,
  memberships: [{ ...me.memberships[0], workspace_status: 'active' as const, permissions: [...me.memberships[0].permissions.filter((p) => p !== 'content.manage'), ...permissions] }],
});
const answers = {
  ...ideasRoutes,
  'GET /api/ideas?limit=100': { ideas: [], counts: {} },
  'GET /api/ideas/board': board,
  'GET /api/ideas/board?kind=campaign': campaignForm,
  'POST /api/ideas/board': board.records[0],
  'POST /api/ideas/board/decide': board.records[0],
};
const card = (title: string) => screen.getByText(title).closest('li')!;

describe('what the ideas are planned from', () => {
  it('approves_an_offer_turns_one_down_with_its_reason_and_adds_a_campaign', async () => {
    const user = userEvent.setup();
    const calls = mockFetch({ 'GET /api/auth/me': as('content.manage', 'flow.work'), ...answers });
    const sent = (path: string) => calls.filter((c) => c.method === 'POST' && c.path === path).map((c) => c.body);
    renderAt('/ideas');
    const tab = await screen.findByRole('tab', { name: /Kampanyalar\s*2/ }, LOADED);
    await user.click(tab);
    const offer = within(card('Sevgililer Günü'));
    expect(offer.getByText('Onayını bekliyor')).toBeInTheDocument();
    expect(offer.getByText('SEVGI10')).toBeInTheDocument();
    await user.click(offer.getByRole('button', { name: 'Onayla' }));
    await waitFor(() => expect(sent('/api/ideas/board/decide')).toEqual([{ id: 'c1', state: 'active' }]));
    await user.click(offer.getByRole('button', { name: 'Geri çevir' }));
    const why = within(await screen.findByRole('dialog'));
    expect(why.getByRole('button', { name: 'Geri çevir' })).toBeDisabled();
    await user.type(why.getByLabelText('Neden'), 'İndirim yok');
    await user.click(why.getByRole('button', { name: 'Geri çevir' }));
    await waitFor(() => expect(sent('/api/ideas/board/decide')[1]).toEqual({ id: 'c1', state: 'closed', reason: 'İndirim yok' }));
    // The launch says which part no idea is planned for, and what it brought.
    expect(within(card('Evcil hayvan serisi çıkıyor')).getByText('₺8.500')).toBeInTheDocument();

    // A change sends what was changed, and nothing else.
    await user.click(screen.getByRole('button', { name: 'Düzenle: Sevgililer Günü' }));
    const form = within(await screen.findByRole('dialog'));
    const code = await form.findByLabelText('İndirim kodu');
    expect(code).toHaveValue('SEVGI10');
    await user.clear(code);
    await user.click(form.getByRole('button', { name: 'Kaydet' }));
    await waitFor(() => expect(sent('/api/ideas/board')).toEqual([{ id: 'c1', title: 'Sevgililer Günü', data: { code: null } }]));
  });

  it('moves_a_collaboration_on_with_one_press_and_hands_the_team_its_text', async () => {
    const user = userEvent.setup();
    const calls = mockFetch({ 'GET /api/auth/me': as('content.manage', 'flow.work'), ...answers });
    renderAt('/ideas?tab=partners');
    await screen.findByText('Ada Okur', undefined, LOADED);
    const ada = within(card('Ada Okur'));
    expect(ada.getByText('Takipçisi gerçek')).toBeInTheDocument();
    expect(ada.getByText('Mesajı gönder')).toBeInTheDocument();
    await user.click(ada.getByRole('button', { name: 'Gönderdim' }));
    await waitFor(() => expect(calls.filter((c) => c.method === 'POST').map((c) => c.body)).toEqual([{ id: 'o1', data: { stage: 'offered' } }]));
    expect(within(card('Kedi figürü')).getByRole('link', { name: /Ekibe gönder/ })).toHaveAttribute('href', expect.stringContaining('https://wa.me/?text='));
  });

  it('says_what_to_post_by_hand_and_closes_a_channel_that_brings_nothing', async () => {
    const user = userEvent.setup();
    const calls = mockFetch({ 'GET /api/auth/me': as('content.manage', 'flow.work'), ...answers });
    const sent = () => calls.filter((c) => c.method === 'POST').map((c) => c.body as { id: string; data: Record<string, unknown> });
    renderAt('/ideas?tab=channels');
    await screen.findByText('Kedi figürü Shorts', undefined, LOADED);
    await user.click(within(card('Kedi figürü Shorts')).getByRole('button', { name: 'Paylaştım' }));
    await waitFor(() => expect(sent()[0]).toEqual({ id: 'h1', data: { done_on: expect.stringMatching(/^\d{4}-\d{2}-\d{2}$/) } }));
    await user.click(screen.getByRole('button', { name: 'Kanalı kapat' }));
    await waitFor(() => expect(sent()[1]).toEqual({ id: 'n1', data: { use: 'no' } }));
  });

  it('shows_what_to_change_on_a_profile_and_takes_that_it_was_done', async () => {
    const user = userEvent.setup();
    const calls = mockFetch({ 'GET /api/auth/me': as('content.manage', 'flow.work'), ...answers });
    renderAt('/ideas?tab=profile');
    expect(await screen.findByText('Figür Atölyesi | Kişiye özel figür', undefined, LOADED)).toBeInTheDocument();
    expect(screen.getByText('Kontrol edilecek')).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'Yaptım' }));
    await waitFor(() => expect(calls.find((c) => c.method === 'POST')?.body).toEqual({ id: 'p1', data: { parts: { name: { done: true } } } }));
  });

  it('is_only_read_by_who_does_not_plan_content', async () => {
    mockFetch({ 'GET /api/auth/me': as(), ...answers });
    renderAt('/ideas?tab=campaigns');
    expect(await screen.findByText('Sevgililer Günü', undefined, LOADED)).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Onayla' })).toBeNull();
    expect(screen.queryByRole('button', { name: 'Kampanya ekle' })).toBeNull();
  });
});
