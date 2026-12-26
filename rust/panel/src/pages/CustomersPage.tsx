import { useQuery } from '@tanstack/react-query';
import { useTranslation } from 'react-i18next';
import { useNavigate } from 'react-router-dom';
import { AlertTriangle } from 'lucide-react';
import { getCustomers, type CustomerOut } from '@/api/workspace';
import { useSession } from '@/auth/useSession';
import { useSwitchWorkspace } from '@/auth/useSwitchWorkspace';
import { QueryState } from '@/components/QueryState';
import { WorkspaceStatusBadge } from '@/components/StatusBadges';
import { Badge, PageHeader, Table, TBody, TD, TH, THead, TR, cn } from '@/components/ui';
import { formatWhen } from '@/lib/format';
import { noticeWords } from './results/Reviews';
import { countWords } from './results/words';

const COPY_TR = {
  followers: 'Takipçi', reach: 'Erişim', posts: 'Paylaşım', last: 'Son paylaşım', planned: 'Önümüzdeki 7 gün', orders: 'Sipariş', name: 'İşletme', here: 'Buradasın', week: 'Son 7 gün', more: (n: number) => `${n} uyarı daha`,
};
const COPY_EN: typeof COPY_TR = {
  followers: 'Followers', reach: 'Reach', posts: 'Posts', last: 'Last post', planned: 'Next 7 days', orders: 'Orders', name: 'Business', here: 'You are here', week: 'Last 7 days', more: (n: number) => `${n} more notices`,
};

/** Every business the person runs, side by side by their last week, the ones that need them first. */
export function CustomersPage() {
  const { t, i18n } = useTranslation();
  const copy = i18n.language?.startsWith('en') ? COPY_EN : COPY_TR;
  const navigate = useNavigate();
  const me = useSession().data;
  const customers = useQuery({ queryKey: ['customers', me?.user_id], queryFn: getCustomers, enabled: !!me, refetchInterval: 120_000 });
  const go = useSwitchWorkspace(() => navigate('/'));
  const n = (v: number | null) => (v == null ? '—' : countWords(v, i18n.language));

  const row = (c: CustomerOut) => {
    const w = c.week;
    const said = (w?.notices ?? []).flatMap((x) => noticeWords(x, i18n.language) ?? []);
    const here = c.id === me?.current_workspace;
    return (
      <TR key={c.id}>
        <TD className="min-w-56">
          <span className="flex flex-wrap items-center gap-2">
            <button type="button" disabled={go.isPending} onClick={() => (here ? navigate('/') : go.mutate(c.id))} className="rounded-sm text-start font-medium text-foreground hover:underline focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring">{c.name}</button>
            {here && <Badge size="sm">{copy.here}</Badge>}
            {c.status !== 'active' && <WorkspaceStatusBadge status={c.status} />}
          </span>
          {said.length > 0 && (
            <span className="mt-1 flex gap-1.5 text-xs text-muted-foreground">
              <AlertTriangle aria-hidden="true" className="mt-0.5 h-3.5 w-3.5 shrink-0 text-warning" />
              <span>{said[0]}{said.length > 1 && <span className="block">{copy.more(said.length - 1)}</span>}</span>
            </span>
          )}
        </TD>
        <TD className="whitespace-nowrap text-end tabular-nums">{n(w?.followers ?? null)}{!!w?.gained && <span className={cn('ms-1 text-xs', w.gained > 0 ? 'text-success' : 'text-danger')}>{w.gained > 0 ? '+' : ''}{n(w.gained)}</span>}</TD>
        <TD className="text-end tabular-nums">{n(w?.reach ?? null)}</TD>
        <TD className="text-end tabular-nums">{w ? n(w.posts) : '—'}</TD>
        <TD className="whitespace-nowrap text-muted-foreground">{w?.last_post_at ? formatWhen(w.last_post_at, i18n.language) : '—'}</TD>
        <TD className={cn('text-end tabular-nums', w?.planned === 0 && 'font-medium text-warning')}>{w ? n(w.planned) : '—'}</TD>
        <TD className="text-end tabular-nums">{w ? n(w.orders) : '—'}</TD>
      </TR>
    );
  };
  return (
    <>
      <PageHeader title={t('nav.customers')} />
      <QueryState query={customers}>
        <p className="text-caption text-muted-foreground md:hidden">{t('budget.workbench.scrollHint')}</p>
        <div role="region" aria-label={t('nav.customers')} tabIndex={0} className="w-full min-w-0 overflow-x-auto rounded-lg border border-border bg-surface focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring">
          <Table>
            <THead>
              <TR><TH>{copy.name}</TH><TH className="text-end">{copy.followers}</TH><TH className="text-end">{copy.reach}</TH><TH className="text-end">{copy.posts}</TH><TH>{copy.last}</TH><TH className="text-end">{copy.planned}</TH><TH className="text-end">{copy.orders}</TH></TR>
            </THead>
            <TBody>{(customers.data ?? []).map(row)}</TBody>
          </Table>
        </div>
        <p className="text-xs text-muted-foreground">{copy.week}</p>
      </QueryState>
    </>
  );
}
