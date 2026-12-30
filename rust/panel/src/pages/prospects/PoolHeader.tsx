import { useMemo, type ReactNode } from 'react';
import { useQuery } from '@tanstack/react-query';
import { useTranslation } from 'react-i18next';
import { ArrowUpRight } from 'lucide-react';
import { Link, useLocation } from 'react-router-dom';
import { poolReport } from '@/api/prospects';
import { cn, lineTab } from '@/components/ui';
import { PlaceMark, PlaceSummary, PlaceTrail } from '@/layout/place';
import { useTabTitle } from '@/lib/tabTitle';
import { useLeadsKey } from '../LeadsShared';
import { useTaskCopy } from '../research/copy';
import { usePoolCopy, type PoolCopyKey } from './copy';

/** This month's funnel in one line, from the pool's report; nothing while it cannot be read. */
function Funnel() {
  const copy = usePoolCopy();
  const key = useLeadsKey();
  const [from, to] = useMemo(() => {
    const now = new Date();
    return [
      new Date(now.getFullYear(), now.getMonth(), 1).toISOString(),
      new Date(now.getFullYear(), now.getMonth(), now.getDate() + 1).toISOString(),
    ];
  }, []);
  const report = useQuery({ queryKey: [...key, 'prospects', 'report', from, to], queryFn: () => poolReport(from, to), retry: false });
  if (!report.data) return null;
  const sum = (field: 'created' | 'qualified' | 'promoted' | 'replied' | 'won') =>
    report.data.groups.reduce((total, group) => total + group[field], 0);
  const parts: [number, PoolCopyKey][] = [
    [sum('created'), 'found'],
    [sum('qualified'), 'qualified'],
    [sum('promoted'), 'inContact'],
    [sum('replied'), 'replied'],
    [sum('won'), 'won'],
  ];
  return (
    <p className="hidden h-9 shrink-0 items-center gap-x-1.5 text-caption text-muted-foreground lg:flex" aria-label={copy('funnel')}>
      <span>{copy('thisMonth')}:</span>
      {parts.map(([n, label], i) => (
        <span key={label}>
          <span className="font-semibold tabular-nums text-foreground">{n}</span> {copy(label)}
          {i < parts.length - 1 && <span aria-hidden="true"> ·</span>}
        </span>
      ))}
    </p>
  );
}

/**
 * The prospect pool's header, the same on its two pages: the title, the switch between the
 * prospects and their research tasks, this month's funnel, and the page's own actions.
 */
export function PoolHeader({ actions, className, framed = false }: { actions?: ReactNode; className?: string; framed?: boolean }) {
  const { t } = useTranslation();
  const copy = useTaskCopy();
  const { pathname } = useLocation();
  const onTasks = pathname === '/prospects/tasks';
  useTabTitle(onTasks ? copy('navTasks') : t('leads.prospects.title'));
  return (
    <header data-page-header="" className={cn('min-w-0 shrink-0 bg-surface', framed && '-mx-4 md:-mx-6', className)}>
      <div className="flex min-h-16 flex-wrap items-center gap-x-3 gap-y-2 py-2.5 pl-14 pr-4 md:px-6">
        <PlaceMark />
        <div className="min-w-[8.5rem] flex-1">
          <h1 className="truncate font-display text-lg font-semibold leading-6">{t('leads.prospects.title')}</h1>
          <PlaceSummary />
        </div>
        <PlaceTrail />
        {actions && <div className="flex items-center gap-2">{actions}</div>}
      </div>
      <div className="flex min-w-0 items-end gap-x-5 strip border-b border-border px-4 md:px-6">
        <nav aria-label={copy('navLabel')} className="flex gap-5">
          <Link to="/prospects" aria-current={onTasks ? undefined : 'page'} className={lineTab(!onTasks)}>
            {copy('navProspects')}
          </Link>
          <Link to="/prospects/tasks" aria-current={onTasks ? 'page' : undefined} className={lineTab(onTasks)}>
            {copy('navTasks')}
          </Link>
          {/* What a prospect answered is read here too, with or without the inbox module. */}
          <Link to="/inbox" className={lineTab(false)}>{copy('navMessages')}<ArrowUpRight aria-hidden="true" className="h-3.5 w-3.5" /></Link>
        </nav>
        <span className="flex-1" />
        <Funnel />
      </div>
    </header>
  );
}
