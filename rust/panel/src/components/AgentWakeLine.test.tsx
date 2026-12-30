import { describe, expect, it } from 'vitest';
import { render, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { MemoryRouter } from 'react-router-dom';
import type { NeedWake, WakesOut } from '@/api/types';
import { me } from '@/test/fixtures';
import { mockFetch, withStatus } from '@/test/render';
import { everyPhrase, routineIdOf, wakeTime } from '@/lib/wake';
import i18n from '@/i18n/config';
import { AgentWakeLine } from './AgentWakeLine';

// The one sentence a page says about the agent that will take its waiting work, as the owner
// reads it, for each state the server answers.

const KEY = '0190a000-0000-7000-8000-000000000020';
const at = (ms: number) => new Date(Date.now() + ms).toISOString();
const MIN = 60_000;

const wakes = (content: NeedWake): WakesOut => ({
  agents: [],
  needs: { content, materials: { state: 'no_agent' }, social: { state: 'no_agent' }, ads: { state: 'no_agent' }, research: { state: 'no_agent' }, inbox: { state: 'no_agent' } },
});
const schedule = (over: Partial<Extract<NeedWake, { state: 'schedule' }>> = {}): NeedWake => ({
  state: 'schedule', next_expected_at: at(40 * MIN), interval_minutes: 60, has_address: true, failed_at: null, run_now: { api_key_id: KEY, after: null }, ...over,
});

function show(state: NeedWake, waiting = 2, answers: Record<string, unknown> = {}) {
  const calls = mockFetch({ 'GET /api/agents/wakes': wakes(state), ...answers });
  const client = new QueryClient({ defaultOptions: { queries: { retry: false }, mutations: { retry: false } } });
  client.setQueryData(['session'], me);
  const utils = render(
    <QueryClientProvider client={client}>
      <MemoryRouter><AgentWakeLine need="content" waiting={waiting} /></MemoryRouter>
    </QueryClientProvider>,
  );
  return { ...utils, calls, client };
}
const line = () => screen.findByTestId('agent-wake-line');

describe('AgentWakeLine', () => {
  it('says the agent is at work, in seconds then minutes', async () => {
    show({ state: 'working', api_key_id: KEY, last_seen_at: at(-20_000) });
    expect(await line()).toHaveTextContent(/^The agent is at work · last seen 2\d s ago$/);
  });

  it('says how long the agent has been at work in minutes past one', async () => {
    show({ state: 'working', api_key_id: KEY, last_seen_at: at(-90_000) });
    expect(await line()).toHaveTextContent('The agent is at work · last seen 1 min ago');
  });

  it('counts down to the call, then says it is calling', async () => {
    const first = show({ state: 'calling', api_key_id: KEY, due_at: at(40_000), waiting_for: 'settle' });
    expect(await line()).toHaveTextContent(/^The agent will be called in (39|40) s$/);
    first.unmount();
    show({ state: 'calling', api_key_id: KEY, due_at: at(-1000), waiting_for: 'settle' });
    expect(await line()).toHaveTextContent('Calling the agent…');
  });

  it('says when a call held back by the rate limits goes out, and when a failed one is tried again', async () => {
    const due = at(5 * MIN);
    const first = show({ state: 'calling', api_key_id: KEY, due_at: due, waiting_for: 'rate' });
    expect(await line()).toHaveTextContent(`The agent was just called; the next call goes out at ${wakeTime(due)}`);
    first.unmount();
    show({ state: 'calling', api_key_id: KEY, due_at: due, waiting_for: 'retry' });
    expect(await line()).toHaveTextContent(`The agent could not be reached; trying again at ${wakeTime(due)}`);
  });

  it('says the agent was called and takes a minute or two', async () => {
    const called = at(-30_000);
    show({ state: 'called', api_key_id: KEY, at: called });
    expect(await line()).toHaveTextContent(`The agent was called (${wakeTime(called)}); it takes a minute or two to start`);
  });

  it('gives the schedule and "Şimdi çalıştır" when the agent can be woken', async () => {
    const next = at(40 * MIN);
    show(schedule({ next_expected_at: next }));
    const shown = await line();
    expect(shown).toHaveTextContent(`The agent comes every hour; next at ${wakeTime(next)}. To start it now: Run now`);
    expect(within(shown).getByRole('button', { name: 'Run now' })).toBeEnabled();
  });

  it('keeps "Şimdi çalıştır" off until the rate limits allow it, and says from when', async () => {
    const after = at(4 * MIN);
    show(schedule({ run_now: { api_key_id: KEY, after } }));
    const shown = await line();
    expect(within(shown).getByRole('button', { name: 'Run now' })).toBeDisabled();
    expect(shown).toHaveTextContent(`You can run it after ${wakeTime(after)}.`);
  });

  it('says nothing of running now without the permission to', async () => {
    show(schedule({ run_now: null }));
    const shown = await line();
    expect(shown).toHaveTextContent(/^The agent comes every hour; next at [^.]+\.$/);
    expect(within(shown).queryByRole('button')).not.toBeInTheDocument();
  });

  it('points to the agents page when no agent has a wake address', async () => {
    const next = at(2 * 60 * MIN);
    show(schedule({ has_address: false, run_now: null, interval_minutes: 180, next_expected_at: next }));
    const shown = await line();
    expect(shown).toHaveTextContent(`The agent comes every 3 hours; next at ${wakeTime(next)}. To start it at once, add a wake address on the agents page.`);
    expect(within(shown).getByRole('link', { name: 'agents page' })).toHaveAttribute('href', '/agents');
  });

  it('says the last call failed, then the schedule, with "Şimdi çalıştır"', async () => {
    const failed = at(-10 * MIN);
    const next = at(20 * MIN);
    show(schedule({ failed_at: failed, next_expected_at: next }));
    const shown = await line();
    expect(shown).toHaveTextContent(`The last call (${wakeTime(failed)}) did not reach the agent. The agent comes every hour; next at ${wakeTime(next)}. Run now`);
    expect(within(shown).getByRole('button', { name: 'Run now' })).toBeEnabled();
  });

  it('says a late agent is late, and an agent never seen has not come', async () => {
    const expected = at(-15 * MIN);
    const first = show(schedule({ next_expected_at: expected, run_now: null, interval_minutes: 30 }));
    expect(await line()).toHaveTextContent(`The agent comes every 30 minutes; it was expected at ${wakeTime(expected)} and is late.`);
    first.unmount();
    show(schedule({ next_expected_at: null, has_address: false, run_now: null }));
    expect(await line()).toHaveTextContent('The agent has not come yet. To start it at once, add a wake address on the agents page.');
  });

  it('says a refused address must be connected again', async () => {
    show({ state: 'refused', api_key_id: KEY });
    const shown = await line();
    expect(shown).toHaveTextContent('The agent’s wake address was refused; reconnect it on the agents page.');
    expect(within(shown).getByRole('link', { name: 'agents page' })).toHaveAttribute('href', '/agents');
  });

  it('says nothing while nothing waits, or when no agent may take the work', async () => {
    const first = show(schedule(), 0);
    await waitFor(() => expect(first.calls.some((c) => c.path === '/api/agents/wakes')).toBe(true));
    await waitFor(() => expect(first.client.isFetching()).toBe(0));
    expect(screen.queryByTestId('agent-wake-line')).not.toBeInTheDocument();
    first.unmount();
    const second = show({ state: 'no_agent' });
    await waitFor(() => expect(second.client.isFetching()).toBe(0));
    expect(screen.queryByTestId('agent-wake-line')).not.toBeInTheDocument();
  });

  it('"Şimdi çalıştır" wakes the agent and the line follows without a reload', async () => {
    const user = userEvent.setup();
    const { calls } = show(schedule(), 2, {
      [`POST /api/agents/${KEY}/wake/run`]: wakes({ state: 'calling', api_key_id: KEY, due_at: at(0), waiting_for: 'settle' }),
    });
    await user.click(within(await line()).getByRole('button', { name: 'Run now' }));
    await waitFor(() => expect(screen.getByTestId('agent-wake-line')).toHaveTextContent('Calling the agent…'));
    expect(calls.filter((c) => c.method === 'POST' && c.path === `/api/agents/${KEY}/wake/run`)).toHaveLength(1);
    // The answer is the read: the page did not read the states again.
    expect(calls.filter((c) => c.method === 'GET' && c.path === '/api/agents/wakes')).toHaveLength(1);
  });

  it('says from when the agent may be woken again when it was just called', async () => {
    const user = userEvent.setup();
    const retry = at(3 * MIN);
    show(schedule(), 2, {
      [`POST /api/agents/${KEY}/wake/run`]: withStatus(409, { code: 'CONFLICT', message: 'the agent was woken a moment ago', details: { reason: 'rate_limited', retry_at: retry } }),
    });
    await user.click(within(await line()).getByRole('button', { name: 'Run now' }));
    expect(await screen.findByRole('alert')).toHaveTextContent(`The agent was just called; you can try again after ${wakeTime(retry)}.`);
  });
});

describe('wake words', () => {
  it('says how often an agent comes', () => {
    const t = i18n.getFixedT('en');
    expect([60, 30, 180, 1440, 90, 15].map((m) => everyPhrase(t, m))).toEqual(['every hour', 'every 30 minutes', 'every 3 hours', 'once a day', 'every 90 minutes', 'every 15 minutes']);
  });

  it('takes a routine id from the trigger URL claude.ai shows', () => {
    expect(routineIdOf(' https://api.anthropic.com/v1/claude_code/routines/trig_01ABC-x_9/fire ')).toBe('trig_01ABC-x_9');
    expect(routineIdOf('trig_01ABC')).toBe('trig_01ABC');
    expect(routineIdOf(' something ')).toBe('something');
  });
});
