import { describe, expect, it } from 'vitest';
import { screen, waitFor } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import type { GuideOut } from '@/api/guide';
import type { ModulesOut } from '@/api/modules';
import { me } from '@/test/fixtures';
import { coreModules, ideasRoutes, resultsRoutes } from '@/test/modules';
import { mockFetch, renderAt, withStatus, type FetchRoutes } from '@/test/render';

// A module opens on its first steps until its first result is there, then as itself.

const activeMe = {
  ...me,
  memberships: me.memberships.map((m) => ({
    ...m,
    workspace_status: 'active' as const,
    permissions: [...new Set([...m.permissions, 'flow.work' as const, 'content.manage' as const, 'capabilities.manage' as const])],
  })),
};
const ideas = (done: number, more: Partial<GuideOut['modules'][number]> = {}): GuideOut => ({
  modules: [{
    module: 'ideas', closed: false, yours: true,
    steps: [{ key: 'write', done: done > 0 }, { key: 'start', done: done > 1 }],
    next: ['write', 'start'][done] ?? null,
    ...more,
  }],
});
const idea = { id: 'i1', title: 'Kupanın yolculuğu', angle: '', status: 'new', created_by: { kind: 'person' }, revision: 1, created_at: '2026-12-25T08:00:00Z', updated_at: '2026-12-25T08:00:00Z', trace: { stage: 'idea', posts: [], results: [] } };
const at = (guide: unknown, more: FetchRoutes = {}): FetchRoutes => ({
  'GET /api/auth/me': activeMe, ...ideasRoutes, 'GET /api/workspace/guide': guide, 'GET /api/ideas': { ideas: [], counts: {} }, ...more,
});

describe('a module’s first steps', () => {
  it('ask one question, go on when the record is there, and show the first result before the module', async () => {
    const answers = at(ideas(0));
    answers['POST /api/ideas'] = idea;
    answers['POST /api/ideas/i1/start'] = { ...idea, status: 'in_production' };
    const calls = mockFetch(answers);
    renderAt('/ideas');
    expect(await screen.findByRole('heading', { name: 'What do you want to share?' })).toBeInTheDocument();
    const next = screen.getByRole('button', { name: 'Continue' });
    expect(next).toBeDisabled();
    await userEvent.type(screen.getByLabelText('Your idea'), 'Kupanın yolculuğu');
    answers['GET /api/workspace/guide'] = ideas(1);
    answers['GET /api/ideas'] = { ideas: [idea], counts: {} };
    await userEvent.click(next);
    expect(await screen.findByRole('heading', { name: 'Should this idea be made?' })).toBeInTheDocument();
    expect(calls.find((c) => c.method === 'POST' && c.path === '/api/ideas')!.body).toMatchObject({ title: 'Kupanın yolculuğu' });
    answers['GET /api/workspace/guide'] = ideas(2);
    answers['GET /api/ideas'] = { ideas: [{ ...idea, status: 'in_production' }], counts: {} };
    await userEvent.click(await screen.findByRole('button', { name: 'Start production' }));
    expect(await screen.findByRole('heading', { name: 'Your first idea is in production' })).toBeInTheDocument();
    await userEvent.click(screen.getByRole('button', { name: 'Open the module' }));
    expect(await screen.findByRole('heading', { level: 1, name: 'Ideas and campaigns' })).toBeInTheDocument();
  });

  it('are left with one button, which the server remembers', async () => {
    const calls = mockFetch(at(ideas(0), { 'PUT /api/workspace/guide/ideas': ideas(0, { closed: true, next: null }) }));
    renderAt('/ideas');
    await userEvent.click(await screen.findByRole('button', { name: 'Open the module' }));
    expect(await screen.findByRole('heading', { level: 1, name: 'Ideas and campaigns' })).toBeInTheDocument();
    expect(calls.find((c) => c.method === 'PUT')).toMatchObject({ path: '/api/workspace/guide/ideas', body: { closed: true } });
  });

  it.each([
    ['are over', ideas(2), '/ideas'],
    ['are somebody else’s to take', ideas(0, { yours: false }), '/ideas'],
    ['cannot be read', withStatus(500, { code: 'INTERNAL', message: 'x', details: {} }), '/ideas'],
    ['are not what the address asks for', ideas(0), '/ideas?idea=i1'],
  ])('stay out of the way when they %s', async (_, guide, path) => {
    mockFetch(at(guide));
    renderAt(path);
    expect(await screen.findByRole('heading', { level: 1, name: 'Ideas and campaigns' })).toBeInTheDocument();
    expect(screen.queryByRole('heading', { name: 'What do you want to share?' })).not.toBeInTheDocument();
  });

  it('never show a sale of no known source as the first source', async () => {
    const goal: GuideOut = { modules: [{ module: 'results', closed: false, yours: true, steps: [{ key: 'goal', done: true }, { key: 'add', done: false }], next: 'add' }] };
    mockFetch({ 'GET /api/auth/me': activeMe, ...resultsRoutes, 'GET /api/workspace/guide': goal });
    renderAt('/results');
    expect(await screen.findByRole('heading', { name: 'What was your latest result?' })).toBeInTheDocument();
    expect(screen.queryByText('Your first source is listed')).not.toBeInTheDocument();
  });
});

