import { useQuery } from '@tanstack/react-query';
import { useTranslation } from 'react-i18next';
import { CalendarClock } from 'lucide-react';
import type { PostFormat } from '@/api/posts';
import * as social from '@/api/social';
import { ClosedNote } from '@/components/ClosedNote';
import { Button } from '@/components/ui';
import { useSettled } from '@/lib/useSettled';
import { timeWords } from './refusals';
import { whenWords } from './words';

/** `iso` as a `datetime-local` value in the browser's own time. */
export function localInput(iso: string): string {
  const at = new Date(iso);
  return new Date(at.getTime() - at.getTimezoneOffset() * 60_000).toISOString().slice(0, 16);
}

/**
 * Whether the account takes a post at `at` (null: now), known before anything is uploaded or sent.
 * While the answer is on its way, or if it does not come, nothing is held back: the server checks
 * again when the post is planned.
 */
export function useTimeCheck({ account, format, at, moveFrom, files }: {
  account: string | undefined; format: PostFormat | null | undefined; at: string | null; moveFrom?: string | null; files?: string[];
}): social.TimeCheck | undefined {
  const asked = { account, format, at, moveFrom, files };
  const settled = useSettled(asked, 250);
  const ready = JSON.stringify(settled) === JSON.stringify(asked);
  const time = at === null ? 0 : Date.parse(at);
  const check = useQuery({
    // Under the accounts, so a planned post asks again.
    queryKey: ['social', 'time', settled],
    queryFn: () => social.timeCheck({
      capability_id: account!, format: format!, move_from: moveFrom ?? undefined,
      material_ids: files?.length ? files : undefined,
      publish_at: new Date(at === null ? Date.now() + 60_000 : time).toISOString(),
    }),
    enabled: ready && !!account && !!format && Number.isFinite(time),
    retry: false, staleTime: 15_000, refetchInterval: 60_000,
  });
  return ready && !check.isError ? check.data : undefined;
}

/** Why a time is not taken, and the next one that is, one press away. */
export function TimeClosed({ check, onPick }: { check: social.TimeCheck | undefined; onPick: (iso: string) => void }) {
  const { t } = useTranslation();
  if (!check || check.open) return null;
  const next = check.next_at;
  return (
    <ClosedNote className="flex-wrap">
      <span className="block first-letter:uppercase">{timeWords(t, check.reason)}</span>
      {next && (
        <Button type="button" size="sm" variant="outline" onClick={() => onPick(next)}>
          <CalendarClock aria-hidden="true" className="h-4 w-4" />
          {whenWords(t, next)}
        </Button>
      )}
    </ClosedNote>
  );
}
