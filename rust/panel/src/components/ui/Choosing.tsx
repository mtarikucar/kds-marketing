import { ListChecks } from 'lucide-react';
import { useState, type ReactNode } from 'react';
import { useTranslation } from 'react-i18next';
import { Button } from './Button';

export interface Choosing<T> {
  on: boolean;
  /** The choosing was ended: the keyboard goes back to the button it began with. */
  ended: boolean;
  chosen: T[];
  has: (id: string) => boolean;
  toggle: (id: string) => void;
  /** Whether every row that can be chosen is. */
  all: boolean;
  toggleAll: () => void;
  start: () => void;
  stop: () => void;
  /** Leaves only these chosen; with none left the choosing ends. */
  keep: (ids: string[]) => void;
}

/** Choosing several rows of a list. What is chosen is read against the rows, so one that left them drops out. */
export function useChoosing<T extends { id: string }>(rows: T[]): Choosing<T> {
  const [marked, setMarked] = useState<ReadonlySet<string> | null>(null);
  const [ended, setEnded] = useState(false);
  const end = () => { setEnded(true); setMarked(null); };
  const chosen = rows.filter((r) => marked?.has(r.id));
  const all = rows.length > 0 && chosen.length === rows.length;
  return {
    on: marked !== null,
    ended,
    chosen,
    has: (id) => chosen.some((r) => r.id === id),
    toggle: (id) => setMarked((m) => {
      const next = new Set(m);
      if (!next.delete(id)) next.add(id);
      return next;
    }),
    all,
    toggleAll: () => setMarked(new Set(all ? [] : rows.map((r) => r.id))),
    start: () => setMarked(new Set()),
    stop: end,
    keep: (ids) => (ids.length ? setMarked(new Set(ids)) : end()),
  };
}

/** Writes the rows one after another; those that fail do not hold the others back. */
export async function writeEach<T>(rows: T[], write: (row: T) => Promise<unknown>) {
  const failed: { row: T; error: unknown }[] = [];
  for (const row of rows) await write(row).catch((error: unknown) => failed.push({ row, error }));
  return { failed, done: rows.length - failed.length };
}

/** The way in: shown beside a list's heading once there is more than one row to choose. */
export function ChooseButton({ choosing }: { choosing: Choosing<unknown> }) {
  const { t } = useTranslation();
  return <Button autoFocus={choosing.ended} size="sm" variant="ghost" onClick={choosing.start}><ListChecks className="h-4 w-4" aria-hidden="true" />{t('kit.choosing.start')}</Button>;
}

/** Stands in the place of a list's heading while rows are chosen: how many, what to do with them, and the way out. */
export function ChoosingBar({ choosing, busy = false, children }: { choosing: Choosing<unknown>; busy?: boolean; children: ReactNode }) {
  const { t } = useTranslation();
  const count = choosing.chosen.length;
  return (
    <div role="toolbar" aria-label={t('kit.choosing.label')} className="flex min-h-9 flex-wrap items-center gap-2">
      <label className="me-auto flex min-h-9 items-center gap-3 text-sm font-medium">
        <input autoFocus type="checkbox" disabled={busy} ref={(box) => { if (box) box.indeterminate = count > 0 && !choosing.all; }} checked={choosing.all} onChange={choosing.toggleAll} />
        {count ? t('kit.choosing.chosen', { count }) : t('kit.choosing.all')}
      </label>
      {children}
      <Button size="sm" variant="ghost" disabled={busy} onClick={choosing.stop}>{t('common.cancel')}</Button>
    </div>
  );
}
