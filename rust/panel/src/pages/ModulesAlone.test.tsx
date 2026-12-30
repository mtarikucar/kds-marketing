import { describe, expect, it } from 'vitest';
import { screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import en from '@/i18n/en.json';
import type { ModulesOut } from '@/api/modules';
import { me } from '@/test/fixtures';
import { agentsList, LOADED, leadsMe, mailbox, outreachSettings, team, template } from '@/test/leads';
import { material } from '@/test/materials';
import { inboxAnswers, person } from '@/test/inbox';
import { legacyModules, resultsRoutes } from '@/test/modules';
import { postsAnswers, postsOut, setViewport } from '@/test/postsPage';
import { mockFetch, renderAt, type FetchCall } from '@/test/render';
import { socialAccount } from '@/test/social';
import { valueOf } from './flow/RecordForm';
import { formatsFor } from './posts/PlanPost';

// Every module does its job in the panel with no other module installed (owner 2026-12-22).

/** A workspace with the knowledge base and `ids` alone. */
const only = (...ids: string[]): ModulesOut => {
  const base = legacyModules.modules[0];
  const extra = ids.filter((id) => !legacyModules.modules.some((m) => m.blueprint.id === id))
    .map((id) => ({ ...base, blueprint: { ...base.blueprint, id, name: id } }));
  return { ...legacyModules, modules: [...legacyModules.modules, ...extra].map((m) => ({ ...m, installed: m.required || ids.includes(m.blueprint.id) })) };
};
const sent = (calls: FetchCall[], method: string, path: string) => calls.find((c) => c.method === method && c.path === path)?.body as Record<string, unknown> | undefined;

describe('Takvim alone', () => {
  it('plans a post from a file at hand, a text and an account', async () => {
    setViewport('desk');
    const calls = mockFetch({
      ...postsAnswers(postsOut({ rows: [], counts: { all: 0, you: 0, stages: {} } })),
      'GET /api/workspace/modules': only('social'),
      'GET /api/social/accounts': [socialAccount],
      'GET /api/studio/materials': [material('m1', { title: 'Mavi kase' }), material('m2', { title: 'Draft', binding: { kind: 'unfiled' } })],
      'POST /api/social/posts': { slot: { id: 's1', state: 'ready' } },
    });
    renderAt('/social');
    await userEvent.click(await screen.findByRole('button', { name: en.postsPage.plan.open }, LOADED));
    const sheet = await screen.findByRole('dialog', { name: en.postsPage.plan.open });
    // A file that may not be posted as it stands is not offered.
    await userEvent.click(await within(sheet).findByRole('button', { name: /Mavi kase/ }));
    expect(within(sheet).queryByRole('button', { name: /Draft/ })).not.toBeInTheDocument();
    await userEvent.type(within(sheet).getByRole('textbox', { name: en.postsPage.plan.text }), 'Yeni sezon');
    await userEvent.click(within(sheet).getByRole('radio', { name: 'Story' }));
    await userEvent.click(within(sheet).getByRole('button', { name: en.postsPage.plan.submitNow }));
    await waitFor(() => expect(sent(calls, 'POST', '/api/social/posts')).toMatchObject({ capability_id: 'ig1', format: 'story', material_ids: ['m1'], text: 'Yeni sezon' }));
  });

  it('says that the account takes no post now, and too many hashtags, before a file is uploaded', async () => {
    setViewport('desk');
    const answer = { open: false, reason: 'quiet_hours', next_at: '2030-01-03T07:00:00Z', max_hashtags: 5 };
    mockFetch({
      ...postsAnswers(postsOut({ rows: [], counts: { all: 0, you: 0, stages: {} } })),
      'GET /api/workspace/modules': only('social'),
      'GET /api/social/accounts': [socialAccount],
      'GET /api/studio/materials': [material('m1', { title: 'Mavi kase' })],
      'GET /api/social/time-check': answer,
    });
    renderAt('/social');
    await userEvent.click(await screen.findByRole('button', { name: en.postsPage.plan.open }, LOADED));
    const sheet = await screen.findByRole('dialog', { name: en.postsPage.plan.open });
    const why = (await within(sheet).findByText(en.socialAccounts.refusal.quiet_hours)).closest('[role="status"]') as HTMLElement;
    await userEvent.click(await within(sheet).findByRole('button', { name: /Mavi kase/ }));
    expect(within(sheet).getByRole('button', { name: en.postsPage.plan.submitNow })).toBeDisabled();
    answer.open = true;
    await userEvent.click(within(why).getByRole('button'));
    const submit = await within(sheet).findByRole('button', { name: en.postsPage.plan.submitLater });
    await waitFor(() => expect(submit).toBeEnabled());
    await userEvent.type(within(sheet).getByRole('textbox', { name: en.postsPage.plan.text }), '#a #b #c #d #e #f');
    expect(await within(sheet).findByText(en.socialAccounts.refusal.too_many_hashtags)).toBeInTheDocument();
    expect(submit).toBeDisabled();
  });

  it('offers the formats an account takes the files in', () => {
    const photo = { mime: 'image/jpeg' };
    const video = { mime: 'video/mp4' };
    expect(formatsFor('instagram', [])).toEqual([]);
    expect(formatsFor('instagram', [photo])).toEqual(['feed_post', 'story']);
    expect(formatsFor('instagram', [video])).toEqual(['reel', 'story']);
    expect(formatsFor('instagram', [photo, photo])).toEqual(['carousel']);
    expect(formatsFor('tiktok', [photo])).toEqual([]);
    expect(formatsFor('x', [photo, photo])).toEqual([]);
  });
});

describe('Stüdyo alone', () => {
  it('takes a new idea itself where no ideas module is installed', async () => {
    setViewport('desk');
    mockFetch({ ...postsAnswers(postsOut({ rows: [], counts: { all: 0, you: 0, stages: {} } })), 'GET /api/workspace/modules': only('content') });
    renderAt('/content');
    expect(await screen.findByRole('textbox', { name: en.postsPage.composer.label }, LOADED)).toBeInTheDocument();
    // Nothing on the screen speaks of the module that is not there.
    expect(screen.queryByText('From Ideas and campaigns')).not.toBeInTheDocument();
    expect(screen.queryByText(/Ready for the calendar/)).not.toBeInTheDocument();
  });
});

describe('Satış alone', () => {
  it('opens an order for a customer written by hand', async () => {
    const stage = { key: 'deposit', label: 'Deposit', inbox: false, needs_approval: false, needs_payment: true, needs_full_payment: false };
    const calls = mockFetch({
      'GET /api/auth/me': me,
      'GET /api/workspace/modules': only('sales'),
      'GET /api/sales/orders': { items: [], stages: { set: true, stages: [stage], templates: [] } },
      'POST /api/sales/orders': { order: { id: 'o1' }, stage_label: 'Deposit', next: null, blocked_by: null, approvals: [] },
    });
    renderAt('/sales');
    await userEvent.click(await screen.findByRole('button', { name: en.sales.new.open }, LOADED));
    const save = await screen.findByRole('button', { name: en.sales.new.save });
    await userEvent.type(screen.getByLabelText(en.sales.new.name), 'Ada Yılmaz');
    await userEvent.type(screen.getByLabelText(en.sales.new.phone), '05550000000');
    await userEvent.type(screen.getByLabelText(en.sales.new.product), 'Figure');
    expect(save).toBeDisabled();
    await userEvent.type(screen.getByLabelText(en.sales.new.amount), '3,000');
    await userEvent.type(screen.getByLabelText(en.sales.new.paid), '500');
    await userEvent.click(save);
    await waitFor(() => expect(sent(calls, 'POST', '/api/sales/orders')).toMatchObject({
      customer: { name: 'Ada Yılmaz', phone: '05550000000' }, product: 'Figure', amount_minor: 300_000, paid_minor: 50_000, currency: 'TRY',
    }));
  });
});

describe('Satış alone, an order that needs the customer', () => {
  it('writes the approval the customer gave outside Jeeta', async () => {
    const stage = (key: string, label: string, needs_approval: boolean) => ({ key, label, inbox: false, needs_approval, needs_payment: false, needs_full_payment: false });
    const item = {
      order: { id: 'o1', journey_id: 'j', request_key: 'o1', product: 'Figure', amount_minor: 300_000, currency: 'TRY', paid_minor: 300_000, stage: 'proof', history: [], created_at: '2026-12-22T09:00:00Z', updated_at: '2026-12-22T09:00:00Z', closed_at: null, cancelled: false },
      stage_label: 'the approval at Preview', next: 'production', blocked_by: 'needs_approval', approvals: [],
    };
    const calls = mockFetch({
      'GET /api/auth/me': me,
      'GET /api/workspace/modules': only('sales'),
      'GET /api/sales/orders': { items: [item], stages: { set: true, stages: [stage('proof', 'the approval at Preview', true), stage('production', 'Production', false)], templates: [] } },
      'POST /api/approvals': { id: 'a1' },
      'POST /api/approvals/a1/answer': { id: 'a1', answer: 'approved' },
    });
    renderAt('/sales');
    const column = await screen.findByRole('region', { name: 'the approval at Preview' }, LOADED);
    await userEvent.click(within(column).getByRole('button', { name: new RegExp(en.sales.blocked.needs_approval) }));
    await userEvent.click(await screen.findByRole('button', { name: en.sales.customerApproved }));
    await waitFor(() => expect(sent(calls, 'POST', '/api/approvals/a1/answer')).toMatchObject({ answer: 'approved', by: 'customer' }));
    expect(sent(calls, 'POST', '/api/approvals')).toMatchObject({ subject_kind: 'order', subject_id: 'o1', version: 'v1' });
  });
});

describe('Geçmiş sonuçlar alone', () => {
  const answers = {
    ...resultsRoutes,
    'GET /api/auth/me': { ...me, memberships: [{ ...me.memberships[0], workspace_status: 'active' as const, permissions: [...me.memberships[0].permissions, 'flow.work'] }] },
    'GET /api/workspace/modules': only('results'),
    'GET /api/results/compare': {
      ...resultsRoutes['GET /api/results/compare'],
      sources: [{ source: 'channel:instagram', kind: 'channel', label: 'instagram', measured_by: [], sales: 1, revenue_minor: 100, currency: 'TRY', sample: 1, enough: false, value: 1 }],
    },
    'POST /api/flow/inbox': { record: {}, created: true, consumers: ['results'] },
  };

  it('takes a sale written by hand under the source it came from', async () => {
    const calls = mockFetch(answers);
    renderAt('/results');
    await screen.findByRole('cell', { name: /Instagram/ }, LOADED);
    // Nothing says it feeds a module that is not there.
    expect(screen.queryByText(/Ideas and campaigns/)).not.toBeInTheDocument();
    await userEvent.click(screen.getByRole('button', { name: 'Add a result' }));
    const sheet = await screen.findByRole('dialog', { name: 'Add a result' });
    await userEvent.type(within(sheet).getByLabelText('Where it came from'), 'Instagram');
    await userEvent.type(within(sheet).getByLabelText('Amount (TRY)'), '1,250.50');
    await userEvent.type(within(sheet).getByLabelText('Product'), 'Kupa');
    await userEvent.click(within(sheet).getByRole('button', { name: 'Add' }));
    await waitFor(() => expect(sent(calls, 'POST', '/api/flow/inbox')).toMatchObject({
      module_id: 'results', kind: 'sale', title: 'Kupa', data: { amount_minor: 125_050, currency: 'TRY', channel: 'instagram', product: 'Kupa' },
    }));
  });

  it('takes what was spent and what it brought', async () => {
    const calls = mockFetch(answers);
    renderAt('/results');
    await userEvent.click(await screen.findByRole('button', { name: 'Add a result' }, LOADED));
    const sheet = await screen.findByRole('dialog', { name: 'Add a result' });
    await userEvent.click(within(sheet).getByRole('radio', { name: 'Spend' }));
    await userEvent.type(within(sheet).getByLabelText('What it was spent on'), 'Fuar');
    await userEvent.type(within(sheet).getByLabelText('Spent (TRY)'), '500');
    await userEvent.type(within(sheet).getByLabelText(/How many wrote/), '12');
    await userEvent.click(within(sheet).getByRole('button', { name: 'Add' }));
    await waitFor(() => expect(sent(calls, 'POST', '/api/flow/inbox')).toMatchObject({
      module_id: 'results', kind: 'result', data: { channel: 'Fuar', metrics: { spent_minor: 50_000, currency: 'TRY', results: 12 } },
    }));
  });
});

describe('a module whose neighbour is not installed', () => {
  it('opens a file over the Studio when the library is not there', async () => {
    setViewport('desk');
    mockFetch({ ...postsAnswers(postsOut({ rows: [], counts: { all: 0, you: 0, stages: {} } })), 'GET /api/workspace/modules': only('content') });
    const { router } = renderAt('/materials?file=m1');
    await waitFor(() => expect(router.state.location.pathname + router.state.location.search).toBe('/content?files=1&file=m1'), LOADED);
  });

  it('opens the settings of the Studio on the Studio', async () => {
    setViewport('desk');
    mockFetch({ ...postsAnswers(postsOut({ rows: [], counts: { all: 0, you: 0, stages: {} } })), 'GET /api/workspace/modules': only('content') });
    const { router } = renderAt('/content');
    await waitFor(() => expect(screen.getAllByRole('button', { name: en.postsPage.header.settings })).toHaveLength(2), LOADED);
    await userEvent.click(within(screen.getByRole('main')).getByRole('button', { name: en.postsPage.header.settings }));
    await waitFor(() => expect(router.state.location.search).toBe('?settings=1&section=models'));
    expect(router.state.location.pathname).toBe('/content');
  });

  it('offers only the accounts the module needs', async () => {
    const locked = only('ads');
    const mod = locked.modules.find((m) => m.blueprint.id === 'ads')!;
    mod.blueprint = { ...mod.blueprint, requirements: ['ads'] };
    mockFetch({
      'GET /api/auth/me': { ...me, memberships: [{ ...me.memberships[0], workspace_status: 'active' as const, permissions: [...me.memberships[0].permissions, 'capabilities.manage'] }] },
      'GET /api/workspace/modules': { ...locked, availability: { ads: { ready: false, missing: ['ads'] } } },
      'GET /api/capabilities': [], 'GET /api/capability-groups': [], 'GET /api/flow': { kinds: [], nodes: [], edges: [], loose: [], sources: [] },
    });
    renderAt('/ads');
    // Right on the module's own page: nobody is sent to another one to connect.
    expect(await screen.findByRole('button', { name: /Meta/ }, LOADED)).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: /WhatsApp/ })).not.toBeInTheDocument();
  });
});

