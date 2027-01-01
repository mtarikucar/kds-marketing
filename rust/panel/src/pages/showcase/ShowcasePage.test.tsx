import { describe, expect, it } from 'vitest';
import { screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import type { MakerAnswer, QualityAnswer } from '@/api/quality';
import type { CheckResult, OwnOffer, Showcase, ShowcaseCard, ShowcaseDetail, ShowcaseOrder, ShowcaseQuote } from '@/api/showcase';
import { me } from '@/test/fixtures';
import { LOADED } from '@/test/leads';
import { legacyModules } from '@/test/modules';
import { mockFetch, renderAt, withStatus, type FetchCall } from '@/test/render';

// The store as a person uses it: another business's module is one tap away when it is free, a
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
  state: 'pending', reason: null, listed_version: null, withdrawn: false, takers: 0, stopped: [], ...over,
});
const order = (over: Partial<ShowcaseOrder> = {}): ShowcaseOrder => ({
  order_id: 's1', offer_id: 'o1', title: 'Randevu hatırlatma', selling: true, state: 'paid', amount_minor: 100_000, seller_minor: 80_000, currency: 'TRY',
  seller: { name: 'Berber Ltd', address: 'Konya', contact: 'berber@example.test' }, payer: { name: 'Ada', email: 'ada@example.test', phone: '0555', address: 'Ankara' },
  pay_url: null, paid_at: '2026-12-29T10:00:00Z', installed: true, transfer: 'none', transfer_from: '2027-01-20T10:00:00Z', transfer_refused: false, can_refund: true, ...over,
});
const said: MakerAnswer = { state: 'met', why: 'Tried here' };
/** The two questions its maker answers, and one that is Jeeta's. */
const quality = (maker: MakerAnswer | null) => [{ module_id: 'stock-count', name: 'Stok sayımı', met: 1, answers: [
  { question: 'deployability', asks: 'Can it be taken back alone?', state: 'met', why: 'Each version is its own.', by: 'jeeta' },
  ...[['usability', 'Does the work succeed at the first try?'], ['fault_tolerance', 'Does its failure stay inside it?']].map(([question, asks]) => ({ question, asks, state: maker?.state ?? null, why: maker?.why ?? null, by: 'maker' })),
] }];
/** What the inspection finds: one thing to put right unless it is `ready`. */
const checked = (ready: boolean): CheckResult => ({
  module_id: 'stock-count', ready, jeetas_own: false, problems: [],
  inspection: { rules: 1, at: '2027-01-01T10:00:00Z', passed: ready, checks: [
    { id: 'joins_by_topic', criteria: 'architecture', asks: 'Can other modules be joined to it through topics?', verdict: ready ? 'passed' : 'failed', found: ready ? [] : ['it takes no topic and gives none [consumes, produces]'] },
    { id: 'proven', criteria: 'method', asks: 'Does something show each of them?', verdict: 'look', found: ['Count the shelves: 12 were counted'] },
  ] },
});
const answers = (over: Partial<Showcase> = {}, more: Record<string, unknown> = {}) => ({
  'GET /api/auth/me': managing,
  'GET /api/workspace/modules': modules,
  'GET /api/showcase/numbers': { modules: [] },
  'GET /api/workspace/quality': quality(said),
  'POST /api/showcase/check': checked(true),
  'GET /api/showcase': { offers: [], own: [], quotes: [], orders: [], payout: null, prices_open: false, taken_modules: [], code_modules: [], reviewer: false, seller_known: true, ...over },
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
    renderAt('/showcase?show=all');
    const add = await screen.findByRole('button', { name: 'Add: Calls' }, LOADED);
    const inbox = screen.getAllByRole('listitem').find((li) => li.textContent?.includes('Inbox'))!;
    expect(within(inbox).getByText('In your flow')).toBeInTheDocument();
    expect(screen.getByRole('main')).not.toHaveTextContent('Knowledge base');
    await userEvent.click(add);
    await waitFor(() => expect(calls.some((c) => c.method === 'PUT' && c.path === '/api/workspace/modules/calls')).toBe(true));
  });

  it('leaves_only_what_takes_something_the_flow_makes', async () => {
    mockFetch(answers({ offers: [card({ consumes: ['person'] }), card({ offer_id: 'o2', title: 'Kargo', consumes: ['order'] })] }, { 'GET /api/workspace/modules': selling }));
    renderAt('/showcase?show=all');
    await userEvent.click(await screen.findByRole('button', { name: 'Fits my flow' }, LOADED));
    const shown = within(screen.getByRole('main'));
    expect(shown.getByRole('link', { name: 'Calls' })).toBeInTheDocument();
    expect(shown.getByRole('link', { name: 'Randevu hatırlatma' })).toBeInTheDocument();
    // Neither one that takes only what everybody has, nor one whose input nothing here makes.
    for (const out of ['Advertising', 'Kargo']) expect(shown.queryByText(out)).not.toBeInTheDocument();
  });

  it('finds_by_name_and_by_who_made_it', async () => {
    mockFetch(answers({ offers: [card()] }));
    renderAt('/showcase');
    await userEvent.type(await screen.findByRole('searchbox', { name: 'Search modules' }, LOADED), 'berber');
    await waitFor(() => expect(within(screen.getByRole('main')).queryByText('Calls')).not.toBeInTheDocument());
    expect(screen.getByRole('link', { name: 'Randevu hatırlatma' })).toBeInTheDocument();
  });

  it('gives_nothing_to_add_to_who_may_not', async () => {
    mockFetch(answers({}, { 'GET /api/auth/me': me, 'GET /api/workspace/modules': selling }));
    renderAt('/showcase');
    expect(await screen.findByRole('link', { name: 'Calls' }, LOADED)).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: /^Add/ })).not.toBeInTheDocument();
  });
});

