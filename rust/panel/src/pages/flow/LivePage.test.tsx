import { describe, expect, it } from 'vitest';
import { screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import type { FlowLive, GraphOut } from '@/api/flow';
import { me } from '@/test/fixtures';
import { legacyModules } from '@/test/modules';
import { mockFetch, renderAt, withStatus } from '@/test/render';

const node = (id: string, name: string) => ({ id, name, description: '', builtin: true, installed: true, required: false, consumes: [], produces: [], agents: 0, ready: true, work: 0, inputs: [] });
const graph: GraphOut = { kinds: [], nodes: [node('ideas', 'Ideas'), node('content', 'Studio')], edges: [], loose: [] };
const at = '2026-12-30T09:00:00Z';
const live: FlowLive = {
  at,
  topics: [
    { topic: 'idea', writers: [{ module_id: 'ideas', written: 4 }], listeners: [{ module_id: 'content', waiting: 2 }], last_at: '2026-12-30T08:59:00Z', last_hour: 3, last_days: 4, waiting: 2 },
    { topic: 'post', writers: [], listeners: [], last_at: null, last_hour: 0, last_days: 0, waiting: 0 },
  ],
  events: [
    { at: '2026-12-30T08:59:30Z', happened: 'used', topic: 'idea', record_id: 'r1', title: 'Winter mugs', link: '/ideas?open=1', module_id: 'content', from: 'ideas', note: '' },
    { at: '2026-12-30T08:59:00Z', happened: 'written', topic: 'idea', record_id: 'r1', title: 'Winter mugs', link: 'https://example.test/x', module_id: 'ideas', from: null, note: '' },
  ],
  agents: [{ agent: 'agent-1', name: 'Hourly writer', module_id: 'ideas', calls: 12, last_at: '2026-12-30T08:58:00Z' }],
  jobs: [{ id: 'j1', source: 'production', service: null, title: 'Cut a video', state: 'accepted', progress: 40, note: '', asker: null, provider: 'content', asked_at: at, updated_at: at, expires_at: null, can_cancel: true }],
};
const answers = (l: unknown) => ({ 'GET /api/auth/me': me, 'GET /api/workspace/modules': legacyModules, 'GET /api/flow': graph, 'GET /api/flow/live': l });

describe('the live screen', () => {
  it('shows what passes, on which topic, and who is at work', async () => {
    mockFetch(answers(live));
    renderAt('/live');
    const stream = await screen.findByRole('list', { name: 'Happening now' });
    const [taken, wrote] = within(stream).getAllByRole('listitem');
    await waitFor(() => expect(taken).toHaveTextContent(/Idea \/ campaign.*taken by.*Studio.*Winter mugs/));
    expect(wrote).toHaveTextContent(/Ideas.*wrote.*Idea \/ campaign/);
    // A link out of the panel is not followed from here.
    expect(within(taken!).getByRole('link', { name: 'Winter mugs' })).toHaveAttribute('href', '/ideas?open=1');
    expect(within(wrote!).queryByRole('link')).not.toBeInTheDocument();
    const topics = screen.getByRole('list', { name: 'Topics' });
    expect(within(topics).getAllByRole('button')[0]).toHaveTextContent(/3 this hour.*2 waiting/);
    expect(within(screen.getByRole('list', { name: 'At work' })).getByText('Hourly writer')).toBeInTheDocument();
    expect(screen.getByText('Cut a video')).toBeInTheDocument();
  });

  it('follows one topic or one module, and lets go of it', async () => {
    const calls = mockFetch(answers(live));
    renderAt('/live');
    const asked = () => calls.filter(c => c.path === '/api/flow/live').map(c => new URLSearchParams(c.search));
    await userEvent.click(within(await screen.findByRole('list', { name: 'Topics' })).getAllByRole('button')[0]!);
    await waitFor(() => expect(asked().some(q => q.get('topic') === 'idea')).toBe(true));
    await userEvent.click(within(screen.getByRole('list', { name: 'Happening now' })).getAllByRole('button', { name: 'Studio' })[0]!);
    await waitFor(() => expect(asked().some(q => q.get('topic') === 'idea' && q.get('module_id') === 'content')).toBe(true));
    await userEvent.click(screen.getByRole('button', { name: 'Stop following Idea / campaign' }));
    await waitFor(() => expect(screen.queryByRole('button', { name: 'Stop following Idea / campaign' })).not.toBeInTheDocument());
    expect(screen.getByRole('button', { name: 'Stop following Studio' })).toBeInTheDocument();
  });

  it('says so when nothing passed, and when it cannot be read', async () => {
    mockFetch(answers({ ...live, events: [], agents: [], jobs: [] }));
    const first = renderAt('/live');
    expect(await screen.findByText('Nothing was written in the last 7 days')).toBeInTheDocument();
    expect(screen.getByText('Nobody worked in the last hour')).toBeInTheDocument();
    first.unmount();
    mockFetch(answers(withStatus(500, { code: 'INTERNAL', message: 'x', details: {} })));
    renderAt('/live');
    expect(await screen.findByRole('button', { name: /try again|retry/i })).toBeInTheDocument();
  });
});
