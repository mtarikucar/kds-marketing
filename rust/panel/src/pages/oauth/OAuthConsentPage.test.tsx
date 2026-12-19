import { afterEach, describe, expect, it, vi } from 'vitest';
import { screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import type { ConsentView } from '@/api/types';
import { browser } from '@/lib/browser';
import { me, WS_ID } from '@/test/fixtures';
import tr from '@/i18n/tr.json';
import { setUnauthorizedHandler } from '@/api/client';
import { mockFetch, renderAt, withStatus } from '@/test/render';
import { CONSENT_COPY } from './copy';

// The consent page of the MCP endpoint's OAuth server: who asks (by its verified host), which
// workspace, what it may do as sentences, approve or refuse, and every way it ends.

const c = CONSENT_COPY.tr;
const p = CONSENT_COPY.PERMISSION_TR;
const HANDLE = 'h_123';
const PATH = `/api/oauth/requests/${HANDLE}`;
const OTHER_WS = '0190a000-0000-7000-8000-0000000000ff';

const view = (over: Partial<ConsentView> = {}): ConsentView => ({
  client: { id: 'https://claude.ai/oauth/claude-code-client-metadata', name: 'Claude', host: 'claude.ai', verified: true },
  redirect_host: 'claude.ai',
  resource: 'https://panel.test/mcp',
  locked_slug: null,
  requested: null,
  workspaces: [
    { id: WS_ID, name: 'Alfa Atölye', slug: 'alfa-atolye', role_key: 'owner', permissions: ['workspace.read', 'ledger.read', 'inbox.work'] },
    { id: OTHER_WS, name: 'Beta Ltd', slug: 'beta-ltd', role_key: 'manager', permissions: ['workspace.read', 'content.work'] },
  ],
  consent_token: 'consent-1',
  expires_at: '2026-12-04T12:10:00Z',
  ...over,
});

const fill = (template: string, vars: Record<string, string>) => template.replace(/\{(\w+)\}/g, (_, k: string) => vars[k] ?? '');

afterEach(() => {
  vi.restoreAllMocks();
});

describe('the OAuth consent page', () => {
  it('says who asks by its verified host and grants what the person chose in the workspace chosen', async () => {
    const user = userEvent.setup();
    const assign = vi.spyOn(browser, 'assign').mockImplementation(() => {});
    const calls = mockFetch({
      'GET /api/auth/me': me,
      [`GET ${PATH}`]: view(),
      [`POST ${PATH}/decision`]: { redirect_to: 'https://claude.ai/api/mcp/auth_callback?code=jt_oac_x&state=s&iss=https%3A%2F%2Fpanel.test' },
    });
    renderAt(`/oauth/consent?request=${HANDLE}`);

    expect(await screen.findByRole('heading', { level: 1, name: fill(c.title, { client: 'Claude' }) })).toBeInTheDocument();
    const identity = screen.getByRole('region', { name: c.verifiedHost });
    expect(within(identity).getByText('claude.ai')).toBeInTheDocument();
    expect(within(identity).getByText('https://claude.ai/oauth/claude-code-client-metadata')).toBeInTheDocument();
    // Every permission as a sentence, all chosen at first; none of the raw ids.
    for (const perm of ['workspace.read', 'ledger.read', 'inbox.work'] as const) {
      expect(screen.getByRole('checkbox', { name: p[perm] })).toBeChecked();
    }
    expect(screen.queryByText('inbox.work')).not.toBeInTheDocument();

    // Another workspace offers its own permissions.
    await user.click(screen.getByRole('radio', { name: /Beta Ltd/ }));
    expect(screen.getByRole('checkbox', { name: p['content.work'] })).toBeChecked();
    expect(screen.queryByRole('checkbox', { name: p['inbox.work'] })).not.toBeInTheDocument();
    await user.click(screen.getByRole('radio', { name: /Alfa Atölye/ }));
    await user.click(screen.getByRole('checkbox', { name: p['ledger.read'] }));

    await user.click(screen.getByRole('button', { name: c.approve }));
    await waitFor(() => expect(assign).toHaveBeenCalledWith(expect.stringContaining('code=jt_oac_x')));
    const post = calls.find((call) => call.method === 'POST');
    expect(post?.path).toBe(`${PATH}/decision`);
    expect(post?.headers.get('X-Requested-With')).toBe('jeeta-panel');
    expect(post?.body).toEqual({ approve: true, workspace_id: WS_ID, permissions: ['workspace.read', 'inbox.work'], consent_token: 'consent-1' });
    // The request was read once: every read hands out a new consent token.
    expect(calls.filter((call) => call.method === 'GET' && call.path === PATH)).toHaveLength(1);
  });

  it('shows any client by the host that verified it, whatever name it claims', async () => {
    mockFetch({
      'GET /api/auth/me': me,
      [`GET ${PATH}`]: view({
        client: { id: 'https://chatgpt.com/oauth/codex/client.json', name: 'Codex', host: 'chatgpt.com', verified: true },
        redirect_host: '127.0.0.1',
      }),
    });
    const first = renderAt(`/oauth/consent?request=${HANDLE}`);
    expect(await screen.findByRole('heading', { level: 1, name: fill(c.title, { client: 'Codex' }) })).toBeInTheDocument();
    expect(within(screen.getByRole('region', { name: c.verifiedHost })).getByText('chatgpt.com')).toBeInTheDocument();
    first.unmount();

    // A document calling itself Claude on a host of its own shows that host, not Claude's.
    mockFetch({
      'GET /api/auth/me': me,
      [`GET ${PATH}`]: view({
        client: { id: 'https://evil.example/claude.json', name: 'Claude', host: 'evil.example', verified: true },
        redirect_host: 'evil.example',
      }),
    });
    renderAt(`/oauth/consent?request=${HANDLE}`);
    expect(await screen.findByRole('heading', { level: 1, name: fill(c.title, { client: 'Claude' }) })).toBeInTheDocument();
    const identity = screen.getByRole('region', { name: c.verifiedHost });
    expect(within(identity).getByText('evil.example')).toBeInTheDocument();
    expect(within(identity).queryByText('claude.ai')).not.toBeInTheDocument();
  });

  it('shows a client that registered itself as unverified, by the host it goes back to', async () => {
    mockFetch({
      'GET /api/auth/me': me,
      [`GET ${PATH}`]: view({
        client: { id: 'jt_dcr_abc', name: 'Claude', host: 'ide.example', verified: false },
        redirect_host: 'ide.example',
      }),
    });
    renderAt(`/oauth/consent?request=${HANDLE}`);
    expect(await screen.findByRole('heading', { level: 1, name: fill(c.title, { client: 'Claude' }) })).toBeInTheDocument();
    expect(screen.queryByRole('region', { name: c.verifiedHost })).not.toBeInTheDocument();
    const identity = screen.getByRole('region', { name: c.unverifiedClient });
    expect(within(identity).getByTestId('client-host')).toHaveTextContent('ide.example');
    expect(within(identity).getByText(fill(c.unverifiedHelp, { host: 'ide.example' }))).toBeInTheDocument();
    expect(within(identity).getByText('jt_dcr_abc')).toBeInTheDocument();
  });

  it('refuses with the consent token and follows the answer back to the client', async () => {
    const user = userEvent.setup();
    const assign = vi.spyOn(browser, 'assign').mockImplementation(() => {});
    const calls = mockFetch({
      'GET /api/auth/me': me,
      [`GET ${PATH}`]: view(),
      [`POST ${PATH}/decision`]: { redirect_to: 'https://claude.ai/api/mcp/auth_callback?error=access_denied' },
    });
    renderAt(`/oauth/consent?request=${HANDLE}`);
    await user.click(await screen.findByRole('button', { name: c.refuse }));
    await waitFor(() => expect(assign).toHaveBeenCalledWith(expect.stringContaining('error=access_denied')));
    expect(calls.find((call) => call.method === 'POST')?.body).toEqual({ approve: false, consent_token: 'consent-1' });
  });

  it('cannot approve without a permission', async () => {
    const user = userEvent.setup();
    mockFetch({
      'GET /api/auth/me': me,
      [`GET ${PATH}`]: view({ workspaces: [{ id: WS_ID, name: 'Alfa Atölye', slug: 'alfa-atolye', role_key: 'owner', permissions: ['workspace.read'] }] }),
    });
    renderAt(`/oauth/consent?request=${HANDLE}`);
    await user.click(await screen.findByRole('checkbox', { name: p['workspace.read'] }));
    expect(screen.getByRole('button', { name: c.approve })).toBeDisabled();
    expect(screen.getByText(c.noneChosen)).toBeInTheDocument();
  });

  it('shows a locked workspace, or that the person cannot connect it', async () => {
    mockFetch({
      'GET /api/auth/me': me,
      [`GET ${PATH}`]: view({ locked_slug: 'alfa-atolye', workspaces: [view().workspaces[0]] }),
    });
    const { unmount } = renderAt(`/oauth/consent?request=${HANDLE}`);
    expect(await screen.findByText(fill(c.workspaceLocked, { name: 'Alfa Atölye' }))).toBeInTheDocument();
    expect(screen.queryByRole('radio')).not.toBeInTheDocument();
    unmount();

    mockFetch({ 'GET /api/auth/me': me, [`GET ${PATH}`]: view({ locked_slug: 'gamma', workspaces: [] }) });
    renderAt(`/oauth/consent?request=${HANDLE}`);
    expect(await screen.findByText(c.notMember)).toBeInTheDocument();
    expect(screen.getByRole('button', { name: c.approve })).toBeDisabled();
    expect(screen.getByRole('button', { name: c.refuse })).toBeEnabled();
  });

  it('sends a signed-out person to sign in and back here', async () => {
    mockFetch({
      'GET /api/auth/me': withStatus(401, { code: 'UNAUTHENTICATED', message: 'not signed in', details: {} }),
      [`GET ${PATH}`]: withStatus(401, { code: 'UNAUTHENTICATED', message: 'not signed in', details: {} }),
    });
    const { router } = renderAt(`/oauth/consent?request=${HANDLE}`);
    await waitFor(() => expect(router.state.location.pathname).toBe('/login'));
  });

  it('brings a signed-out visitor back to the same request once signed in, and loads it', async () => {
    const user = userEvent.setup();
    const unauthorized = { code: 'UNAUTHENTICATED', message: 'not signed in', details: {} };
    mockFetch({ 'GET /api/auth/me': withStatus(401, unauthorized), [`GET ${PATH}`]: withStatus(401, unauthorized) });
    const { router } = renderAt(`/oauth/consent?request=${HANDLE}`);
    // As `main.tsx` routes a 401: to the sign-in page, remembering where the browser was.
    setUnauthorizedHandler((target) => {
      const { pathname, search } = router.state.location;
      if (pathname === target) return;
      void router.navigate(target, { replace: true, state: { from: `${pathname}${search}` } });
    });
    await router.navigate(`/oauth/consent?request=${HANDLE}`);
    await waitFor(() => expect(router.state.location.pathname).toBe('/login'));

    const calls = mockFetch({ 'POST /api/auth/login': me, 'GET /api/auth/me': me, [`GET ${PATH}`]: view() });
    await user.type(await screen.findByLabelText(tr.fields.email, { exact: false }), 'owner@alpha.example');
    await user.type(screen.getByLabelText(tr.fields.password, { exact: false, selector: 'input' }), 'correct horse battery');
    await user.click(screen.getByRole('button', { name: tr.login.submit }));
    expect(await screen.findByRole('heading', { level: 1, name: fill(c.title, { client: 'Claude' }) })).toBeInTheDocument();
    expect(router.state.location.pathname).toBe('/oauth/consent');
    expect(router.state.location.search).toBe(`?request=${HANDLE}`);
    expect(calls.filter((call) => call.method === 'GET' && call.path === PATH)).toHaveLength(1);
    expect(screen.getByText(c.startedHere)).toBeInTheDocument();
  });

  it('says when the request is gone, another person’s, or missing', async () => {
    mockFetch({ 'GET /api/auth/me': me, [`GET ${PATH}`]: withStatus(404, { code: 'NOT_FOUND', message: 'no such authorization request', details: {} }) });
    const first = renderAt(`/oauth/consent?request=${HANDLE}`);
    expect(await screen.findByText(c.gone)).toBeInTheDocument();
    first.unmount();

    mockFetch({ 'GET /api/auth/me': me, [`GET ${PATH}`]: withStatus(403, { code: 'FORBIDDEN', message: 'another person', details: {} }) });
    const second = renderAt(`/oauth/consent?request=${HANDLE}`);
    expect(await screen.findByText(c.taken)).toBeInTheDocument();
    second.unmount();

    mockFetch({ 'GET /api/auth/me': me });
    renderAt('/oauth/consent');
    expect(await screen.findByText(c.missing)).toBeInTheDocument();
  });

  it('keeps both languages to the same words', () => {
    expect(Object.keys(CONSENT_COPY.en).sort()).toEqual(Object.keys(CONSENT_COPY.tr).sort());
    expect(Object.keys(CONSENT_COPY.PERMISSION_EN).sort()).toEqual(Object.keys(CONSENT_COPY.PERMISSION_TR).sort());
    for (const table of [CONSENT_COPY.tr, CONSENT_COPY.en, CONSENT_COPY.PERMISSION_TR, CONSENT_COPY.PERMISSION_EN]) {
      for (const text of Object.values(table)) expect(text.trim()).not.toBe('');
    }
    // Turkish speaks to the person as "sen".
    expect(c.returnTo).toMatch(/döneceksin/);
  });
});