describe('Vitrinin girişi', () => {
  const daysAgo = (n: number) => new Date(Date.now() - n * 86_400_000).toISOString();
  const jeeta = (module_id: string, businesses: number) => ({ module_id, offer_id: null, name: module_id, maker: null, businesses, lately: null, since: null });
  const theirs = (offer_id: string, businesses: number, since: string) => ({ module_id: null, offer_id, name: offer_id, maker: 'Berber', businesses, lately: businesses, since });
  const store = (numbers: object[]) => answers(
    { offers: [card({ consumes: ['person'] }), card({ offer_id: 'o2', title: 'Kargo', consumes: ['order'] })] },
    { 'GET /api/workspace/modules': selling, 'GET /api/showcase/numbers': { modules: numbers } },
  );
  const names = (shelf: HTMLElement) => within(shelf).getAllByRole('listitem').map((li) => li.textContent);

  it('opens_on_what_fits_what_is_new_and_what_most_businesses_use', async () => {
    mockFetch(store([jeeta('inbox', 12), theirs('o1', 3, daysAgo(2)), theirs('o2', 1, daysAgo(30)), jeeta('calls', 0)]));
    renderAt('/showcase');
    const used = names(await screen.findByRole('region', { name: 'Most used' }, LOADED));
    expect(used.map((x) => x!.match(/Inbox|Randevu hatırlatma|Kargo|Calls/)?.[0])).toEqual(['Inbox', 'Randevu hatırlatma', 'Kargo']);
    expect(used[0]).toContain('12 businesses');
    // New is what came in the last seven days.
    expect(names(screen.getByRole('region', { name: 'New this week' }))).toHaveLength(1);
    // Where it would stand: after the module here that makes what it takes.
    const fits = names(screen.getByRole('region', { name: 'Fits your flow' }));
    expect(fits[0]).toMatch(/Inbox.*Person.*Randevu hatırlatma/);
    expect(fits).toHaveLength(2);
  });

  it('starts_a_module_for_the_work_nobody_has_made', async () => {
    mockFetch(answers({}, { 'GET /api/workspace/modules': selling, 'GET /api/showcase/numbers': { modules: [jeeta('inbox', 12)], wanted: [{ kind: 'trend', businesses: 31, waited_by: ['Fikirler'] }] } }));
    renderAt('/showcase');
    const shelf = await screen.findByRole('region', { name: 'Wanted, nobody has built it yet' }, LOADED);
    expect(within(shelf).getByText('31 businesses wait for it in Fikirler')).toBeInTheDocument();
    await userEvent.click(within(shelf).getByRole('link', { name: 'Build it: Trend' }));
    const form = await screen.findByRole('dialog', {}, LOADED);
    // Both what it takes and what it gives name every kind; only the second is chosen.
    expect(within(form).getAllByRole('button', { name: 'Trend' }).map((b) => b.getAttribute('aria-pressed'))).toEqual(['false', 'true']);
    await userEvent.click(within(form).getByRole('button', { name: 'Have your agent make it' }));
    expect(await screen.findByDisplayValue(/gives “Trend” \(trend\)/)).toBeInTheDocument();
  });

  it('leaves_out_a_shelf_with_nothing_on_it', async () => {
    mockFetch(store([jeeta('inbox', 12)]));
    renderAt('/showcase');
    await screen.findByRole('region', { name: 'Most used' }, LOADED);
    expect(screen.queryByRole('region', { name: 'New this week' })).not.toBeInTheDocument();
  });

  it('shows_all_of_a_shelf_and_comes_back', async () => {
    mockFetch(store([jeeta('inbox', 12), theirs('o2', 40, daysAgo(30))]));
    const { router } = renderAt('/showcase');
    await userEvent.click(await screen.findByRole('button', { name: 'See all: Most used' }, LOADED));
    expect(router.state.location.search).toBe('?tab=market&show=used');
    expect(within(screen.getByRole('main')).getAllByRole('listitem').map((li) => li.textContent!.slice(0, 5))).toEqual(['Kargo', 'Inbox']);
    await userEvent.click(screen.getByRole('button', { name: 'Back to the front of the store' }));
    expect(await screen.findByRole('region', { name: 'Most used' })).toBeInTheDocument();
  });

  it('shows_the_whole_list_and_every_wanted_work_from_the_front', async () => {
    const kinds = ['a', 'b', 'c', 'd', 'e', 'f', 'g', 'h'];
    mockFetch(answers({ own: [own({ state: 'listed', listed_version: 1 })] }, { 'GET /api/workspace/modules': selling, 'GET /api/showcase/numbers': { modules: [jeeta('inbox', 12)], wanted: kinds.map((kind, i) => ({ kind, businesses: 20 - i, waited_by: ['Fikirler'] })) } }));
    renderAt('/showcase');
    const wanted = await screen.findByRole('region', { name: 'Wanted, nobody has built it yet' }, LOADED);
    expect(within(wanted).getAllByRole('link', { name: /Build it/ })).toHaveLength(6);
    await userEvent.click(within(wanted).getByRole('button', { name: /^See all/ }));
    expect(within(wanted).getAllByRole('link', { name: /Build it/ })).toHaveLength(8);
    await userEvent.click(screen.getByRole('button', { name: 'All modules' }));
    // What this business made itself stands there like anybody else's, and says so.
    const mine = (await screen.findAllByRole('listitem')).find((li) => li.textContent?.includes('Stok sayımı'))!;
    expect(within(mine).getByText('Yours')).toBeInTheDocument();
  });
});

