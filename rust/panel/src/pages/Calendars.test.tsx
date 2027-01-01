import { describe, expect, it } from 'vitest';
import { screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import en from '@/i18n/en.json';
import type { ModulesOut } from '@/api/modules';
import { material, materialsAnswers } from '@/test/materials';
import { legacyModules } from '@/test/modules';
import { postsAnswers, postsOut, setViewport } from '@/test/postsPage';
import { mockFetch, renderAt, type FetchRoutes } from '@/test/render';

// Several calendars in one workspace (issue #772): one or all of them shown, a new one added, an
// account in one of them only, and a file kept for one.

const C = en.postsPage.calendars;
const account = (id: string, name: string) => ({
  capability_id: id, name, kind: 'instagram', status: 'verified', paused: false, requires_human_approval: false, latest: null, next: null,
});
const copy = { id: 'social-copy-1a2b3c4d', of: 'social', name: 'Prints', config: { brief: 'b', agent_ids: [], capability_ids: ['a2'] }, revision: 3 };
const two: ModulesOut = { ...legacyModules, copies: [copy] };
const routes = (modules: ModulesOut, extra: FetchRoutes = {}) => postsAnswers(postsOut(), {
  'GET /api/workspace/modules': modules,
  'GET /api/social/accounts': [account('a1', 'figures'), account('a2', 'prints')],
  ...extra,
});

describe('several calendars', () => {
  it('shows one or all of them, in the address', async () => {
    setViewport('desk');
    const user = userEvent.setup();
    const calls = mockFetch(routes(two));
    const { router } = renderAt('/social');
    const group = await screen.findByRole('group', { name: C.label });
    expect(within(group).getAllByRole('button').map((b) => b.textContent)).toEqual([C.all, 'Social media', 'Prints']);
    await user.click(within(group).getByRole('button', { name: 'Prints' }));
    expect(router.state.location.search).toBe(`?calendar=${copy.id}`);
    await waitFor(() => expect(calls.some((c) => c.path === '/api/content/posts' && c.search.includes(`module_id=${copy.id}`))).toBe(true));
    await user.click(within(group).getByRole('button', { name: C.all }));
    expect(router.state.location.search).toBe('');
  });

  it('reads a calendar that is gone as all of them', async () => {
    setViewport('desk');
    const calls = mockFetch(routes(legacyModules));
    renderAt('/social?calendar=social-copy-ffffffff');
    await screen.findByRole('button', { name: C.add });
    expect(screen.queryByRole('group', { name: C.label })).not.toBeInTheDocument();
    await waitFor(() => expect(calls.some((c) => c.path === '/api/content/posts')).toBe(true));
    expect(calls.some((c) => c.search.includes('module_id'))).toBe(false);
  });

  it('adds one with its accounts; an account of another calendar says where it is', async () => {
    setViewport('desk');
    const user = userEvent.setup();
    const added = { ...copy, id: 'social-copy-00000002', name: 'Abroad', config: { ...copy.config, capability_ids: ['a1'] }, revision: 1 };
    const calls = mockFetch(routes(two, { 'POST /api/workspace/modules/social/copies': { ...two, copies: [copy, added] } }));
    const { router } = renderAt('/social');
    await user.click(await screen.findByRole('button', { name: C.add }));
    const dialog = await screen.findByRole('dialog', { name: C.add });
    expect(await within(dialog).findByRole('checkbox', { name: /prints/ })).toBeDisabled();
    expect(within(dialog).getByText('In Prints')).toBeInTheDocument();
    await user.type(within(dialog).getByLabelText(C.name), 'prints');
    expect(within(dialog).getByText(C.taken)).toBeInTheDocument();
    expect(within(dialog).getByRole('button', { name: C.create })).toBeDisabled();
    await user.clear(within(dialog).getByRole('textbox'));
    await user.type(within(dialog).getByRole('textbox'), 'Abroad');
    await user.click(within(dialog).getByRole('checkbox', { name: /figures/ }));
    await user.click(within(dialog).getByRole('button', { name: C.create }));
    await waitFor(() => expect(router.state.location.search).toBe(`?calendar=${added.id}`));
    expect(calls.find((c) => c.method === 'POST')?.body).toEqual({ name: 'Abroad', config: { brief: '', agent_ids: [], capability_ids: ['a1'] } });
  });

  it('changes one at its revision and takes it away after asking', async () => {
    setViewport('desk');
    const user = userEvent.setup();
    const calls = mockFetch(routes(two, { [`DELETE /api/workspace/copies/${copy.id}`]: { ...two, copies: [] }, 'POST /api/workspace/modules/social/copies': two }));
    const { router } = renderAt(`/social?calendar=${copy.id}`);
    const change = C.edit.replace('{{name}}', 'Prints');
    await user.click(await screen.findByRole('button', { name: change }));
    let dialog = await screen.findByRole('dialog', { name: change });
    await user.click(within(dialog).getByRole('button', { name: /^Settings/ }));
    await user.type(within(dialog).getByRole('textbox', { name: 'What must this module achieve?' }), 'Sell');
    await user.click(within(dialog).getByRole('button', { name: C.save }));
    await waitFor(() => expect(calls.find((c) => c.method === 'POST')?.body).toEqual({ copy_id: copy.id, revision: 3, name: 'Prints', config: { ...copy.config, goal: { text: 'Sell', measure: '', target: '' } } }));
    await waitFor(() => expect(screen.queryByRole('dialog')).not.toBeInTheDocument());
    await user.click(screen.getByRole('button', { name: change }));
    dialog = await screen.findByRole('dialog', { name: change });
    await user.click(within(dialog).getByRole('button', { name: C.remove }));
    const ask = await screen.findByRole('dialog', { name: 'Remove Prints?' });
    expect(calls.some((c) => c.method === 'DELETE')).toBe(false);
    await user.click(within(ask).getByRole('button', { name: C.remove }));
    await waitFor(() => expect(router.state.location.search).toBe(''));
    await waitFor(() => expect(screen.queryByRole('group', { name: C.label })).not.toBeInTheDocument());
  });

  it('lists only the accounts of the calendar shown', async () => {
    setViewport('desk');
    mockFetch(routes(two));
    renderAt(`/social?calendar=${copy.id}&accounts=1`);
    const sheet = await screen.findByRole('dialog', { name: en.postsPage.accounts.title });
    expect(await within(sheet).findByRole('heading', { name: 'prints' })).toBeInTheDocument();
    expect(within(sheet).queryByRole('heading', { name: 'figures' })).not.toBeInTheDocument();
  });

  it('keeps a file for one calendar', async () => {
    const user = userEvent.setup();
    const file = material('m1', { title: 'Cup' });
    const calls = mockFetch({
      ...materialsAnswers,
      'GET /api/workspace/modules': two,
      'GET /api/studio/materials/m1': { material: file, used_in: [] },
      'GET /api/studio/materials/m1/intelligence': { material: file, intelligence: null },
      'GET /api/studio/materials/m1/preview': { url: '/x.jpg', expires_at: '2030-01-01T00:00:00Z' },
      'PATCH /api/studio/materials/m1/tags': { ...file, kept_for: copy.id },
    });
    renderAt('/materials?files=1&file=m1');
    await user.click(await screen.findByRole('button', { name: en.materials.editor.workbench.publishing }));
    const choice = await screen.findByRole('radiogroup', { name: C.keep });
    expect(within(choice).getByRole('radio', { name: C.any })).toBeChecked();
    await user.click(within(choice).getByRole('radio', { name: 'Prints' }));
    await waitFor(() => expect(calls.find((c) => c.method === 'PATCH')?.body).toEqual({ expected_revision: file.revision, kept_for: copy.id }));
  });
});
