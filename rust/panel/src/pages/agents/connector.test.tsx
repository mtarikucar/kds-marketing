import { afterAll, describe, expect, it, vi } from 'vitest';
import { screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { me, USER_ID } from '@/test/fixtures';
import { DAY, at, connection, key, wake, wakesOf } from '@/test/agents';
import { mockFetch, renderAt } from '@/test/render';
import { AGENT_COPY } from './copy';

// A Claude connector on the Agents page: a row of its own beside the API-key agents, saying what
// it is, who approved it and when, its address, and the revoke that cuts it off.

vi.useFakeTimers({ toFake: ['Date'] });
vi.setSystemTime(new Date('2026-11-20T12:00:00Z'));
afterAll(() => {
  vi.useRealTimers();
});

const c = AGENT_COPY.tr;
const fill = (template: string, vars: Record<string, string>) => template.replace(/\{(\w+)\}/g, (_, k: string) => vars[k] ?? '');

const connector = key({
  name: 'Claude',
  prefix: 'oauth',
  scopes: ['workspace.read', 'inbox.work'],
  created_at: at(-2 * DAY),
  oauth: {
    grant_id: 'grant-1',
    client_id: 'https://claude.ai/oauth/claude-code-client-metadata',
    client_host: 'claude.ai',
    client_verified: true,
    client_name: 'Claude',
    resource: 'https://panel.test/mcp',
    approved_by: USER_ID,
    approved_by_name: 'Ada Sahip',
    approved_at: at(-2 * DAY),
  },
});
const plain = key({ name: 'CI', scopes: ['workspace.read'] });

describe('a Claude connector on the agents page', () => {
  it('stands as its own agent with what it is, who approved it, and its revoke', async () => {
    const user = userEvent.setup();
    const calls = mockFetch({
      'GET /api/auth/me': me,
      'GET /api/agents': [connection(connector, { client_name: 'claude-ai', last_seen_at: at(-60_000) })],
      'GET /api/api-keys': [connector, plain],
      'GET /api/agents/wakes': wakesOf(wake(connector), wake(plain)),
      'GET /api/work/pending': { strategy: 'missing', items: [], agent: { last_seen_at: null, interval_minutes: 60, overdue: false } },
      [`DELETE /api/api-keys/${connector.id}`]: null,
    });
    renderAt('/agents');
    const row = await screen.findByRole('article', { name: 'Claude' });
    const badge = fill(c.connectorBadge, { client: 'Claude', host: 'claude.ai' });
    expect(within(row).getByText(badge)).toBeInTheDocument();
    // It is reached by its own client: no wake address to set, nothing to run now.
    expect(within(row).queryByRole('button', { name: c.wakeNone })).not.toBeInTheDocument();
    // The key-based agent beside it has none of that.
    expect(within(await screen.findByRole('article', { name: 'CI' })).queryByText(/bağlayıcısı/)).not.toBeInTheDocument();

    await user.click(within(row).getByRole('button', { name: fill(c.open, { name: 'Claude' }) }));
    expect(within(row).getByText(c.connectorTitle)).toBeInTheDocument();
    expect(within(row).getByText(/^Ada Sahip .* onayladı\.$/)).toBeInTheDocument();
    expect(within(row).getByText(fill(c.connectorAddress, { url: 'https://panel.test/mcp' }))).toBeInTheDocument();
    expect(within(row).queryByText(/oauth…/)).not.toBeInTheDocument();

    await user.click(within(row).getByRole('button', { name: c.revoke }));
    const dialog = await screen.findByRole('dialog');
    expect(within(dialog).getByText(fill(c.connectorRevokeBody, { name: 'Claude' }))).toBeInTheDocument();
    await user.click(within(dialog).getByRole('button', { name: c.revoke }));
    await waitFor(() => expect(calls.some((call) => call.method === 'DELETE' && call.path === `/api/api-keys/${connector.id}`)).toBe(true));
  });
});