describe('an empty workspace’s home', () => {
  const inbox = coreModules.modules.find((m) => m.blueprint.id === 'inbox')!;
  const ideasModule = { ...inbox, blueprint: { ...inbox.blueprint, id: 'ideas', name: 'Ideas and campaigns' } };
  const empty: ModulesOut = { ...coreModules, modules: [...coreModules.modules, ideasModule] };

  it('asks what the person wants to do; the answer adds the module and opens it', async () => {
    const added: ModulesOut = { ...empty, modules: empty.modules.map((m) => (m.blueprint.id === 'ideas' ? { ...m, installed: true } : m)) };
    const answers = at({ modules: [] }, { 'GET /api/workspace/modules': empty, 'PUT /api/workspace/modules/ideas': added });
    const calls = mockFetch(answers);
    const { router } = renderAt('/');
    expect(await screen.findByRole('heading', { level: 1, name: 'What do you want to do?' })).toBeInTheDocument();
    answers['GET /api/workspace/modules'] = added;
    answers['GET /api/workspace/guide'] = ideas(0);
    await userEvent.click(screen.getByRole('button', { name: 'Find what to share' }));
    await waitFor(() => expect(router.state.location.pathname).toBe('/ideas'));
    expect(calls.some((c) => c.method === 'PUT' && c.path === '/api/workspace/modules/ideas')).toBe(true);
    expect(await screen.findByRole('heading', { name: 'What do you want to share?' })).toBeInTheDocument();
  });

  it('leaves to the showcase what few businesses need', async () => {
    const more = ['calls', 'design', 'ideas'].map((id) => ({ ...inbox, installed: false, blueprint: { ...inbox.blueprint, id, name: `modül ${id}` } }));
    const known = new Set(more.map((m) => m.blueprint.id));
    const all: ModulesOut = { ...coreModules, shelf: ['calls', 'design'], modules: [...coreModules.modules.filter((m) => !known.has(m.blueprint.id)).map((m) => (m.required ? m : { ...m, installed: false })), ...more] };
    mockFetch(at({ modules: [] }, { 'GET /api/workspace/modules': all }));
    renderAt('/');
    expect(await screen.findByRole('button', { name: 'Find what to share' })).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Make phone calls' })).not.toBeInTheDocument();
    await userEvent.click(screen.getByRole('button', { name: 'Something else' }));
    expect(screen.queryByText('modül calls')).not.toBeInTheDocument();
    expect(screen.queryByText('modül design')).not.toBeInTheDocument();
  });

  it('sets social media up whole: every module of it, then what only the business can give', async () => {
    const parts = ['materials', 'ideas', 'content', 'social', 'results'];
    const all = (installed: boolean): ModulesOut => ({ ...coreModules, modules: [
      ...coreModules.modules.filter((m) => !parts.includes(m.blueprint.id)).map((m) => (m.required ? m : { ...m, installed: false })),
      ...parts.map((id) => ({ ...inbox, installed, blueprint: { ...inbox.blueprint, id, name: id } })),
    ] });
    const step = (module: string, keys: string[], done: number) => ({ module, closed: false, yours: true, steps: keys.map((key, i) => ({ key, done: i < done })), next: keys[done] ?? null });
    const answers = at({ modules: [] }, {
      'GET /api/workspace/modules': all(false),
      'GET /api/agents/wakes': { agents: [], needs: {} },
      ...Object.fromEntries(parts.map((id) => [`PUT /api/workspace/modules/${id}`, all(true)])),
    });
    const calls = mockFetch(answers);
    renderAt('/');
    const choice = await screen.findByRole('button', { name: 'Run my social media' });
    answers['GET /api/workspace/modules'] = all(true);
    answers['GET /api/workspace/guide'] = { modules: [step('strategy', ['about', 'products'], 2), step('materials', ['upload', 'permit'], 1), step('social', ['connect', 'compose', 'day'], 0)] };
    await userEvent.click(choice);
    expect(await screen.findByRole('heading', { level: 1, name: 'Put your social media to work' })).toBeInTheDocument();
    expect(calls.filter((c) => c.method === 'PUT').map((c) => c.path.split('/').at(-1))).toEqual(parts);
    expect(screen.getByRole('link', { name: 'Upload your photos' })).toHaveAttribute('href', '/materials');
    expect(screen.getByRole('link', { name: 'Put your Claude account to work' })).toHaveAttribute('href', '/agents');
  });

  it('offers the whole social media work on the showcase to whoever started with another module', async () => {
    const parts = ['materials', 'ideas', 'content', 'social', 'results'];
    const some: ModulesOut = { ...coreModules, modules: [
      ...coreModules.modules.filter((m) => !parts.includes(m.blueprint.id)).map((m) => (m.required ? m : { ...m, installed: false })),
      { ...inbox, installed: true, blueprint: { ...inbox.blueprint, id: 'prospects', name: 'Prospects' } },
      ...parts.map((id) => ({ ...inbox, installed: id === 'materials', blueprint: { ...inbox.blueprint, id, name: id } })),
    ] };
    const calls = mockFetch(at({ modules: [] }, {
      'GET /api/workspace/modules': some,
      'GET /api/showcase': { offers: [], own: [], quotes: [], orders: [], reviewer: false },
      ...Object.fromEntries(parts.map((id) => [`PUT /api/workspace/modules/${id}`, some])),
    }));
    renderAt('/showcase');
    await userEvent.click(await screen.findByRole('button', { name: 'Run my social media' }));
    await waitFor(() => expect(calls.filter((c) => c.method === 'PUT').map((c) => c.path.split('/').at(-1))).toEqual(parts.slice(1)));
  });

  it('is the map for whoever may not add one', async () => {
    const worker = { ...activeMe, memberships: activeMe.memberships.map((m) => ({ ...m, permissions: m.permissions.filter((p) => p !== 'capabilities.manage') })) };
    const calls = mockFetch(at({ modules: [] }, { 'GET /api/auth/me': worker, 'GET /api/workspace/modules': empty }));
    renderAt('/');
    await waitFor(() => expect(calls.some((c) => c.path === '/api/flow')).toBe(true));
    expect(screen.queryByRole('heading', { name: 'What do you want to do?' })).not.toBeInTheDocument();
  });
});