describe('Aday havuzu alone', () => {
  it('leads to what its prospects answered', async () => {
    mockFetch({ ...inboxAnswers, 'GET /api/workspace/modules': only('prospects'), 'GET /api/inbox/conversations': { items: [], next_cursor: null } });
    renderAt('/prospects');
    expect(await screen.findByRole('link', { name: 'Messages' }, LOADED)).toHaveAttribute('href', '/inbox');
    renderAt('/inbox');
    expect(await screen.findByRole('heading', { name: en.inbox.title }, LOADED)).toBeInTheDocument();
  });
});

describe('Erişim alone', () => {
  const answers = {
    'GET /api/auth/me': leadsMe, 'GET /api/agents': agentsList, 'GET /api/team': team,
    'GET /api/workspace/modules': only('outreach'),
    'GET /api/outreach/settings': outreachSettings, 'GET /api/outreach/templates': { items: [template(1)], next: null },
    'GET /api/capabilities': [mailbox], 'GET /api/outreach/campaigns': { items: [], next: null },
  };

  it('takes a person written by hand into the audience, with their permission', async () => {
    const calls = mockFetch({
      ...answers,
      'GET /api/inbox/people': [],
      'POST /api/inbox/people': { person: { id: 'p1', display_name: 'Ada Yılmaz', company: '', erased_at: null, merged_into: null }, created: true },
      'POST /api/inbox/people/p1/consents': {},
    });
    renderAt('/outreach/new');
    await userEvent.click(await screen.findByRole('button', { name: en.peoplePicker.new.title }, LOADED));
    const form = screen.getByRole('group', { name: en.peoplePicker.new.title });
    await userEvent.type(within(form).getByLabelText(en.peoplePicker.new.name), 'Ada Yılmaz');
    await userEvent.type(within(form).getByLabelText(en.peoplePicker.new.email), 'ada@example.com');
    await userEvent.click(within(form).getByRole('checkbox'));
    await userEvent.click(within(form).getByRole('button', { name: en.peoplePicker.new.save }));
    expect(await screen.findByText('Ada Yılmaz')).toBeInTheDocument();
    expect(sent(calls, 'POST', '/api/inbox/people')).toEqual({ display_name: 'Ada Yılmaz', identities: [{ channel: 'email', value: 'ada@example.com' }], source: 'import' });
    expect(sent(calls, 'POST', '/api/inbox/people/p1/consents')).toMatchObject({ channel: 'email', kind: 'explicit' });
  });

  it('opens the conversations its people write back in', async () => {
    mockFetch({ ...answers, 'GET /api/inbox/conversations': { items: [], next_cursor: null } });
    renderAt('/outreach');
    expect(await screen.findByRole('link', { name: en.leads.outreach.repliesLink }, LOADED)).toHaveAttribute('href', '/inbox');
    renderAt('/inbox');
    expect(await screen.findByRole('heading', { name: en.inbox.title }, LOADED)).toBeInTheDocument();
  });
});

