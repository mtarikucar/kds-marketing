import { describe, expect, it } from 'vitest';
import { screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import tr from '@/i18n/tr.json';
import type { CallOut, Desk } from '@/api/calls';
import type { MeOut } from '@/api/types';
import { me } from '@/test/fixtures';
import { mockFetch, renderAt } from '@/test/render';
import { call } from '../CallsPage.test';
import { keyFrom } from './CallsDesk';

const manager: MeOut = {
  ...me,
  memberships: [
    { ...me.memberships[0], permissions: [...me.memberships[0].permissions, 'calls.work', 'calls.manage'] },
  ],
};

const desk: Desk = {
  outcomes: [
    { key: 'satildi', label: 'Satıldı', base: 'connected', note_required: false, follow_up_required: false },
    { key: 'mesgul', label: 'Meşgul', base: 'no_answer', note_required: false, follow_up_required: false },
    { key: 'sonra', label: 'Sonra', base: 'callback_requested', note_required: false, follow_up_required: true },
  ],
  topics: ['Fiyat'],
  scenarios: [
    {
      key: 'yenileme', name: 'Yenileme', version: 3, purpose: null, language: 'tr', opening: '', goal: 'Yenileyecek mi sor',
      guide: [], closing: '', active: true, outcomes: ['satildi', 'mesgul'],
      fields: [{ key: 'yeniler', label: 'Yeniler', kind: 'yes_no', required: true }],
    },
  ],
};

describe('the call desk', () => {
  it('makes a key the server accepts from any label', () => {
    expect(keyFrom('Geri Arama İstedi', [])).toBe('geri_arama_istedi');
    expect(keyFrom('Satıldı', ['satildi'])).toBe('satildi_2');
    expect(keyFrom('2024 Çağrı', [])).toBe('cagri');
    expect(keyFrom('!!!', [])).toBe('k');
  });

  it('ends a call by the workspace’s own outcome with the fields its scenario asks for', async () => {
    const user = userEvent.setup();
    const open: CallOut = {
      call: {
        ...call, state: 'live', outcome: null, end_cause: null, ended_at: null, duration_s: null,
        scenario: { key: 'yenileme', version: 3, fields: desk.scenarios[0].fields, outcomes: ['satildi', 'mesgul'] },
      },
      turns: [],
    };
    const requests = mockFetch({
      'GET /api/auth/me': manager,
      [`GET /api/calls/${call.id}`]: open,
      'GET /api/calls/policy': { desk, languages: ['tr'] },
      [`POST /api/calls/${call.id}/end`]: { ...open, call: { ...open.call, state: 'ended', outcome: 'connected', result: 'satildi' } },
      'GET /api/calls': [],
    });
    renderAt(`/calls/${call.id}`);
    const form = await screen.findByRole('form', { name: tr.calls.detail.endTitle });
    // Only the outcomes the scenario allows are offered, by the workspace's own names.
    await within(form).findByRole('radio', { name: 'Satıldı' });
    expect(within(form).queryByRole('radio', { name: 'Sonra' })).toBeNull();
    expect(within(form).queryByRole('radio', { name: tr.calls.outcomes.connected })).toBeNull();
    expect(within(form).getByRole('button', { name: tr.calls.detail.end })).toBeDisabled();
    await user.click(within(form).getByRole('radio', { name: 'Satıldı' }));
    await user.selectOptions(within(form).getByLabelText(/Yeniler/), 'true');
    await user.selectOptions(within(form).getByLabelText(tr.calls.desk.topic), 'Fiyat');
    await user.click(within(form).getByRole('button', { name: tr.calls.detail.end }));
    await waitFor(() =>
      expect(requests.filter((r) => r.method === 'POST').map((r) => r.body)).toEqual([
        { result: 'satildi', topic: 'Fiyat', fields: { yeniler: true } },
      ]),
    );
  });
});
