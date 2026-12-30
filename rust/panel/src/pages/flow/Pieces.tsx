import { useState } from 'react';
import { ArrowUpRight } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { Link } from 'react-router-dom';
import type { FlowPiece } from '@/api/flow';
import { ErrorCallout } from '@/components/ErrorCallout';
import { cn, Spinner } from '@/components/ui';
import { formatRelative } from '@/lib/format';
import { useFlowCopy } from './copy';

/** How many pieces stand on the screen before the rest is asked for. */
const FEW = 3;

/** Where a module stands on the way of a piece: behind it, where it is now, or not reached. */
export type Reach = 'passed' | 'here' | 'ahead';
export const reachOf = (p: FlowPiece, id: string): Reach => (p.module_id === id ? 'here' : p.used_by.includes(id) || p.steps.some(s => s.module_id === id) ? 'passed' : 'ahead');
/** Whether `p` went along the line from `from` to `to` with one of its `kinds`. */
export const wentAlong = (p: FlowPiece, from: string, to: string, kinds: string[]) => reachOf(p, to) !== 'ahead' && p.steps.some(s => s.module_id === from && kinds.includes(s.kind));

/** What passes through a line of work now; one picked shows its way on the modules. */
export function Pieces({ pieces, picked, error, nameOf, onPick }: { /** None while they are read. */ pieces: FlowPiece[] | undefined; picked: FlowPiece | null; error: unknown; nameOf: (id: string) => string; onPick: (id: string | null) => void }) {
  const copy = useFlowCopy();
  const [all, setAll] = useState(false);
  // The one picked is on the screen, wherever it stands in the list.
  const first = (pieces ?? []).slice(0, FEW);
  const shown = all && pieces ? pieces : !picked || first.includes(picked) ? first : [picked, ...first.slice(0, FEW - 1)];
  return <section aria-label={copy('pieces')} className="flex flex-col gap-2 p-3 md:p-6 md:pt-2">
    <h2 className="text-sm font-medium">{copy('pieces')}</h2>
    <ErrorCallout error={error} />
    {!pieces ? !error && <div className="flex min-h-16 items-center justify-center"><Spinner className="h-5 w-5" /></div> : pieces.length === 0 ? <p className="text-sm text-muted-foreground">{copy('noPieces')}</p>
      : <ul className="grid gap-2 md:grid-cols-3">{shown.map(p => {
        const on = p === picked, open = on && p.link;
        // Who it waits for, all of them; when it waits for nobody, where it goes from here.
        const waits = p.next.filter(n => n.waits), next = (waits.length ? waits : p.next.slice(0, 1)).map(n => nameOf(n.module_id)).join(', ');
        return <li key={p.id} className="relative min-w-0">
          <button type="button" aria-pressed={on} onClick={() => onPick(on ? null : p.id)} className={cn('flex w-full flex-col gap-1 rounded-lg border bg-surface px-3 py-2.5 text-left hover:border-primary focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring', on ? 'border-primary ring-1 ring-primary' : 'border-border')}>
            <span className={cn('w-full truncate text-sm font-medium', open && 'pr-9')}>{p.title}</span>
            <span className="flex w-full items-baseline justify-between gap-3 text-xs"><span className="min-w-0 truncate text-muted-foreground">{nameOf(p.module_id)}, {formatRelative(p.since)}</span>
              {next && <span className={cn('min-w-0 truncate', waits.length ? 'font-medium text-warning' : 'text-muted-foreground')}>{copy(waits.length ? 'waitsFor' : 'nextIs', next)}</span>}</span>
          </button>
          {open && <Link to={open} aria-label={copy('openPiece', p.title)} title={copy('openPiece', p.title)} className="absolute right-1 top-1 inline-flex h-8 w-8 items-center justify-center rounded-md text-primary hover:bg-surface-muted focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"><ArrowUpRight className="h-4 w-4" aria-hidden="true" /></Link>}
        </li>;
      })}</ul>}
    {!all && pieces && pieces.length > shown.length && <button type="button" onClick={() => setAll(true)} className="min-h-10 self-start text-sm text-primary hover:underline md:min-h-8">{copy('moreWork', pieces.length - shown.length)}</button>}
  </section>;
}