describe('Gelen kutusu alone', () => {
  it('takes a person written by hand and opens them, ready to be written to', async () => {
    const calls = mockFetch({
      ...inboxAnswers,
      'GET /api/workspace/modules': only('inbox'),
      'POST /api/inbox/people': { person, created: true },
      [`POST /api/inbox/people/${person.id}/consents`]: {},
    });
    const { router } = renderAt('/inbox');
    await userEvent.click(await screen.findByRole('button', { name: 'Add' }, LOADED));
    await userEvent.click(await screen.findByRole('menuitem', { name: 'Person' }));
    const group = await screen.findByRole('group', { name: en.peoplePicker.new.title });
    await userEvent.type(within(group).getByLabelText(en.peoplePicker.new.name), 'Ada Yılmaz');
    await userEvent.type(within(group).getByLabelText(en.peoplePicker.new.email), 'ada@example.com');
    await userEvent.click(within(group).getByRole('button', { name: en.peoplePicker.new.save }));
    await waitFor(() => expect(router.state.location.search).toBe(`?person=${person.id}`));
    // Nothing said about permission: none is recorded.
    expect(sent(calls, 'POST', '/api/inbox/people')).toMatchObject({ display_name: 'Ada Yılmaz', identities: [{ channel: 'email', value: 'ada@example.com' }] });
    expect(sent(calls, 'POST', `/api/inbox/people/${person.id}/consents`)).toBeUndefined();
  });
});

