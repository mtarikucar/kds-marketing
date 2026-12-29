import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { login, me, switchWorkspace } from './auth';
import { request } from './client';
import { designFilePath } from './designs';
import { setTabWorkspace, tabWorkspace } from './tab';

const answer = (current_workspace: string | null) =>
  new Response(JSON.stringify({ user_id: 'u', email: 'a@b.c', display_name: 'A', current_workspace, memberships: [] }), { status: 200 });
const sent = (call: unknown[] | undefined) => new Headers((call?.[1] as RequestInit).headers).get('X-Jeeta-Workspace');

describe('a tab’s own workspace', () => {
  const fetch = vi.fn();
  beforeEach(() => {
    window.sessionStorage.clear();
    fetch.mockReset();
    vi.stubGlobal('fetch', fetch);
  });
  afterEach(() => {
    vi.unstubAllGlobals();
    window.sessionStorage.clear();
  });

  it('is named on every request once the tab knows it, and changes only by switching here', async () => {
    fetch.mockResolvedValueOnce(answer('w1'));
    await me();
    expect(sent(fetch.mock.calls[0])).toBeNull();
    fetch.mockResolvedValueOnce(new Response('{}', { status: 200 }));
    await request('POST', '/api/knowledge/cards', { body: {} });
    expect(sent(fetch.mock.calls[1])).toBe('w1');
    expect(designFilePath('f')).toBe('/api/design-files/f?tab_workspace=w1');
    fetch.mockResolvedValueOnce(answer('w2'));
    await switchWorkspace('w2');
    expect(tabWorkspace()).toBe('w2');
  });

  it('forgets a workspace the person is no longer in, and goes on in the session’s', async () => {
    setTabWorkspace('gone');
    fetch.mockResolvedValueOnce(answer(null)).mockResolvedValueOnce(answer('w1'));
    expect((await me()).current_workspace).toBe('w1');
    expect(sent(fetch.mock.calls[1])).toBeNull();
    expect(tabWorkspace()).toBe('w1');
  });

  it('takes the workspace of whoever signs in', async () => {
    setTabWorkspace('w1');
    fetch.mockResolvedValueOnce(answer('w9'));
    await login({ email: 'x@y.z', password: 'p' });
    expect(tabWorkspace()).toBe('w9');
  });
});