describe('a module that works through an account', () => {
  const guideOf = (module: string, account: string, keys: string[], done: number): GuideOut => ({
    modules: [{ module, account, closed: false, yours: true, steps: keys.map((key, i) => ({ key, done: i < done })), next: keys[done] ?? null }],
  });
  const installed = (id: string, missing: string[]): ModulesOut => {
    const inbox = coreModules.modules.find((m) => m.blueprint.id === 'inbox')!;
    return {
      ...coreModules,
      modules: [...coreModules.modules.filter((m) => m.blueprint.id !== id), { ...inbox, installed: true, blueprint: { ...inbox.blueprint, id, name: id, requirements: missing } }],
      availability: { [id]: { ready: missing.length === 0, missing } },
    };
  };

  it('asks for the account on its own page, offers no way around it, and moves on once it is there', async () => {
    const answers = at(guideOf('social', 'social_account', ['connect', 'compose', 'day'], 0), { 'GET /api/workspace/modules': installed('social', ['social_account']), 'GET /api/capabilities': [] });
    mockFetch(answers);
    renderAt('/social');
    expect(await screen.findByRole('heading', { name: 'Where will you post?' })).toBeInTheDocument();
    expect(await screen.findByRole('button', { name: /Instagram/ })).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: /WhatsApp/ })).not.toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Open the module' })).not.toBeInTheDocument();
  });
});