describe('Reklam alone', () => {
  it('shows who filled in an ad form and how to reach them', async () => {
    mockFetch({
      'GET /api/auth/me': { ...me, memberships: [{ ...me.memberships[0], workspace_status: 'active' as const, permissions: [...me.memberships[0].permissions, 'ads.work', 'inbox.work'] }] },
      'GET /api/workspace/modules': only('ads'),
      'GET /api/ads/campaigns': { campaigns: [], next_before: null },
      'GET /api/flow/modules/ads/records': { module_id: 'ads', view: 'produced', records: [{ id: 'r1', kind: 'lead', producer: 'ads', title: 'Ad formu başvurusu', summary: '', link: null, data: { person_id: person.id }, inputs: [], created_by: null, created_at: '2026-12-22T09:00:00Z' }] },
      [`GET /api/inbox/people/${person.id}`]: {
        person, conversations: [], open_journey: null,
        identities: [{ id: 'i1', workspace_id: person.workspace_id, person_id: person.id, channel: 'phone', value_normalized: '+905550000077', value_display: '+905550000077', active: true, first_seen_at: '2026-12-22T09:00:00Z' }],
      },
    });
    renderAt('/ads');
    const leads = await screen.findByRole('region', { name: en.adCampaigns.formLeads }, LOADED);
    expect(await within(leads).findByText(person.display_name)).toBeInTheDocument();
    expect(within(leads).getByRole('link', { name: '+905550000077' })).toHaveAttribute('href', 'tel:+905550000077');
    // No inbox to open them in.
    expect(within(leads).queryByRole('link', { name: person.display_name })).not.toBeInTheDocument();
  });
});

