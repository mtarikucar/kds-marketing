import { describe, expect, it } from 'vitest';
import { screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import type { OwnOffer, Showcase, ShowcaseCard, ShowcaseDetail, ShowcaseQuote } from '@/api/showcase';
import { me } from '@/test/fixtures';
import { LOADED } from '@/test/leads';
import { legacyModules } from '@/test/modules';
import { mockFetch, renderAt, type FetchCall } from '@/test/render';

// The showcase as a person uses it: another business's module is one tap away when it is free, a
// price is asked and agreed when it is not, and an own module goes out from one form.

// Who may add modules here.
const managing = { ...me, memberships: [{ ...me.memberships[0], workspace_status: 'active' as const, permissions: [...me.memberships[0].permissions, 'capabilities.manage' as const] }] };

const modules = {
  ...legacyModules,
  modules: [
    ...legacyModules.modules,
    { blueprint: { id: 'stock-count', name: 'Stok sayımı', description: 'Rafları haftalık sayar.', version: '1', requirements: [], workflow: ['Say'], builtin: false }, required: false, installed: true, config: { brief: '', agent_ids: [], capability_ids: [] }, revision: 1 },
  ],
};
const card = (over: Partial<ShowcaseCard> = {}): ShowcaseCard => ({
  offer_id: 'o1', title: 'Randevu hatırlatma', summary: 'Bir gün önce hatırlatır.', seller: 'Berber', pricing: { kind: 'free' },
  version: 1, taken: null, can_take: true, quote: null, ...over,
});
const detail = (over: Partial<ShowcaseDetail> = {}): ShowcaseDetail => ({
  ...card(), name: 'Randevu hatırlatma', clashes_with: null, description: 'Yarının randevularını bulur.', note: '', steps: ['Randevuları bul', 'Mesajı yaz'], consumes: [], produces: [], requirements: [], missing: [], ...over,
});
const quote = (over: Partial<ShowcaseQuote> = {}): ShowcaseQuote => ({
  quote_id: 'q1', offer_id: 'o1', title: 'Randevu hatırlatma', selling: false, buyer: 'Kuaför', message: 'Üç şube için', state: 'asked',
  price_minor: null, currency: 'TRY', answer: null, ...over,
});
const own = (over: Partial<OwnOffer> = {}): OwnOffer => ({
  offer_id: 'mine', module_id: 'stock-count', title: 'Stok sayımı', summary: 'Sayar.', pricing: { kind: 'free' }, latest_version: 1,
  state: 'pending', reason: null, listed_version: null, withdrawn: false, takers: 0, ...over,
});
const answers = (over: Partial<Showcase> = {}, more: Record<string, unknown> = {}) => ({
  'GET /api/auth/me': managing,
  'GET /api/workspace/modules': modules,
  'GET /api/showcase': { offers: [], own: [], quotes: [], taken_modules: [], reviewer: false, ...over },
  ...more,
});
const sent = (calls: FetchCall[], path: string) => calls.find((c) => c.method === 'POST' && c.path === path);

describe('ShowcasePage', () => {
  it('adds_a_free_module_in_one_tap', async () => {
    const calls = mockFetch(answers({ offers: [card()] }, {
      'GET /api/showcase/offers/o1': detail(),
      'POST /api/showcase/offers/o1/take': { module_id: 'randevu', version: 1 },
    }));
    renderAt('/showcase');
    await userEvent.click(await screen.findByRole('button', { name: /Randevu hatırlatma/ }, LOADED));
    const sheet = await screen.findByRole('dialog');
    expect(await within(sheet).findByText('Mesajı yaz')).toBeInTheDocument();
    await userEvent.click(within(sheet).getByRole('button', { name: 'Ekle' }));
    await waitFor(() => expect(sent(calls, '/api/showcase/offers/o1/take')).toBeTruthy());
  });

  it('accepts_the_price_it_shows_and_no_other', async () => {
    const answered = quote({ state: 'answered', price_minor: 150_000 });
    const calls = mockFetch(answers({ offers: [card({ pricing: { kind: 'quote' }, can_take: false, quote: answered })] }, {
      'GET /api/showcase/offers/o1': detail({ pricing: { kind: 'quote' }, can_take: false, quote: answered }),
      'POST /api/showcase/quotes/q1/decide': quote({ state: 'accepted', price_minor: 150_000 }),
    }));
    renderAt('/showcase?offer=o1');
    const sheet = await screen.findByRole('dialog', {}, LOADED);
    expect(await within(sheet).findByText(/1\.500/)).toBeInTheDocument();
    expect(within(sheet).queryByRole('button', { name: 'Ekle' })).not.toBeInTheDocument();
    await userEvent.click(within(sheet).getByRole('button', { name: 'Kabul et' }));
    await waitFor(() => expect(sent(calls, '/api/showcase/quotes/q1/decide')?.body).toEqual({ accept: true, price_minor: 150_000 }));
  });

  it('sends_an_own_module_from_its_page_with_its_own_words', async () => {
    const calls = mockFetch(answers({}, { 'POST /api/showcase/offers': own() }));
    renderAt('/showcase?tab=own&module=stock-count');
    const sheet = await screen.findByRole('dialog', {}, LOADED);
    await userEvent.click(within(sheet).getByRole('button', { name: 'Teklifle' }));
    await userEvent.click(within(sheet).getByRole('button', { name: 'Onaya gönder' }));
    await waitFor(() => expect(sent(calls, '/api/showcase/offers')?.body).toEqual({
      module_id: 'stock-count', title: 'Stok sayımı', summary: 'Rafları haftalık sayar.', pricing: { kind: 'quote' }, note: '',
    }));
  });

  it('says_why_an_own_offer_was_refused', async () => {
    mockFetch(answers({ own: [own({ state: 'refused', reason: 'Adımlar eksik' })] }));
    renderAt('/showcase?tab=own');
    expect(await screen.findByText('Adımlar eksik', {}, LOADED)).toBeInTheDocument();
  });

  it('names_a_price_in_the_smallest_unit', async () => {
    const calls = mockFetch(answers({ quotes: [quote({ selling: true })] }, { 'POST /api/showcase/quotes/q1/answer': quote({ selling: true, state: 'answered', price_minor: 125_050 }) }));
    renderAt('/showcase?tab=quotes');
    await userEvent.type(await screen.findByLabelText(/^Fiyat/, {}, LOADED), '1.250,50');
    await userEvent.click(screen.getByRole('button', { name: 'Fiyatı gönder' }));
    await waitFor(() => expect(sent(calls, '/api/showcase/quotes/q1/answer')?.body).toEqual({ price_minor: 125_050 }));
  });

  it('shows_the_reviews_only_to_the_reviewer', async () => {
    mockFetch(answers({ offers: [card()] }));
    renderAt('/showcase?tab=reviews');
    expect(await screen.findByRole('button', { name: /Randevu hatırlatma/ }, LOADED)).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Onay' })).not.toBeInTheDocument();
  });
});
