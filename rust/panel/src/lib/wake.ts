import { useEffect, useState } from 'react';
import { useQuery, useQueryClient, type QueryClient } from '@tanstack/react-query';
import type { TFunction } from 'i18next';
import { getWakes } from '@/api/agents';
import type { NeedKey, NeedWake, WakesOut } from '@/api/types';
import { useSession } from '@/auth/useSession';
import { formatWhen } from './format';

// Waking an agent when a person gives it work (`jt_app::usecases::wake`): the one read every
// page shares, and the words its sentences are made of.

/** Every wake read's query key starts with this. */
export const WAKES_KEY = ['agent-wakes'] as const;

/** The mutations of this module mark themselves so their own success does not read again. */
export const WAKE_META = { wake: true } as const;

/** Whether something moves soon: an agent at work, a call on its way or just made. */
export function wakesBusy(data: WakesOut | undefined): boolean {
  if (!data) return false;
  return Object.values(data.needs).some((n) => n.state === 'calling' || n.state === 'called' || n.state === 'working')
    || data.agents.some((a) => a.pending);
}

/**
 * `GET /api/agents/wakes`, shared by every page that says what an agent will do: read every ten
 * seconds while a call is on its way, was just made or an agent is at work, else every minute.
 * A person's action that gives an agent work records a wake on the server in the same
 * transaction, so any successful mutation reads it again at once.
 */
export function useAgentWakes() {
  const session = useSession();
  const workspace = session.data?.current_workspace;
  const client = useQueryClient();
  useEffect(() => client.getMutationCache().subscribe((event) => {
    if (event.type !== 'updated' || event.action.type !== 'success') return;
    if ((event.mutation.options.meta as { wake?: boolean } | undefined)?.wake) return;
    void client.invalidateQueries({ queryKey: WAKES_KEY });
  }), [client]);
  return useQuery({
    queryKey: [...WAKES_KEY, workspace ?? undefined],
    queryFn: getWakes,
    enabled: !!workspace,
    refetchInterval: (query) => (wakesBusy(query.state.data) ? 10_000 : 60_000),
  });
}

/** Puts a mutation's answer (the wake states after it) in the cache: the lines change at once. */
export function putWakes(client: QueryClient, workspace: string | null | undefined, out: WakesOut) {
  client.setQueryData([...WAKES_KEY, workspace ?? undefined], out);
}

/** What `need`'s waiting work can expect; `undefined` until known (or when the read failed). */
export function useNeedWake(need: NeedKey): NeedWake | undefined {
  return useAgentWakes().data?.needs[need];
}

const RANK: Record<NeedWake['state'], number> = { working: 0, calling: 1, called: 2, schedule: 3, refused: 4, no_agent: 5 };

/**
 * Of the needs whose work waits (`counts`), the one whose state promises the most (an agent at
 * work, then a call on its way, a call made, a schedule, a refused address, no agent), with how
 * much of it waits; `null` when nothing waits or the states are not known.
 */
export function pickNeed(data: WakesOut | undefined, counts: Partial<Record<NeedKey, number>>): { need: NeedKey; waiting: number; state: NeedWake } | null {
  if (!data) return null;
  let best: { need: NeedKey; waiting: number; state: NeedWake } | null = null;
  for (const [need, waiting] of Object.entries(counts) as [NeedKey, number][]) {
    const state = data.needs[need];
    if (!state || !(waiting > 0)) continue;
    if (!best || RANK[state.state] < RANK[best.state.state]) best = { need, waiting, state };
  }
  return best;
}

/** The current time, read again every `ms` milliseconds (none: never). */
export function useNow(ms: number | null): number {
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    if (!ms) return;
    setNow(Date.now());
    const id = window.setInterval(() => setNow(Date.now()), ms);
    return () => window.clearInterval(id);
  }, [ms]);
  return now;
}

/**
 * How often an agent checks in, in words that sit mid-sentence: "every hour", "every 30 minutes",
 * "every 3 hours", "once a day".
 */
export function everyPhrase(t: TFunction, minutes: number): string {
  if (!(minutes > 0)) return t('wake.every.own');
  if (minutes === 60) return t('wake.every.hour');
  if (minutes === 1440) return t('wake.every.day');
  if (minutes > 60 && minutes % 60 === 0) return t('wake.every.hours', { n: minutes / 60 });
  return t('wake.every.minutes', { n: minutes });
}

/** `text` with its first letter in capitals ("every hour" → "Every hour"). */
export function capitalise(text: string): string {
  return text.charAt(0).toUpperCase() + text.slice(1);
}

/** A moment as the lines say it: the time today, else the day and time (`formatWhen`). */
export function wakeTime(iso: string): string {
  return formatWhen(iso);
}

/**
 * A Claude routine's id from what a person pasted: the bare `trig_…` id, or the trigger's URL
 * (`…/routines/trig_01ABC/fire`) claude.ai shows beside its token. Anything else as typed.
 */
export function routineIdOf(input: string): string {
  const typed = input.trim();
  return /trig_[A-Za-z0-9_-]+/.exec(typed)?.[0] ?? typed;
}