describe('a record given by hand', () => {
  const field = (type: 'text' | 'number' | 'boolean' | 'date' | 'list' | 'object') => ({ name: 'x', type });

  it('reads each field as its type', () => {
    expect(valueOf(field('number'), '1.250,5')).toBe(1250.5);
    expect(valueOf(field('number'), 'çok')).toBeUndefined();
    expect(valueOf(field('list'), 'bir\n\n iki ')).toEqual(['bir', 'iki']);
    expect(valueOf(field('object'), 'tıklama: 120\nkanal: instagram')).toEqual({ tıklama: 120, kanal: 'instagram' });
    expect(valueOf(field('object'), 'clicks')).toBeUndefined();
    expect(valueOf(field('text'), '  ')).toBeUndefined();
  });

  it('waits in the module it was given to', async () => {
    const results = only('results');
    const mod = results.modules.find((m) => m.blueprint.id === 'results')!;
    mod.blueprint = { ...mod.blueprint, consumes: ['result'], produces: [] };
    const calls = mockFetch({
      'GET /api/auth/me': { ...me, memberships: [{ ...me.memberships[0], workspace_status: 'active' as const, permissions: [...me.memberships[0].permissions, 'flow.work'] }] },
      'GET /api/workspace/modules': results,
      'GET /api/flow': { kinds: [{ key: 'result', description: '', fields: [{ name: 'metrics', type: 'object', required: true }, { name: 'channel', type: 'text' }] }], nodes: [], edges: [], loose: [] },
      'GET /api/flow/modules/results/records': { module_id: 'results', view: 'inbox', records: [{ id: 'r1', kind: 'result', producer: 'given-results', title: 'Fuar', summary: '', link: null, data: {}, inputs: [], created_by: null, created_at: '2026-12-22T09:00:00Z' }] },
      'POST /api/flow/inbox': { record: {}, created: true, consumers: ['results'] },
    });
    renderAt('/modules/results');
    await userEvent.click(await screen.findByRole('button', { name: 'Give by hand' }, LOADED));
    const form = screen.getByRole('form', { name: 'Give by hand' });
    await userEvent.type(within(form).getByLabelText('Title'), 'Kasım fuarı');
    await userEvent.type(within(form).getByLabelText('Numbers'), 'görüşme: 40');
    await userEvent.click(within(form).getAllByRole('button', { name: 'Give by hand' }).find((b) => b.getAttribute('type') === 'submit')!);
    await waitFor(() => expect(sent(calls, 'POST', '/api/flow/inbox')).toMatchObject({ module_id: 'results', kind: 'result', title: 'Kasım fuarı', data: { metrics: { görüşme: 40 } } }));
    expect(await screen.findByText(/given by hand/)).toBeInTheDocument();
  });
});
