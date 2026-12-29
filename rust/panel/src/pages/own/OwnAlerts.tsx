import { useState } from 'react';
import { ArrowRight, BellRing } from 'lucide-react';
import { Link, useLocation } from 'react-router-dom';
import type { OwnAlert } from '@/api/ownCode';
import { Button, cn } from '@/components/ui';
import { isPanelPath, ownPath, useOwnCode } from '@/lib/ownCode';
import { useModules } from '@/lib/modules';
import { fill } from '@/pages/guide/words';
import { useOwnWords } from './words';

const FIRST = 3;

/** What the business's own modules call for, as long as it is so. */
export function OwnAlerts({ alerts, className }: { alerts: OwnAlert[]; className?: string }) {
  const copy = useOwnWords();
  const own = useOwnCode().data?.modules;
  const modules = useModules().data;
  const { pathname, search } = useLocation();
  const [all, setAll] = useState(false);
  if (!alerts.length) return null;
  const to = (a: OwnAlert) => {
    if (isPanelPath(a.open)) return a.open;
    const module = own?.find((m) => m.key === a.module);
    return module?.screens.length ? ownPath(module, modules) : undefined;
  };
  return (
    <section aria-label={copy.alerts} className={cn('flex flex-col', className)}>
      <ul className="divide-y divide-border rounded-lg border border-border bg-surface">{(all ? alerts : alerts.slice(0, FIRST)).map((a) => {
        // One that leads to where it is read is only read.
        const path = to(a) === pathname + search ? undefined : to(a);
        const body = <>
          <BellRing className="h-4 w-4 shrink-0 text-warning" aria-hidden="true" />
          <span className="min-w-0 flex-1 [overflow-wrap:anywhere]"><span className="block text-sm font-medium">{a.title}</span>{a.detail && <span className="block text-xs text-muted-foreground">{a.detail}</span>}</span>
          {path && <ArrowRight className="h-4 w-4 shrink-0 text-muted-foreground" aria-hidden="true" />}
        </>;
        const row = 'flex items-center gap-3 px-4 py-2.5';
        return <li key={`${a.module}.${a.watch}.${a.key}`}>{path ? <Link to={path} className={cn(row, 'hover:bg-surface-muted')}>{body}</Link> : <div className={row}>{body}</div>}</li>;
      })}</ul>
      {!all && alerts.length > FIRST && <Button variant="ghost" size="sm" className="self-start" onClick={() => setAll(true)}>{fill(copy.more, { n: alerts.length })}</Button>}
    </section>
  );
}
