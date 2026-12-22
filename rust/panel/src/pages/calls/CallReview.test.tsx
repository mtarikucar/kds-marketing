import { describe, expect, it } from 'vitest';
import { screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import tr from '@/i18n/tr.json';
import type { CallOut, Criterion } from '@/api/calls';
import type { MeOut } from '@/api/types';
import { me } from '@/test/fixtures';
import { mockFetch, renderAt } from '@/test/render';
import { call, caller } from '../CallsPage.test';
import { scoreOf } from './CallReview';

const words = tr.calls.review;
const manager = { ...me, memberships: [{ ...me.memberships[0], permissions: [...me.memberships[0].permissions, 'calls.work', 'calls.manage'] }] } as MeOut;
const card: Criterion[] = [
  { key: 'greeting', label: 'Adıyla selamladı', weight: 1, critical: false },
  { key: 'need', label: 'İhtiyacı sordu', weight: 3, critical: false },
];
const ended: CallOut = { call: { ...call, state: 'ended', outcome: 'connected', answered_at: '2026-12-22T08:00:00Z' }, turns: [] };
const reviewed: CallOut = {
  ...ended,
  call: {
    ...ended.call,
    review: { marks: [{ ...card[0], mark: 'met' }, { ...card[1], mark: 'missed' }], score: 25, note: 'Önce ihtiyacı sor', worker: null, at: '2026-12-22T09:00:00Z' },
  },
};

describe('the quality card', () => {
  it('counts the score as the server does', () => {
    expect(scoreOf(card, { greeting: 'met', need: 'partly' })).toBe(63);
    expect(scoreOf(card, { greeting: 'missed', need: 'not_applicable' })).toBe(0);
    expect(scoreOf(card, { greeting: 'not_applicable' })).toBeNull();
    expect(scoreOf([{ ...card[0], critical: true }, card[1]], { greeting: 'missed', need: 'met' })).toBe(0);
  });

  it('lets a manager mark every point, and asks for a note once one is missed', async () => {
    const user = userEvent.setup();
    const requests = mockFetch({
      'GET /api/auth/me': manager,
      [`GET /api/calls/${call.id}`]: ended,
      'GET /api/calls/policy': { desk: { outcomes: [], topics: [], scenarios: [], scorecard: card }, languages: ['tr'] },
      [`POST /api/calls/${call.id}/review`]: reviewed,
    });
    renderAt(`/calls/${call.id}`);
    const need = await screen.findByRole('radiogroup', { name: 'İhtiyacı sordu' });
    await user.click(within(screen.getByRole('radiogroup', { name: 'Adıyla selamladı' })).getByRole('radio', { name: words.marks.met }));
    await user.click(within(need).getByRole('radio', { name: words.marks.missed }));
    expect(screen.getByLabelText(words.score)).toHaveTextContent('25');
    const save = screen.getByRole('button', { name: tr.common.save });
    expect(save).toBeDisabled();
    await user.type(screen.getByRole('textbox', { name: new RegExp(words.note) }), 'Önce ihtiyacı sor');
    await user.click(save);
    await waitFor(() =>
      expect(requests.find((r) => r.path.endsWith('/review'))?.body).toEqual({ marks: { greeting: 'met', need: 'missed' }, note: 'Önce ihtiyacı sor' }),
    );
  });

  it('shows the worker the marks and the note, without a way to change them', async () => {
    mockFetch({ 'GET /api/auth/me': caller, [`GET /api/calls/${call.id}`]: reviewed });
    renderAt(`/calls/${call.id}`);
    expect(await screen.findByText('Önce ihtiyacı sor')).toBeInTheDocument();
    expect(screen.getByRole('img', { name: words.marks.missed })).toBeInTheDocument();
    expect(screen.queryByRole('radiogroup')).toBeNull();
    expect(screen.queryByRole('button', { name: words.again })).toBeNull();
  });

  it('saves the card with keys made from the labels', async () => {
    const user = userEvent.setup();
    const requests = mockFetch({
      'GET /api/auth/me': manager,
      'GET /api/calls': [],
      'GET /api/calls/policy': { desk: { outcomes: [], topics: [], scenarios: [], scorecard: card }, languages: ['tr'] },
      'PUT /api/calls/scorecard': { criteria: card },
    });
    renderAt('/calls');
    await user.click(await screen.findByRole('tab', { name: tr.calls.desk.tab }));
    const section = await screen.findByRole('region', { name: words.card });
    await user.click(within(section).getByRole('button', { name: words.addPoint }));
    await user.type(within(section).getAllByLabelText(words.point)[2], 'Onay aldı');
    await user.click(within(section).getAllByRole('checkbox')[2]);
    await user.click(within(section).getByRole('button', { name: tr.common.save }));
    await waitFor(() =>
      expect(requests.find((r) => r.path === '/api/calls/scorecard')?.body).toEqual({ criteria: [...card, { key: 'onay_aldi', label: 'Onay aldı', weight: 1, critical: true }] }),
    );
  });
});