describe('Bir modülün sayfası', () => {
  it('tells_what_a_module_does_and_what_goes_on_from_it', async () => {
    mockFetch(answers(
      { offers: [card({ consumes: ['order'], produces: ['person'] }), card({ offer_id: 'o2', title: 'Kargo', seller: 'Berber', consumes: ['person'] }), card({ offer_id: 'o3', title: 'Fatura', seller: 'Berber' })] },
      { 'GET /api/showcase/offers/o1': detail(), 'GET /api/showcase/numbers': { modules: [{ module_id: null, offer_id: 'o1', name: 'x', maker: 'Berber', businesses: 34, lately: 6, since: null }] } },
    ));
    renderAt('/showcase/o1');
    expect(await screen.findByText('Randevuları bul', {}, LOADED)).toBeInTheDocument();
    expect(await screen.findByText('34', {}, LOADED)).toBeInTheDocument();
    expect(screen.getByText('+6')).toBeInTheDocument();
    expect(within(screen.getByRole('region', { name: 'What goes on from it' })).getByRole('link', { name: 'Kargo' })).toHaveAttribute('href', '/showcase/o2');
    // One that goes on from it is not told twice.
    expect(within(screen.getByRole('region', { name: 'More from Berber' })).getAllByRole('listitem')).toHaveLength(1);
  });

  it('copies_the_address_of_the_page', async () => {
    const user = userEvent.setup();
    mockFetch(answers({ offers: [card()] }, { 'GET /api/showcase/offers/o1': detail() }));
    renderAt('/showcase/o1');
    await user.click(await screen.findByRole('button', { name: 'Share' }, LOADED));
    expect(await navigator.clipboard.readText()).toBe(`${window.location.origin}/showcase/o1`);
  });

  it('opens_one_of_jeetas_that_runs_here_and_adds_one_that_does_not', async () => {
    const calls = mockFetch(answers({}, { 'GET /api/workspace/modules': selling, 'PUT /api/workspace/modules/calls': selling }));
    const { unmount } = renderAt('/showcase/inbox');
    expect(await screen.findByRole('link', { name: 'Open the module' }, LOADED)).toHaveAttribute('href', '/inbox');
    unmount();
    renderAt('/showcase/calls');
    await userEvent.click(await screen.findByRole('button', { name: 'Add: Calls' }, LOADED));
    await waitFor(() => expect(calls.some((c) => c.method === 'PUT')).toBe(true));
  });

  it('shows_the_maker_what_the_others_see_once_it_is_listed', async () => {
    mockFetch(answers({ own: [own({ state: 'listed', listed_version: 1 })] }, { 'GET /api/showcase/numbers': { modules: [{ offer_id: 'mine', module_id: null, businesses: 18, lately: 6, since: null, weeks: [] }], wanted: [] } }));
    renderAt('/showcase/mine');
    expect(await screen.findByRole('heading', { name: 'Stok sayımı', level: 1 }, LOADED)).toBeInTheDocument();
    expect(await screen.findByText('18')).toBeInTheDocument();
    expect(screen.getByRole('link', { name: 'My modules' })).toHaveAttribute('href', '/showcase?tab=own');
  });

  it('sends_the_maker_of_one_not_listed_to_their_own_modules_and_says_when_there_is_none', async () => {
    mockFetch(answers({ own: [own()] }));
    const { router, unmount } = renderAt('/showcase/mine');
    await waitFor(() => expect(router.state.location.search).toBe('?tab=own'), LOADED);
    unmount();
    renderAt('/showcase/yok');
    expect(await screen.findByText('This module is not in the store', {}, LOADED)).toBeInTheDocument();
  });
});

