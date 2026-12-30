import { useAddressChoice } from '@/lib/addressChoice';
import { useMemo } from 'react';
import { useInfiniteQuery } from '@tanstack/react-query';
import type { ColumnDef } from '@tanstack/react-table';
import { useTranslation } from 'react-i18next';
import { ArrowUpRight, FileText, Plus, Settings } from 'lucide-react';
import { Link } from 'react-router-dom';
import { listCampaigns } from '@/api/outreach';
import { CAMPAIGN_STATUSES, type CampaignListItem, type CampaignListOut, type CampaignStatus } from '@/api/types';
import { QueryState } from '@/components/QueryState';
import { Button, DataTable, EmptyState, LoadMore, PageHeader } from '@/components/ui';
import { formatDateTime } from '@/lib/format';
import { selectClass } from './InboxShared';
import { useLeadsKey } from './LeadsShared';
import { CampaignStatusBadge, LockNotice, useOutreachSettings } from './OutreachShared';
import { TourHere, pageShown } from '@/tour/TourProvider';

/** `/outreach`: the campaigns with their status and what holds them (spec §9). */
export function OutreachPage() {
  const { t } = useTranslation();
  const key = useLeadsKey();
  const settings = useOutreachSettings();
  const [status, setStatus] = useAddressChoice<CampaignStatus | ''>('status', ['', ...CAMPAIGN_STATUSES]);
  const campaigns = useInfiniteQuery({
    queryKey: [...key, 'outreach', 'campaigns', status || 'all'],
    queryFn: ({ pageParam }) => listCampaigns({ status: status || undefined, ...pageParam }),
    initialPageParam: null as CampaignListOut['next'],
    getNextPageParam: (page) => page.next,
  });
  // What waits for an approval comes first; the rest keep the server's order.
  const rows = useMemo(() => {
    const waits = (c: CampaignListItem) => Number(c.status === 'awaiting_approval');
    return (campaigns.data?.pages ?? []).flatMap((p) => p.items).sort((a, b) => waits(b) - waits(a));
  }, [campaigns.data]);
  const columns = useMemo<ColumnDef<CampaignListItem, unknown>[]>(
    () => [
      {
        id: 'name',
        header: t('leads.outreach.columns.name'),
        accessorFn: (c) => c.name,
        cell: ({ row }) => (
          <Link to={`/outreach/${encodeURIComponent(row.original.id)}`} className="tap font-medium text-foreground hover:underline">
            {row.original.name}
          </Link>
        ),
      },
      {
        id: 'status',
        header: t('leads.outreach.columns.status'),
        accessorFn: (c) => c.status,
        cell: ({ row }) => (
          <span className="flex flex-wrap items-center gap-1">
            <CampaignStatusBadge status={row.original.status} reach={row.original} />
            {row.original.pause_reason && (
              <span className="text-caption text-muted-foreground">{t(`leads.pauseReasons.${row.original.pause_reason}`)}</span>
            )}
          </span>
        ),
      },
      {
        id: 'steps',
        header: t('leads.outreach.columns.steps'),
        accessorFn: (c) => c.definition.steps.length,
        cell: ({ row }) => <span className="tabular-nums text-muted-foreground">{row.original.definition.steps.length}</span>,
      },
      {
        id: 'launched',
        header: t('leads.outreach.columns.launched'),
        accessorFn: (c) => c.launched_at ?? '',
        cell: ({ row }) => (
          <span className="whitespace-nowrap text-muted-foreground">
            {row.original.launched_at ? formatDateTime(row.original.launched_at) : '—'}
          </span>
        ),
      },
    ],
    [t],
  );
  return (
    <>
      <TourHere tour="outreach" {...pageShown(campaigns)} />
      <PageHeader
        title={t('leads.outreach.title')}
        description={t('leads.outreach.description')}
        actions={
          <div className="flex flex-wrap gap-2">
            <Button data-tour="outreach-templates" asChild variant="outline">
              <Link to="/outreach/templates"><FileText aria-hidden="true" className="h-4 w-4" /><span className="max-sm:sr-only">{t('leads.outreach.templatesLink')}</span></Link>
            </Button>
            <Button asChild variant="outline">
              <Link to="/outreach/settings"><Settings aria-hidden="true" className="h-4 w-4" /><span className="max-sm:sr-only">{t('postsPage.header.settings')}</span></Link>
            </Button>
            <Button data-tour="outreach-new" asChild>
              <Link to="/outreach/new"><Plus aria-hidden="true" className="h-4 w-4" />{t('leads.outreach.newCampaign')}</Link>
            </Button>
          </div>
        }
      />
      <LockNotice settings={settings.data} />
      <section className="min-w-0" aria-label={t('leads.outreach.title')}>
      <div className="flex flex-wrap items-center justify-between gap-3">
      <label className="flex items-center gap-2 text-caption text-muted-foreground">
        {t('leads.outreach.statusFilter')}
        <select className={selectClass} value={status} onChange={(e) => setStatus(e.target.value as CampaignStatus | '')}>
          <option value="">{t('leads.prospects.filters.all')}</option>
          {CAMPAIGN_STATUSES.map((s) => (
            <option key={s} value={s}>
              {t(`leads.campaignStatus.${s}`)}
            </option>
          ))}
        </select>
      </label>
      <Link to="/inbox" className="tap inline-flex items-center gap-1 text-caption font-medium text-primary hover:underline">{t('leads.outreach.repliesLink')}<ArrowUpRight aria-hidden="true" className="h-3.5 w-3.5" /></Link>
      </div>
      <div data-tour="outreach-list" className="mt-4"><QueryState query={campaigns} keepOnError>
        <DataTable
          label={t('nav.outreach')}
          columns={columns}
          data={rows}
          emptyState={status ? (
            <EmptyState title={t('leads.filteredEmpty.title')} description={t('leads.filteredEmpty.body')}
              action={<Button variant="outline" onClick={() => setStatus('')}>{t('leads.filteredEmpty.clear')}</Button>} />
          ) : (
            <EmptyState icon={<img src="/brand/scenes/campaigns.svg" width="120" height="96" alt="" />}
              title={t('leads.outreach.empty')} description={t('leads.outreach.emptyBody')}
              action={<Button asChild><Link to="/outreach/new">{t('leads.outreach.newCampaign')}</Link></Button>} />
          )}
        />
        <LoadMore query={campaigns} shown={rows.length} />
      </QueryState></div>
      </section>
    </>
  );
}
