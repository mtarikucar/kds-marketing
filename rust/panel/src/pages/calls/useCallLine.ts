import { useCallback, useEffect, useRef } from 'react';
import { useMutation, useQuery, useQueryClient, type QueryClient } from '@tanstack/react-query';
import { OWN_PHONE, VOICE_BRIDGE, getCallLine, type LineOut, type LineView } from '@/api/callLine';
import { probeConnector } from '@/api/connectors';
import { useSession } from '@/auth/useSession';
import { can } from '@/lib/roles';

export const LINE_KEY = ['calls', 'line'] as const;

/** Whether a call can be made now and what stands in the way, one answer for every screen. */
export function useCallLine(enabled = true) {
  return useQuery({ queryKey: LINE_KEY, queryFn: getCallLine, enabled });
}

export const keepLine = (client: QueryClient, out: LineOut) => client.setQueryData(LINE_KEY, out);

/** The line a person's call goes through; the agents' voice bridge is not one. */
export function ownLine(out: LineOut | undefined): LineView | undefined {
  return out?.lines.find((l) => l.capability_id === out.line && l.kind !== VOICE_BRIDGE);
}

const connected = (line: LineView) => line.checks.every((c) => c.key !== 'account' || c.state === 'ok');

/** Whether the workspace has no line at all yet: the calls page is then its setup. */
export const needsLine = (out: LineOut): boolean => !out.lines.some(connected);

/** An account's balance is as good as its last look: older than this it is asked again. */
const STALE_MS = 60 * 60 * 1000;

/**
 * Asks the line's provider again how its account stands: on demand, on its own when the last
 * answer is old, and when the person comes back from the provider's page (`watch`).
 */
export function useLineRecheck(line: LineView | undefined) {
  const client = useQueryClient();
  const session = useSession();
  const allowed = can(session.data, 'capabilities.manage');
  const id = line && line.kind !== OWN_PHONE && line.kind !== VOICE_BRIDGE ? line.capability_id : null;
  const recheck = useMutation({
    mutationFn: (capabilityId: string) => probeConnector(capabilityId),
    onSettled: () => client.invalidateQueries({ queryKey: LINE_KEY }),
  });
  const { mutate, isPending } = recheck;
  const run = useCallback(() => {
    if (id && allowed) mutate(id);
  }, [allowed, id, mutate]);
  const asked = useRef<string | null>(null);
  const stale = !line?.checked_at || Date.now() - Date.parse(line.checked_at) > STALE_MS;
  useEffect(() => {
    if (!id || !stale || asked.current === id) return;
    asked.current = id;
    run();
  }, [id, run, stale]);
  const away = useRef(false);
  useEffect(() => {
    const back = () => {
      if (!away.current) return;
      away.current = false;
      run();
    };
    window.addEventListener('focus', back);
    return () => window.removeEventListener('focus', back);
  }, [run]);
  return {
    run,
    pending: isPending,
    allowed: allowed && id !== null,
    /** The person leaves for the provider's page: look again when they are back. */
    watch: () => {
      away.current = true;
    },
  };
}
