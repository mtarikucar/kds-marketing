import { describe, expect, it } from 'vitest';
import { screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import type { OwnOffer, Showcase, ShowcaseCard, ShowcaseDetail, ShowcaseOrder, ShowcaseQuote } from '@/api/showcase';
import { me } from '@/test/fixtures';
import { LOADED } from '@/test/leads';
import { legacyModules } from '@/test/modules';
import { mockFetch, renderAt, withStatus, type FetchCall } from '@/test/render';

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
  version: 1, consumes: [], produces: [], taken: null, runs_code: false, can_take: true, can_try: false, quote: null, ...over,
});
const detail = (over: Partial<ShowcaseDetail> = {}): ShowcaseDetail => ({
  ...card(), name: 'Randevu hatırlatma', clashes_with: null, code: null, description: 'Yarının randevularını bulur.', note: '', steps: ['Randevuları bul', 'Mesajı yaz'], requirements: [], missing: [], ...over,
});
const quote = (over: Partial<ShowcaseQuote> = {}): ShowcaseQuote => ({
  quote_id: 'q1', offer_id: 'o1', title: 'Randevu hatırlatma', selling: false, buyer: 'Kuaför', message: 'For Üç şube', state: 'asked',
  price_minor: null, currency: 'TRY', answer: null, ...over,
});
const own = (over: Partial<OwnOffer> = {}): OwnOffer => ({
  offer_id: 'mine', module_id: 'stock-count', title: 'Stok sayımı', summary: 'Sayar.', pricing: { kind: 'free' }, latest_version: 1,
  state: 'pending', reason: null, listed_version: null, withdrawn: false, takers: 0, ...over,
});
const order = (over: Partial<ShowcaseOrder> = {}): ShowcaseOrder => ({
  order_id: 's1', offer_id: 'o1', title: 'Randevu hatırlatma', selling: true, state: 'paid', amount_minor: 100_000, seller_minor: 80_000, currency: 'TRY',
  seller: { name: 'Berber Ltd', address: 'Konya', contact: 'berber@example.test' }, payer: { name: 'Ada', email: 'ada@example.test', phone: '0555', address: 'Ankara' },
  pay_url: null, paid_at: '2026-12-29T10:00:00Z', installed: true, transfer: 'none', transfer_from: '2027-01-20T10:00:00Z', transfer_refused: false, can_refund: true, ...over,
});
const answers = (over: Partial<Showcase> = {}, more: Record<string, unknown> = {}) => ({
  'GET /api/auth/me': managing,
  'GET /api/workspace/modules': modules,
  'GET /api/showcase': { offers: [], own: [], quotes: [], orders: [], payout: null, prices_open: false, taken_modules: [], code_modules: [], reviewer: false, ...over },
  ...more,
});
const sent = (calls: FetchCall[], path: string) => calls.find((c) => c.method === 'POST' && c.path === path);

/** The registry with the inbox putting out people, and two modules not added. */
const selling = {
  ...modules,
  modules: modules.modules.map((m) => (m.blueprint.id === 'inbox' ? { ...m, blueprint: { ...m.blueprint, produces: ['person', 'knowledge'] } }
    : m.blueprint.id === 'calls' ? { ...m, installed: false, blueprint: { ...m.blueprint, consumes: ['person'], produces: ['engagement'] } }
      : m.blueprint.id === 'ads' ? { ...m, installed: false, blueprint: { ...m.blueprint, consumes: ['knowledge'] } } : m)),
};