describe('My modules', () => {
  const row = (name: string) => screen.findByRole('listitem', { name }, LOADED);
  const path = (li: HTMLElement) => within(within(li).getByRole('list', { name: 'Where it is' })).getAllByRole('listitem').map((s) => s.dataset.step);

  it('offers_a_module_from_its_own_row', async () => {
    mockFetch(answers());
    renderAt('/showcase?tab=own');
    const li = await row('Stok sayımı');
    expect(path(li)).toEqual(['done', 'done', 'ahead']);
    await userEvent.click(within(li).getByRole('button', { name: 'Offer in the store' }));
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

  it('shows_the_maker_how_a_module_grew', async () => {
    mockFetch(answers({ own: [own({ state: 'listed', listed_version: 1, takers: 3 })] }, { 'GET /api/showcase/numbers': { modules: [{ module_id: null, offer_id: 'mine', name: 'x', maker: 'Ben', businesses: 3, lately: 2, since: null, weeks: [0, 0, 0, 0, 0, 1, 1, 3] }] } }));
    renderAt('/showcase?tab=own');
    const li = await row('Stok sayımı');
    expect(await within(li).findByRole('img', { name: 'Businesses that have it, week by week: 0, 0, 0, 0, 0, 1, 1, 3' })).toBeInTheDocument();
    expect(within(li).getByText('+2 this week')).toBeInTheDocument();
    expect(within(li).getByRole('button', { name: 'Share: Stok sayımı' })).toBeInTheDocument();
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
  const code = (over: object) => ({ 'GET /api/code/state': { may_decide: true, version: 1, modules: [], removed: [], stopped: {}, waiting: [], decided: [], versions: [], faults: [], records: [], ...over } });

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
    await userEvent.click(within(li).getByRole('button', { name: 'Offer in the store' }));
    expect(await screen.findByRole('dialog', { name: 'Offer in the store' })).toBeInTheDocument();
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
    expect(await screen.findByRole('link', { name: 'Randevu hatırlatma' }, LOADED)).toBeInTheDocument();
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
    const tabs = within(screen.getByRole('group', { name: 'Sections of the store' }));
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
    await userEvent.click(await screen.findByRole('link', { name: /Randevu hatırlatma/ }, LOADED));
    expect(await screen.findByText('Mesajı yaz', {}, LOADED)).toBeInTheDocument();
    await userEvent.click(screen.getByRole('button', { name: 'Add' }));
    await waitFor(() => expect(sent(calls, '/api/showcase/offers/o1/take')).toBeTruthy());
  });

  it('takes_a_module_with_code_to_the_owners_answer', async () => {
    const calls = mockFetch(answers({ offers: [card({ runs_code: true })] }, {
      'GET /api/showcase/offers/o1': detail({ runs_code: true, code: { touches: [{ tool: 'jeeta_inbox_reply', module: 'inbox', reach: 'contact' }], does: ['Her sabah listeyi hazırlar'], screens: [], health_records: false } }),
      'POST /api/showcase/offers/o1/take': { module_id: 'randevu', version: 1, proposal: 4 },
    }));
    const { router } = renderAt('/showcase?offer=o1');
    expect(await screen.findByText('Her sabah listeyi hazırlar', {}, LOADED)).toBeInTheDocument();
    expect(screen.getByText(/may reach customers/)).toBeInTheDocument();
    await userEvent.click(screen.getByRole('button', { name: 'Add' }));
    await waitFor(() => expect(router.state.location.pathname).toBe('/own-modules'));
    expect(sent(calls, '/api/showcase/offers/o1/take')).toBeTruthy();
  });

  it('leads_to_the_owners_answer_while_the_code_waits_and_asks_again_after_a_no', async () => {
    const taken = { version: 1, module_id: 'randevu', newer: false, runs: false, waits: 4, trial_until: null, keeps_version: false };
    mockFetch(answers({ offers: [card()] }, { 'GET /api/showcase/offers/o1': detail({ runs_code: true, taken }) }));
    const { unmount } = renderAt('/showcase/o1');
    expect(await screen.findByRole('button', { name: "Waiting for the owner's yes" }, LOADED)).toBeInTheDocument();
    unmount();
    mockFetch(answers({ offers: [card()] }, { 'GET /api/showcase/offers/o1': detail({ runs_code: true, taken: { ...taken, waits: null } }) }));
    renderAt('/showcase/o1');
    expect(await screen.findByRole('button', { name: 'Add' }, LOADED)).toBeInTheDocument();
  });

  it('keeps_the_version_of_a_taken_module_and_lets_newer_ones_come_again', async () => {
    const taken = { version: 1, module_id: 'randevu', newer: false, runs: true, waits: null, trial_until: null, keeps_version: false };
    const calls = mockFetch(answers({ offers: [card()] }, {
      'GET /api/showcase/offers/o1': detail({ runs_code: true, taken }),
      'POST /api/showcase/offers/o1/keep': {},
    }));
    renderAt('/showcase/o1');
    const arrives = await screen.findByRole('switch', { name: 'New versions arrive by themselves' }, LOADED);
    expect(arrives).toBeChecked();
    await userEvent.click(arrives);
    await waitFor(() => expect(sent(calls, '/api/showcase/offers/o1/keep')?.body).toEqual({ keep: true }));
  });

  it('says_that_the_code_of_an_own_module_goes_out', async () => {
    const calls = mockFetch(answers({ code_modules: ['stock-count'] }, { 'POST /api/showcase/offers': own() }));
    renderAt('/showcase?tab=own&module=stock-count');
    const sheet = await screen.findByRole('dialog', {}, LOADED);
    expect(within(sheet).getByRole('button', { name: 'Send for review' })).toBeDisabled();
    await userEvent.click(within(sheet).getByRole('checkbox', { name: /read the code/ }));
    expect(within(sheet).getByRole('button', { name: 'Send for review' })).toBeDisabled();
    await userEvent.click(within(within(sheet).getByRole('group', { name: /people’s health/ })).getByText('Yes'));
    await userEvent.click(within(sheet).getByRole('button', { name: 'Send for review' }));
    await waitFor(() => expect(sent(calls, '/api/showcase/offers')?.body).toMatchObject({ code_is_read: true, health_records: true }));
  });

  it('accepts_the_price_it_shows_and_no_other', async () => {
    const answered = quote({ state: 'answered', price_minor: 150_000 });
    const calls = mockFetch(answers({ offers: [card({ pricing: { kind: 'quote' }, can_take: false, quote: answered })] }, {
      'GET /api/showcase/offers/o1': detail({ pricing: { kind: 'quote' }, can_take: false, quote: answered }),
      'POST /api/showcase/quotes/q1/decide': quote({ state: 'accepted', price_minor: 150_000 }),
    }));
    renderAt('/showcase/o1');
    expect(await screen.findByText(/1,500/)).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Add' })).not.toBeInTheDocument();
    await userEvent.click(screen.getByRole('button', { name: 'Accept' }));
    await waitFor(() => expect(sent(calls, '/api/showcase/quotes/q1/decide')?.body).toEqual({ accept: true, price_minor: 150_000 }));
  });

  it('sends_an_own_module_from_its_page_with_its_own_words', async () => {
    const calls = mockFetch(answers({}, { 'POST /api/showcase/offers': own() }));
    renderAt('/showcase?tab=own&module=stock-count');
    const sheet = await screen.findByRole('dialog', {}, LOADED);
    await userEvent.click(within(sheet).getByRole('button', { name: 'By quote' }));
    await userEvent.click(within(sheet).getByRole('button', { name: 'Send for review' }));
    await waitFor(() => expect(sent(calls, '/api/showcase/offers')?.body).toEqual({
      module_id: 'stock-count', title: 'Stok sayımı', summary: 'Rafları haftalık sayar.', pricing: { kind: 'quote' }, note: '', answers: { usability: said, fault_tolerance: said },
      making: { problem: '', decisions: [], stories: [], out_of_scope: '', review: { rules: '', request: '' }, support: '', sources: '' },
    }));
  });

  it('keeps_a_module_that_fails_the_inspection_here_and_says_what_it_lacks', async () => {
    const calls = mockFetch(answers({}, { 'POST /api/showcase/check': checked(false), 'POST /api/showcase/offers': own() }));
    renderAt('/showcase?tab=own&module=stock-count');
    const sheet = within(await screen.findByRole('dialog', {}, LOADED));
    await userEvent.type(sheet.getByLabelText('Whose problem does it solve, and which?'), 'Shelves run empty');
    await userEvent.click(sheet.getByRole('button', { name: 'Send for review' }));
    const found = await sheet.findByRole('status', { name: 'Automatic inspection' });
    expect(found).toHaveTextContent('It cannot go to review yet');
    expect(found).toHaveTextContent('it takes no topic and gives none');
    expect(found).not.toHaveTextContent('[');
    expect(sent(calls, '/api/showcase/check')?.body).toMatchObject({ module_id: 'stock-count', making: { problem: 'Shelves run empty' } });
    expect(sent(calls, '/api/showcase/offers')).toBeUndefined();
  });

  it('lets_the_reviewer_list_only_what_passed_the_inspection', async () => {
    const version = (over: object) => ({
      offer_id: 'o1', version: 1, seller: 'Berber', title: 'Stock count', summary: 'Counts', pricing: { kind: 'free' }, note: '', listed_version: null,
      blueprint: { id: 'stok', name: 'Stock count', description: '', version: '1', requirements: [], workflow: ['Say'], builtin: false },
      code: null, touches: [], health_records: false, seller_is: null, findings: [], findings_left_out: 0, news: null, ...over,
    });
    const waiting = [version({ inspection: null }), version({ offer_id: 'o2', inspection: checked(true).inspection })];
    mockFetch(answers({ reviewer: true }, { 'GET /api/showcase/reviews': { running: [], waiting, listed: [], sales: [] } }));
    renderAt('/showcase?tab=reviews');
    const lists = await screen.findAllByRole('button', { name: 'Put in the store' }, LOADED);
    expect(lists[0]).toBeDisabled();
    expect(lists[1]).toBeEnabled();
    await userEvent.click(screen.getByRole('button', { name: /For the reviewer to read \(1\)/ }));
    expect(screen.getByText('Count the shelves: 12 were counted')).toBeInTheDocument();
  });

  it('sends_a_module_only_with_every_question_answered', async () => {
    const calls = mockFetch(answers({}, { 'GET /api/workspace/quality': quality(null), 'POST /api/showcase/offers': own() }));
    renderAt('/showcase?tab=own&module=stock-count');
    const sheet = within(await screen.findByRole('dialog', {}, LOADED));
    await userEvent.click(within(await sheet.findByRole('group', { name: 'Does the work succeed at the first try?' })).getByText('Yes'));
    await userEvent.type(sheet.getByLabelText('How do you know?'), 'Tried here');
    expect(sheet.getByRole('button', { name: 'Send for review' })).toBeDisabled();
    // Saying that something is missing is an answer like the others.
    await userEvent.click(within(sheet.getByRole('group', { name: 'Does its failure stay inside it?' })).getByText('No'));
    await userEvent.type(sheet.getByLabelText('What is missing?'), 'It stops everything');
    await userEvent.click(sheet.getByRole('button', { name: 'Send for review' }));
    await waitFor(() => expect(sent(calls, '/api/showcase/offers')?.body).toMatchObject({ answers: { usability: said, fault_tolerance: { state: 'missing', why: 'It stops everything' } } }));
  });

  it('shows_a_buyer_what_the_module_lacks_and_whose_word_it_is', async () => {
    const lacks: MakerAnswer = { state: 'missing', why: 'Only two people tried it' };
    mockFetch(answers({ offers: [card()] }, { 'GET /api/showcase/offers/o1': detail({ answers: quality(lacks)[0].answers as QualityAnswer[] }) }));
    renderAt('/showcase/o1');
    const box = within(await screen.findByRole('region', { name: /Stands on its own/ }, LOADED));
    expect(box.getByText('1 of 3')).toBeInTheDocument();
    expect(box.queryByText(lacks.why)).not.toBeInTheDocument();
    await userEvent.click(box.getByRole('button', { name: 'Does the work succeed at the first try?' }));
    expect(box.getByText(lacks.why)).toBeInTheDocument();
    expect(box.getByText('Usability · Said by who made it')).toBeInTheDocument();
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

  it('stops_a_version_in_every_business_with_a_reason', async () => {
    const running = { offer_id: 'o1', version: 2, title: 'Stock count', seller: 'Berber', businesses: 3, runs: 120, seconds: 90, days: [{ day: '2026-12-30', runs: 120, seconds: 90 }], stopped: null };
    const reviews = { running: [running], waiting: [], listed: [], sales: [] };
    const calls = mockFetch(answers({ reviewer: true }, { 'GET /api/showcase/reviews': reviews, 'POST /api/showcase/offers/o1/stop': reviews }));
    renderAt('/showcase?tab=reviews');
    const row = await screen.findByRole('listitem', { name: 'Stock count' }, LOADED);
    expect(row).toHaveTextContent('120 runs · 2 minutes');
    await userEvent.click(within(row).getByRole('button', { name: 'Stop' }));
    const stop = within(row).getByRole('button', { name: 'Stop in every business' });
    expect(stop).toBeDisabled();
    await userEvent.type(within(row).getByLabelText('Why are you stopping it?'), 'It reads too much');
    await userEvent.click(stop);
    await waitFor(() => expect(sent(calls, '/api/showcase/offers/o1/stop')?.body).toEqual({ version: 2, stop: true, reason: 'It reads too much' }));
  });

  it('lists_a_module_with_code_only_once_its_seller_is_known', async () => {
    const seller = { known: false, who: null, checked_at: null, owners: ['ada@example.test'], name: 'Berber Ltd', address: 'Konya', contact: null };
    const waiting = {
      offer_id: 'o1', version: 2, seller: 'Berber', title: 'Stock count', summary: 'Counts', pricing: { kind: 'free' }, note: '', listed_version: 1,
      blueprint: { id: 'stok', name: 'Stock count', description: '', version: '1', requirements: [], workflow: ['Say'], builtin: false },
      code: { code: 'x', tests: '', uses: [], does: [] }, touches: [], health_records: true, seller_is: seller,
      findings: [{ why: 'address', in_tests: false, line: 7, text: "fetch('https://a.example')" }], findings_left_out: 3,
      news: { since: 1, may_do_more: true, touches: [{ tool: 'jeeta_inbox_reply', module: 'inbox', reach: 'contact' }], does: [], consumes: [], produces: [], code: '-old line\n+new line\n', tests: '' },
    };
    const reviews = { running: [], waiting: [waiting], listed: [], sales: [] };
    const calls = mockFetch(answers({ reviewer: true }, { 'GET /api/showcase/reviews': reviews, 'POST /api/showcase/offers/o1/seller': reviews }));
    renderAt('/showcase?tab=reviews');
    const box = await screen.findByRole('region', { name: 'Seller' }, LOADED);
    expect(box).toHaveTextContent('ada@example.test');
    expect(screen.getByRole('button', { name: 'Put in the store' })).toBeDisabled();
    expect(screen.getByRole('region', { name: 'It may do more than before' })).toHaveTextContent('Inbox');
    expect(screen.getByRole('region', { name: 'Worth a second look' })).toHaveTextContent(/line 7.*3 more lines/);
    expect(screen.getByText('+new line')).toBeInTheDocument();
    expect(screen.getByText('Keeps health records')).toBeInTheDocument();
    await userEvent.type(within(box).getByLabelText('Who is it, and how did you see that?'), 'Ada Acar, trade register');
    await userEvent.click(within(box).getByRole('button', { name: 'I know who this is' }));
    await waitFor(() => expect(sent(calls, '/api/showcase/offers/o1/seller')?.body).toEqual({ known: true, who: 'Ada Acar, trade register', owners: ['ada@example.test'] }));
  });

  it('shows_the_reviews_only_to_the_reviewer', async () => {
    mockFetch(answers({ offers: [card()] }));
    renderAt('/showcase?tab=reviews');
    expect(await screen.findByRole('link', { name: /Randevu hatırlatma/ }, LOADED)).toBeInTheDocument();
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
    renderAt('/showcase/o1');
    expect(await screen.findByRole('button', { name: 'Try for 7 days' }, LOADED)).toBeInTheDocument();
    await userEvent.click(screen.getByRole('button', { name: /^Buy/ }));
    for (const [label, text] of [['Full name or company name', 'Ada'], ['E-mail', 'ada@example.test'], ['Phone', '0555'], ['Invoice address', 'Ankara']]) {
      await userEvent.type(screen.getByLabelText(label), text);
    }
    await userEvent.click(screen.getByRole('button', { name: 'Go to payment' }));
    await waitFor(() => expect(sent(calls, '/api/showcase/offers/o1/buy')?.body).toEqual({ name: 'Ada', email: 'ada@example.test', phone: '0555', address: 'Ankara', price_minor: 100_000 }));
  });

  it('pays_a_waiting_order_only_at_todays_price', async () => {
    const priced = { pricing: { kind: 'price' as const, price_minor: 100_000 }, can_take: false };
    const waiting = { selling: false, state: 'waiting' as const, pay_url: 'https://jeeta.test/pay/s1' };
    mockFetch(answers({ prices_open: true, offers: [card(priced)], orders: [order({ ...waiting, amount_minor: 90_000 }), order({ ...waiting, order_id: 's2', pay_url: 'https://jeeta.test/pay/s2' })] }, { 'GET /api/showcase/offers/o1': detail(priced) }));
    renderAt('/showcase/o1');
    expect(await screen.findByRole('link', { name: 'Go to payment' }, LOADED)).toHaveAttribute('href', 'https://jeeta.test/pay/s2');
    await userEvent.click(screen.getByRole('button', { name: 'Correct my details' }));
    expect(screen.getByLabelText('Phone')).toHaveValue('0555');
  });

  it('tries_a_by_quote_module_before_asking_for_a_price', async () => {
    const byQuote = { pricing: { kind: 'quote' as const }, can_take: false, can_try: true };
    const calls = mockFetch(answers({ offers: [card(byQuote)] }, { 'GET /api/showcase/offers/o1': detail(byQuote), 'POST /api/showcase/offers/o1/try': { module_id: 'randevu', version: 1 } }));
    renderAt('/showcase/o1');
    await userEvent.click(await screen.findByRole('button', { name: 'Try for 7 days' }, LOADED));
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
