import { describe, expect, it } from 'vitest';
import { screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import en from '@/i18n/en.json';
import { mockFetch, renderAt, withStatus } from '@/test/render';
import { inboxMe } from '@/test/inbox';
import { postsAnswers, postsOut, setViewport } from '@/test/postsPage';

function open(extra: Record<string, unknown> = {}) {
  setViewport('desk');
  const calls = mockFetch(postsAnswers(postsOut(), { 'GET /api/auth/me': inboxMe, ...extra }));
  return { calls, ...renderAt('/budget') };
}

describe('going to a page or a person by name', () => {
  it('opens with Ctrl K, narrows as letters are typed and goes with Enter', async () => {
    const user = userEvent.setup();
    const { router } = open();
    await screen.findByRole('button', { name: new RegExp(en.jump.title) });
    await user.keyboard('{Control>}k{/Control}');
    const field = await screen.findByRole('combobox', { name: en.jump.title });
    expect(field).toHaveFocus();
    await user.type(field, 'conn');
    await waitFor(() => expect(screen.getAllByRole('option')).toHaveLength(1));
    expect(screen.getByRole('option')).toHaveAttribute('aria-selected', 'true');
    await user.keyboard('{Enter}');
    await waitFor(() => expect(router.state.location.pathname).toBe('/capabilities'));
    expect(screen.queryByRole('combobox', { name: en.jump.title })).not.toBeInTheDocument();
  });

  it('finds people by name once the typing rests, and opens the one chosen with the arrows', async () => {
    const user = userEvent.setup();
    const person = (id: string, display_name: string) => ({ id, display_name, company: 'Sample Cafe' });
    const { calls, router } = open({ 'GET /api/inbox/people?q=ada&limit=6': [person('p1', 'Ada One'), person('p2', 'Ada Two')] });
    await user.click(await screen.findByRole('button', { name: new RegExp(en.jump.title) }));
    await user.type(await screen.findByRole('combobox', { name: en.jump.title }), 'ada');
    const people = await screen.findByRole('group', { name: en.jump.people });
    expect(within(people).getAllByRole('option')).toHaveLength(2);
    expect(calls.filter((c) => c.path.startsWith('/api/inbox/people'))).toHaveLength(1);
    await user.keyboard('{ArrowDown}{Enter}');
    await waitFor(() => expect(router.state.location.pathname + router.state.location.search).toBe('/inbox?person=p2'));
  });

  it('Enter never opens a person found for other letters than those typed', async () => {
    const user = userEvent.setup();
    const { router } = open({
      'GET /api/inbox/people?q=ada&limit=6': [{ id: 'p1', display_name: 'Ada One', company: '' }],
      'GET /api/inbox/people?q=adam&limit=6': [{ id: 'p3', display_name: 'Adam Three', company: '' }],
    });
    await user.click(await screen.findByRole('button', { name: new RegExp(en.jump.title) }));
    const field = await screen.findByRole('combobox', { name: en.jump.title });
    await user.type(field, 'ada');
    await screen.findByRole('option', { name: 'Ada One' });
    await user.type(field, 'm{Enter}');
    expect(router.state.location.pathname).toBe('/budget');
    await screen.findByRole('option', { name: 'Adam Three' });
    await user.keyboard('{Enter}');
    await waitFor(() => expect(router.state.location.search).toBe('?person=p3'));
  });

  it('reaches the pages the menu does not list', async () => {
    const user = userEvent.setup();
    const { router } = open();
    await user.click(await screen.findByRole('button', { name: new RegExp(en.jump.title) }));
    await user.type(await screen.findByRole('combobox', { name: en.jump.title }), 'distribution');
    await user.click(await screen.findByRole('option', { name: /Distribution/ }));
    await waitFor(() => expect(router.state.location.pathname).toBe('/team/distribution'));
  });

  it('says that people could not be searched, not that nobody has the name', async () => {
    const user = userEvent.setup();
    open({ 'GET /api/inbox/people?q=zzz&limit=6': withStatus(500, { code: 'internal', message: 'x' }) });
    await user.click(await screen.findByRole('button', { name: new RegExp(en.jump.title) }));
    await user.type(await screen.findByRole('combobox', { name: en.jump.title }), 'zzz');
    expect(await screen.findByText(en.jump.failed, undefined, { timeout: 5000 })).toBeInTheDocument();
    expect(screen.queryByText(en.jump.none)).not.toBeInTheDocument();
  });
});