describe('Keşfet', () => {
  it('shows_jeetas_modules_when_no_business_offers_one_and_adds_one_in_one_tap', async () => {
    const calls = mockFetch(answers({}, { 'GET /api/workspace/modules': selling, 'PUT /api/workspace/modules/calls': selling }));
    renderAt('/showcase');
    const add = await screen.findByRole('button', { name: 'Add: Calls' }, LOADED);
    const inbox = screen.getAllByRole('listitem').find((li) => li.textContent?.includes('Inbox'))!;
    expect(within(inbox).getByText('In your flow')).toBeInTheDocument();
    expect(screen.getByRole('main')).not.toHaveTextContent('Knowledge base');
    await userEvent.click(add);
    await waitFor(() => expect(calls.some((c) => c.method === 'PUT' && c.path === '/api/workspace/modules/calls')).toBe(true));
  });

  it('leaves_only_what_takes_something_the_flow_makes', async () => {
    mockFetch(answers({ offers: [card({ consumes: ['person'] }), card({ offer_id: 'o2', title: 'Kargo', consumes: ['order'] })] }, { 'GET /api/workspace/modules': selling }));
    renderAt('/showcase');
    await userEvent.click(await screen.findByRole('button', { name: 'Fits my flow' }, LOADED));
    const shown = within(screen.getByRole('main'));
    expect(shown.getByRole('link', { name: 'Calls' })).toBeInTheDocument();
    expect(shown.getByRole('button', { name: 'Randevu hatırlatma' })).toBeInTheDocument();
    // Neither one that takes only what everybody has, nor one whose input nothing here makes.
    for (const out of ['Advertising', 'Kargo']) expect(shown.queryByText(out)).not.toBeInTheDocument();
  });

  it('finds_by_name_and_by_who_made_it', async () => {
    mockFetch(answers({ offers: [card()] }));
    renderAt('/showcase');
    await userEvent.type(await screen.findByRole('searchbox', { name: 'Search modules' }, LOADED), 'berber');
    await waitFor(() => expect(within(screen.getByRole('main')).queryByText('Calls')).not.toBeInTheDocument());
    expect(screen.getByRole('button', { name: 'Randevu hatırlatma' })).toBeInTheDocument();
  });

  it('gives_nothing_to_add_to_who_may_not', async () => {
    mockFetch(answers({}, { 'GET /api/auth/me': me, 'GET /api/workspace/modules': selling }));
    renderAt('/showcase');
    expect(await screen.findByRole('link', { name: 'Calls' }, LOADED)).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: /^Add/ })).not.toBeInTheDocument();
  });
});

describe('Benim modüllerim', () => {
  const row = (name: string) => screen.findByRole('listitem', { name }, LOADED);
  const path = (li: HTMLElement) => within(within(li).getByRole('list', { name: 'Where it is' })).getAllByRole('listitem').map((s) => s.dataset.step);

  it('offers_a_module_from_its_own_row', async () => {
    mockFetch(answers());
    renderAt('/showcase?tab=own');
    const li = await row('Stok sayımı');
    expect(path(li)).toEqual(['done', 'done', 'ahead']);
    await userEvent.click(within(li).getByRole('button', { name: 'Offer on the showcase' }));
    expect(within(await screen.findByRole('dialog')).getByRole('button', { name: 'Send for review' })).toBeInTheDocument();
  });

  it('brings_the_quotes_that_wait_to_the_modules_row', async () => {
    mockFetch(answers({ own: [own({ state: 'listed', listed_version: 1 })], quotes: [quote({ selling: true, offer_id: 'mine' })] }));
    const { router } = renderAt('/showcase?tab=own');
    const li = await row('Stok sayımı');
    expect(path(li)).toEqual(['done', 'done', 'done']);
    await userEvent.click(within(li).getByRole('button', { name: '1 quote' }));
    await waitFor(() => expect(router.state.location.search).toBe('?tab=quotes'));
  });

  it('leaves_out_modules_of_others_and_keeps_an_offer_whose_module_is_gone', async () => {
    mockFetch(answers({ taken_modules: ['stock-count'], own: [own({ module_id: 'eski', title: 'Eski modül', state: 'pending' })] }));
    renderAt('/showcase?tab=own');
    expect(path(await row('Eski modül'))).toEqual(['done', 'ahead', 'waits']);
    expect(screen.queryByRole('listitem', { name: 'Stok sayımı' })).not.toBeInTheDocument();
  });

  const calendar = { key: 'takvim', title: 'Teslim takvimi', about: 'Hangi iş ne zaman', place: 'inbox', screens: [{ name: 'list', title: 'Days' }], functions: [], does: [] };
  const proposal = (module: string) => ({ id: 7, at: '2026-12-29T10:00:00Z', by: 'Agent', module, closes: false, from: null, title: 'Advice', reason: 'Gerekli', status: 'waiting', decided_at: null, decided_by: null, note: null, touches: [],
    report: { ok: true, title: 'Deposit', place: null, steps: [], changes: [], warnings: [], reads: [], writes: [], screens: [], does: [] } });
  const code = (over: object) => ({ 'GET /api/code/state': { may_decide: true, version: 1, modules: [], removed: [], waiting: [], decided: [], versions: [], faults: [], ...over } });

  it('reads_a_module_that_joined_a_page_of_jeeta_from_its_code', async () => {
    // What it leaves in Jeeta's list says it is taken out, though it runs.
    const left = { ...modules.modules.at(-1)!, installed: false, blueprint: { ...modules.modules.at(-1)!.blueprint, id: 'takvim', name: 'Eski record' } };
    mockFetch(answers({}, { 'GET /api/workspace/modules': { ...modules, modules: [...modules.modules, left] }, ...code({ modules: [calendar] }) }));
    renderAt('/showcase?tab=own');
    const li = await row('Teslim takvimi');
    expect(path(li)).toEqual(['done', 'done', 'ahead']);
    expect(within(li).queryByRole('button')).not.toBeInTheDocument();
    expect(screen.queryByRole('listitem', { name: 'Eski record' })).not.toBeInTheDocument();
  });

  it.each([[true, 'Answer the proposal'], [false, "Waiting for the owner's yes"]])('says_what_a_proposed_module_waits_for (may decide: %s)', async (may_decide, words) => {
    mockFetch(answers({ taken_modules: ['baskasinin'] }, code({ may_decide, waiting: [proposal('kapora'), proposal('baskasinin')] })));
    renderAt('/showcase?tab=own');
    const li = await row('Deposit');
    expect(path(li)).toEqual(['waits', 'ahead', 'ahead']);
    expect(within(li).getByText(words)).toBeInTheDocument();
    // A change to a module taken from another business is not a module made here.
    expect(screen.getAllByRole('listitem', { name: 'Deposit' })).toHaveLength(1);
  });

  it('says_that_an_offer_was_taken_off_and_offers_it_again', async () => {
    mockFetch(answers({ own: [own({ state: 'listed', listed_version: 1, withdrawn: true, takers: 3 })] }));
    renderAt('/showcase?tab=own');
    const li = await row('Stok sayımı');
    expect(within(li).getByText('Taken off')).toBeInTheDocument();
    expect(within(li).getByText(/3 businesses added it/)).toBeInTheDocument();
    await userEvent.click(within(li).getByRole('button', { name: 'Offer on the showcase' }));
    expect(await screen.findByRole('dialog', { name: 'Offer on the showcase' })).toBeInTheDocument();
  });

  it('carries_an_offer_on_under_the_module_that_replaced_its_own', async () => {
    const calls = mockFetch(answers({ own: [own({ module_id: 'eski', title: 'Eski modül', state: 'listed', listed_version: 1 })] }, { 'POST /api/showcase/offers': own() }));
    renderAt('/showcase?tab=own');
    await userEvent.click(within(await row('Eski modül')).getByRole('button', { name: /More actions/ }));
    await userEvent.click(await screen.findByRole('menuitem', { name: 'Send a new version' }));
    await userEvent.click(within(await screen.findByRole('dialog')).getByRole('button', { name: 'Send for review' }));
    await waitFor(() => expect(sent(calls, '/api/showcase/offers')?.body).toMatchObject({ module_id: 'stock-count', offer_id: 'mine', title: 'Eski modül' }));
  });

  it('keeps_what_businesses_offer_when_jeetas_list_cannot_be_read', async () => {
    mockFetch(answers({ offers: [card()] }, { 'GET /api/workspace/modules': withStatus(503, { code: 'INTERNAL', message: 'x', details: {} }) }));
    renderAt('/showcase');
    expect(await screen.findByRole('button', { name: 'Randevu hatırlatma' }, LOADED)).toBeInTheDocument();
  });

  it('starts_one_with_an_agent_or_by_hand', async () => {
    mockFetch(answers());
    renderAt('/showcase?tab=own');
    await userEvent.click(await screen.findByRole('button', { name: /Have your agent make it/ }, LOADED));
    expect(within(await screen.findByRole('dialog')).getByDisplayValue(/\/mcp/)).toBeInTheDocument();
    await userEvent.keyboard('{Escape}');
    await userEvent.click(await screen.findByRole('button', { name: /Define it yourself/ }));
    expect(within(await screen.findByRole('dialog')).getByRole('textbox', { name: /Name/ })).toBeInTheDocument();
  });

  it('shows_quotes_and_orders_only_once_there_are_any', async () => {
    mockFetch(answers({ prices_open: true }));
    renderAt('/showcase?tab=own');
    await row('Stok sayımı');
    const tabs = within(screen.getByRole('group', { name: 'Sections of the showcase' }));
    expect(tabs.getAllByRole('button').map((b) => b.textContent)).toEqual(['Discover', 'My modules']);
  });
});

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
    await userEvent.click(within(sheet).getByRole('button', { name: 'Add' }));
    await waitFor(() => expect(sent(calls, '/api/showcase/offers/o1/take')).toBeTruthy());
  });

  it('takes_a_module_with_code_to_the_owners_answer', async () => {
    const calls = mockFetch(answers({ offers: [card({ runs_code: true })] }, {
      'GET /api/showcase/offers/o1': detail({ runs_code: true, code: { touches: [{ tool: 'jeeta_inbox_reply', module: 'inbox', reach: 'contact' }], does: ['Her sabah listeyi hazırlar'], screens: [] } }),
      'POST /api/showcase/offers/o1/take': { module_id: 'randevu', version: 1, proposal: 4 },
    }));
    const { router } = renderAt('/showcase?offer=o1');
    const sheet = await screen.findByRole('dialog', {}, LOADED);
    expect(await within(sheet).findByText('Her sabah listeyi hazırlar')).toBeInTheDocument();
    expect(within(sheet).getByText(/may reach customers/)).toBeInTheDocument();
    await userEvent.click(within(sheet).getByRole('button', { name: 'Add' }));
    await waitFor(() => expect(router.state.location.pathname).toBe('/own-modules'));
    expect(sent(calls, '/api/showcase/offers/o1/take')).toBeTruthy();
  });

  it('leads_to_the_owners_answer_while_the_code_waits_and_asks_again_after_a_no', async () => {
    const taken = { version: 1, module_id: 'randevu', newer: false, runs: false, waits: 4, trial_until: null };
    mockFetch(answers({}, { 'GET /api/showcase/offers/o1': detail({ runs_code: true, taken }) }));
    const { unmount } = renderAt('/showcase?offer=o1');
    expect(await screen.findByRole('button', { name: "Waiting for the owner's yes" }, LOADED)).toBeInTheDocument();
    unmount();
    mockFetch(answers({}, { 'GET /api/showcase/offers/o1': detail({ runs_code: true, taken: { ...taken, waits: null } }) }));
    renderAt('/showcase?offer=o1');
    expect(await screen.findByRole('button', { name: 'Add' }, LOADED)).toBeInTheDocument();
  });

  it('says_that_the_code_of_an_own_module_goes_out', async () => {
    const calls = mockFetch(answers({ code_modules: ['stock-count'] }, { 'POST /api/showcase/offers': own() }));
    renderAt('/showcase?tab=own&module=stock-count');
    const sheet = await screen.findByRole('dialog', {}, LOADED);
    expect(within(sheet).getByRole('button', { name: 'Send for review' })).toBeDisabled();
    await userEvent.click(within(sheet).getByRole('checkbox', { name: /read the code/ }));
    await userEvent.click(within(sheet).getByRole('button', { name: 'Send for review' }));
    await waitFor(() => expect(sent(calls, '/api/showcase/offers')?.body).toMatchObject({ code_is_read: true }));
  });

  it('accepts_the_price_it_shows_and_no_other', async () => {
    const answered = quote({ state: 'answered', price_minor: 150_000 });
    const calls = mockFetch(answers({ offers: [card({ pricing: { kind: 'quote' }, can_take: false, quote: answered })] }, {
      'GET /api/showcase/offers/o1': detail({ pricing: { kind: 'quote' }, can_take: false, quote: answered }),
      'POST /api/showcase/quotes/q1/decide': quote({ state: 'accepted', price_minor: 150_000 }),
    }));
    renderAt('/showcase?offer=o1');
    const sheet = await screen.findByRole('dialog', {}, LOADED);
    expect(await within(sheet).findByText(/1,500/)).toBeInTheDocument();
    expect(within(sheet).queryByRole('button', { name: 'Add' })).not.toBeInTheDocument();
    await userEvent.click(within(sheet).getByRole('button', { name: 'Accept' }));
    await waitFor(() => expect(sent(calls, '/api/showcase/quotes/q1/decide')?.body).toEqual({ accept: true, price_minor: 150_000 }));
  });

  it('sends_an_own_module_from_its_page_with_its_own_words', async () => {
    const calls = mockFetch(answers({}, { 'POST /api/showcase/offers': own() }));
    renderAt('/showcase?tab=own&module=stock-count');
    const sheet = await screen.findByRole('dialog', {}, LOADED);
    await userEvent.click(within(sheet).getByRole('button', { name: 'By quote' }));
    await userEvent.click(within(sheet).getByRole('button', { name: 'Send for review' }));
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
    await userEvent.type(await screen.findByLabelText(/^Price/, {}, LOADED), '1,250.50');
    await userEvent.click(screen.getByRole('button', { name: 'Send the price' }));
    await waitFor(() => expect(sent(calls, '/api/showcase/quotes/q1/answer')?.body).toEqual({ price_minor: 125_050 }));
  });

  it('shows_the_reviews_only_to_the_reviewer', async () => {
    mockFetch(answers({ offers: [card()] }));
    renderAt('/showcase?tab=reviews');
    expect(await screen.findByRole('button', { name: /Randevu hatırlatma/ }, LOADED)).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Approval' })).not.toBeInTheDocument();
  });

  it('sets_a_price_once_the_account_is_there', async () => {
    const payout = { name: 'Berber Ltd', iban: 'TR330006100519786457841326', address: 'Konya', contact: 'berber@example.test' };
    const calls = mockFetch(answers({ prices_open: true, payout }, { 'POST /api/showcase/offers': own() }));
    renderAt('/showcase?tab=own&module=stock-count');
    const sheet = await screen.findByRole('dialog', {}, LOADED);
    await userEvent.click(within(sheet).getByRole('button', { name: 'For a price' }));
    expect(within(sheet).getByRole('button', { name: 'Send for review' })).toBeDisabled();
    await userEvent.type(within(sheet).getByLabelText(/^Price/), '1,000');
    await userEvent.click(within(sheet).getByRole('button', { name: 'Send for review' }));
    await waitFor(() => expect(sent(calls, '/api/showcase/offers')?.body).toMatchObject({ pricing: { kind: 'price', price_minor: 100_000 } }));
  });

  it('orders_a_priced_module_at_the_price_it_shows', async () => {
    const priced = { pricing: { kind: 'price' as const, price_minor: 100_000 }, can_take: false, can_try: true };
    const calls = mockFetch(answers({ prices_open: true, offers: [card(priced)] }, {
      'GET /api/showcase/offers/o1': detail(priced),
      'POST /api/showcase/offers/o1/buy': order({ selling: false, state: 'waiting' }),
    }));
    renderAt('/showcase?offer=o1');
    const sheet = await screen.findByRole('dialog', {}, LOADED);
    expect(await within(sheet).findByRole('button', { name: 'Try for 7 days' })).toBeInTheDocument();
    await userEvent.click(within(sheet).getByRole('button', { name: /^Buy/ }));
    for (const [label, text] of [['Full name or company name', 'Ada'], ['E-mail', 'ada@example.test'], ['Phone', '0555'], ['Invoice address', 'Ankara']]) {
      await userEvent.type(within(sheet).getByLabelText(label), text);
    }
    await userEvent.click(within(sheet).getByRole('button', { name: 'Go to payment' }));
    await waitFor(() => expect(sent(calls, '/api/showcase/offers/o1/buy')?.body).toEqual({ name: 'Ada', email: 'ada@example.test', phone: '0555', address: 'Ankara', price_minor: 100_000 }));
  });

  it('pays_a_waiting_order_only_at_todays_price', async () => {
    const priced = { pricing: { kind: 'price' as const, price_minor: 100_000 }, can_take: false };
    const waiting = { selling: false, state: 'waiting' as const, pay_url: 'https://jeeta.test/pay/s1' };
    mockFetch(answers({ prices_open: true, offers: [card(priced)], orders: [order({ ...waiting, amount_minor: 90_000 }), order({ ...waiting, order_id: 's2', pay_url: 'https://jeeta.test/pay/s2' })] }, { 'GET /api/showcase/offers/o1': detail(priced) }));
    renderAt('/showcase?offer=o1');
    const sheet = await screen.findByRole('dialog', {}, LOADED);
    expect(await within(sheet).findByRole('link', { name: 'Go to payment' })).toHaveAttribute('href', 'https://jeeta.test/pay/s2');
    await userEvent.click(within(sheet).getByRole('button', { name: 'Correct my details' }));
    expect(within(sheet).getByLabelText('Phone')).toHaveValue('0555');
  });

  it('tries_a_by_quote_module_before_asking_for_a_price', async () => {
    const byQuote = { pricing: { kind: 'quote' as const }, can_take: false, can_try: true };
    const calls = mockFetch(answers({ offers: [card(byQuote)] }, { 'GET /api/showcase/offers/o1': detail(byQuote), 'POST /api/showcase/offers/o1/try': { module_id: 'randevu', version: 1 } }));
    renderAt('/showcase?offer=o1');
    const sheet = await screen.findByRole('dialog', {}, LOADED);
    await userEvent.click(await within(sheet).findByRole('button', { name: 'Try for 7 days' }));
    await waitFor(() => expect(sent(calls, '/api/showcase/offers/o1/try')).toBeTruthy());
  });

  it('asks_the_seller_alone_to_correct_a_refused_account', async () => {
    mockFetch(answers({ orders: [order({ transfer_refused: true }), order({ order_id: 's2', selling: false, title: 'Kargo' })] }));
    renderAt('/showcase?tab=orders');
    expect(await screen.findAllByText(/Your bank account was not accepted/, {}, LOADED)).toHaveLength(1);
    expect(screen.getAllByText(/Your share/)).toHaveLength(1);
  });

  it('gives_the_money_back_only_from_the_side_that_sold', async () => {
    const calls = mockFetch(answers({ orders: [order(), order({ order_id: 's2', selling: false, title: 'Kargo' })] }, { 'POST /api/showcase/orders/s1/refund': order({ state: 'refunded' }) }));
    renderAt('/showcase?tab=orders');
    const refund = await screen.findByRole('button', { name: 'Give the money back' }, LOADED);
    await userEvent.click(refund);
    await userEvent.click(within(await screen.findByRole('dialog')).getByRole('button', { name: 'Give the money back' }));
    await waitFor(() => expect(sent(calls, '/api/showcase/orders/s1/refund')?.body).toEqual({ amount_minor: 100_000 }));
  });
});
