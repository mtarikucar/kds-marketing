import { useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react';
import { keepPreviousData, useQuery } from '@tanstack/react-query';
import { useTranslation } from 'react-i18next';
import { Link, useNavigate, useParams, useSearchParams } from 'react-router-dom';
import { BookText, ChevronLeft, ChevronRight, ListChecks, Plus } from 'lucide-react';
import { getPlaybook, listProspects } from '@/api/prospects';
import {
  SCORE_BUCKETS,
  type ProspectListQuery,
  type ProspectRow,
  type ProspectSort,
  type ProspectStatus,
  type ScoreBucket,
} from '@/api/types';
import { useSession } from '@/auth/useSession';
import { QueryState } from '@/components/QueryState';
import {
  Button,
  cn,
  Dialog,
  DialogContent,
  DialogDescription,
  DialogHeader,
  DialogTitle,
  EmptyState,
  IconButton,
  toast,
} from '@/components/ui';
import { can } from '@/lib/roles';
import {
  BulkOutcomes,
  DncDialog,
  RejectDialog,
  useLeadsKey,
  type BulkOutcome,
  type DecisionTarget,
} from './LeadsShared';
import { ProspectPane } from './ProspectDetail';
import { usePoolCopy, type PoolCopyKey } from './prospects/copy';
import { PoolFilters, type PoolField, type SortChoice } from './prospects/PoolFilters';
import { PoolHeader } from './prospects/PoolHeader';
import { PoolRow } from './prospects/PoolRow';
import { ProspectFormDialog } from './prospects/ProspectFormDialog';
import { filterChoices, keyWords, shortDate } from './prospects/purpose';
import { usePoolPurposes, usePoolSegments } from './prospects/segments';
import { CLASSES, cleared, conditionsOf, narrowed, NO_VALUE, readView, writeView, type ClassKey, type PoolView, type Recent } from './prospects/view';
import { useTaskCopy } from './research/copy';
import { useAllTasks, useSegmentNames } from './research/data';
import { taskName } from './research/words';
import { TourHere, pageShown } from '@/tour/TourProvider';

export { promoteOutcomeText } from './prospects/words';
export { segmentOptions, type SegmentOption } from './prospects/segments';

/** Prospects per page. */
export const PROSPECTS_PAGE = 50;

/** The score bands, the best first: the order a person works through them. */
const BUCKETS_BEST_FIRST: readonly ScoreBucket[] = [...SCORE_BUCKETS].reverse();

/** The statuses, in the order a prospect moves through them. */
const STATUSES: readonly ProspectStatus[] = ['new', 'qualified', 'promoted', 'rejected', 'do_not_contact'];

/** Whether a prospect may still be rejected from the list. */
const open = (p: ProspectRow) => p.status === 'new' || p.status === 'qualified';

/** The agents' playbook as served (`prospects.playbook`), read when its dialog opens. */
function PlaybookDialog({ onClose }: { onClose: () => void }) {
  const { t } = useTranslation();
  const key = useLeadsKey();
  const playbook = useQuery({ queryKey: [...key, 'prospects', 'playbook'], queryFn: getPlaybook });
  return (
    <Dialog open onOpenChange={(o) => !o && onClose()}>
      <DialogContent className="max-w-2xl">
        <DialogHeader>
          <DialogTitle>{t('leads.prospects.playbook')}</DialogTitle>
          <DialogDescription>
            {playbook.data
              ? t('leads.prospects.playbookFacts', {
                  version: playbook.data.version,
                  recorded: playbook.data.workspace.caps.recorded_today,
                  cap: playbook.data.workspace.caps.daily_prospects,
                })
              : ' '}
          </DialogDescription>
        </DialogHeader>
        <QueryState query={playbook}>
          {playbook.data && (
            <pre className="max-h-[60vh] overflow-auto whitespace-pre-wrap rounded-md bg-surface-muted p-3 font-sans text-sm">{playbook.data.text}</pre>
          )}
        </QueryState>
      </DialogContent>
    </Dialog>
  );
}

/**
 * `/prospects` and `/prospects/:prospectId`: the pool as one working surface (spec
 * 2026-11-10-prospects-pool-redesign-design.md). The list on the left, ordered, filtered and paged as its address says, with
 * bulk reject and do-not-contact, across the page until a prospect is chosen; the
 * chosen one then opens on the right. On a narrow screen it replaces the list.
 */
export function ProspectsPage() {
  const { t } = useTranslation();
  const copy = usePoolCopy();
  const key = useLeadsKey();
  const { prospectId } = useParams();
  const [params, setParams] = useSearchParams();
  const view = useMemo(() => readView(params), [params]);
  const [selecting, setSelecting] = useState(false);
  const [selected, setSelected] = useState<ReadonlySet<string>>(new Set());
  const [rejecting, setRejecting] = useState<DecisionTarget[] | null>(null);
  const [blocking, setBlocking] = useState<DecisionTarget[] | null>(null);
  const [outcomes, setOutcomes] = useState<BulkOutcome[] | null>(null);
  const [playbook, setPlaybook] = useState(false);
  const [adding, setAdding] = useState(false);
  const session = useSession();
  const navigate = useNavigate();
  const canAdd = can(session.data, 'prospects.work');

  const filtered = conditionsOf(view);
  const offset = (view.page - 1) * PROSPECTS_PAGE;
  const query: ProspectListQuery = {
    ...filtered,
    sort: view.sort.by,
    order: view.sort.descending ? 'desc' : 'asc',
    limit: PROSPECTS_PAGE,
    offset,
  };
  const list = useQuery({
    queryKey: [...key, 'prospects', 'list', query],
    queryFn: () => listProspects(query),
    placeholderData: keepPreviousData,
  });
  // How full each class is, every filter counted under the others: one small read per filter set.
  const counted = useQuery({
    queryKey: [...key, 'prospects', 'counts', filtered],
    queryFn: () => listProspects({ ...filtered, limit: 1, counts: true }),
    placeholderData: keepPreviousData,
    retry: false,
  });
  const counts = counted.data?.counts;
  const tasks = useAllTasks();
  const taskCopy = useTaskCopy();
  const segmentNames = useSegmentNames();
  const rows = useMemo(() => list.data?.items ?? [], [list.data]);
  // The classes are this workspace's own segments and ICP entries, never a fixed list.
  const held = (values: readonly string[]) => values.filter((v) => v !== NO_VALUE);
  const segments = usePoolSegments([...rows.map((r) => r.segment_key), ...held(view.among.segment)]);
  const purposes = usePoolPurposes([...rows.map((r) => r.icp_key), ...held(view.among.purpose)]);
  const purposeName = (icpKey: string) => purposes.find((x) => x.key === icpKey)?.name ?? keyWords(icpKey);
  const segmentName = (segmentKey: string) => segments.find((s) => s.key === segmentKey)?.name ?? segmentKey;
  // Its audience, or its purpose when it has none or when purposes are what the list goes by.
  const byPurpose = view.sort.by === 'icp_key' || view.among.purpose.length > 0;
  const groupOf = (r: ProspectRow) => {
    const purpose = r.icp_key ? purposeName(r.icp_key) : undefined;
    const audience = r.segment_key ? segmentName(r.segment_key) : undefined;
    return byPurpose ? (purpose ?? audience) : (audience ?? purpose);
  };

  // On a phone the list and the prospect share the page's one scroll: a prospect opens at its top,
  // and going back returns to where the list was left.
  const listScroll = useRef(0);
  const listBox = useRef<HTMLUListElement>(null);
  const showing = !!prospectId;
  useLayoutEffect(() => {
    document.documentElement.scrollTop = showing ? 0 : listScroll.current;
  }, [showing]);
  const toListTop = () => {
    document.documentElement.scrollTop = 0;
    if (listBox.current) listBox.current.scrollTop = 0;
  };

  // Another list: from its first page unless `next` says which, with nothing picked.
  const show = (next: Partial<PoolView>) => {
    setParams(writeView({ ...view, page: 1, ...next }), { replace: true });
    setSelected(new Set());
  };
  const choose = (key: ClassKey, values: string[]) => show({ among: { ...view.among, [key]: values } });
  // A page past the end (prospects left the list since the address was made): the last there is.
  const total = counted.isPlaceholderData ? undefined : counts?.total;
  const lastPage = total === undefined ? undefined : Math.max(1, Math.ceil(total / PROSPECTS_PAGE));
  useEffect(() => {
    if (lastPage !== undefined && view.page > lastPage) setParams(writeView({ ...view, page: lastPage }), { replace: true });
  }, [lastPage, view, setParams]);

  const toggle = (id: string) =>
    setSelected((s) => {
      const next = new Set(s);
      if (next.has(id)) next.delete(id);
      else next.add(id);
      return next;
    });
  const chosen = rows.filter((r) => selected.has(r.id));
  const targets = (from: ProspectRow[]): DecisionTarget[] =>
    from.map((r) => ({ id: r.id, business_name: r.business_name, revision: r.revision }));
  const stopSelecting = () => {
    setSelecting(false);
    setSelected(new Set());
  };
  const finished = (out: BulkOutcome[]) => {
    setRejecting(null);
    setBlocking(null);
    stopSelecting();
    if (out.length > 1) setOutcomes(out);
    else if (out[0]) toast.success(out[0].text);
  };

  const allOnPage = rows.length > 0 && rows.every((r) => selected.has(r.id));
  const blockable = chosen.filter((r) => r.status !== 'promoted' && r.status !== 'do_not_contact');

  // Each field's values: the workspace's own first, then whatever the pool holds.
  const allTasks = (tasks.data?.pages ?? []).flatMap((p) => p.items.map((x) => x.task));
  const countedTasks = new Set((counts?.research_task_id ?? []).map((c) => c.key));
  const taskLabel = (id: string) => {
    const task = allTasks.find((x) => x.id === id);
    if (task) return `${taskName(taskCopy, task, segmentNames)} · ${shortDate(task.created_at)}`;
    return view.among.task.includes(id) ? t('leads.prospects.filters.thisTask') : copy('olderTask');
  };
  const orders = (by: ProspectSort, up: PoolCopyKey, down: PoolCopyKey, downFirst = false): SortChoice[] => {
    const both = [
      { sort: { by, descending: false }, label: copy(up) },
      { sort: { by, descending: true }, label: copy(down) },
    ];
    return downFirst ? both.reverse() : both;
  };
  const field = (
    key: ClassKey,
    name: PoolCopyKey,
    sorts: SortChoice[],
    known: readonly string[],
    label: (value: string) => string,
    without: PoolCopyKey = 'notGiven',
  ): PoolField => ({
    key,
    name: copy(name),
    sorts,
    choices: filterChoices(known, counts?.[CLASSES[key]], view.among[key], (v) => (v === NO_VALUE ? copy(without) : label(v))),
    values: view.among[key],
    onChange: (values) => choose(key, values),
  });
  const itself = (value: string) => value;
  const fields: PoolField[] = [
    field('bucket', 'fltScore', orders('score', 'worstFirst', 'bestFirst', true), BUCKETS_BEST_FIRST, itself, 'noScore'),
    field('status', 'fltStatus', orders('status', 'stageUp', 'stageDown'), STATUSES, (s) => t(`leads.status.${s as ProspectStatus}`)),
    field('segment', 'fltSegment', orders('segment_key', 'aToZ', 'zToA'), segments.map((x) => x.key), segmentName),
    field('purpose', 'fltPurpose', orders('icp_key', 'aToZ', 'zToA'), purposes.map((x) => x.key), purposeName),
    field('city', 'fltCity', orders('city', 'aToZ', 'zToA'), [], itself),
    field('sector', 'fltSector', orders('sector', 'aToZ', 'zToA'), [], itself),
    field('task', 'fltTask', [], allTasks.filter((x) => x.status === 'open' || countedTasks.has(x.id)).map((x) => x.id), taskLabel, 'noTask'),
    {
      key: 'recent',
      name: copy('fltCreated'),
      sorts: orders('created', 'oldestFirst', 'newestFirst', true),
      choices: [
        { value: 'today', label: copy('today'), count: null },
        { value: 'week', label: copy('last7'), count: null },
        { value: 'month', label: copy('last30'), count: null },
      ],
      values: view.recent ? [view.recent] : [],
      single: true,
      onChange: ([recent]) => show({ recent: (recent ?? '') as Recent | '' }),
    },
    { key: 'name', name: copy('fltBusiness'), sorts: orders('name', 'aToZ', 'zToA'), choices: [], values: [], onChange: () => undefined },
  ];
  const turnTo = (page: number) => {
    show({ page });
    toListTop();
  };

  return (
    <div className="flex min-w-0 flex-col lg:h-dvh lg:min-h-[36rem]">
      <TourHere tour="prospects" {...pageShown(list)} />
      {prospectId && <h1 className="sr-only lg:hidden">{t('leads.prospects.title')}</h1>}
      <PoolHeader
        className={cn(prospectId && 'hidden lg:block')}
        actions={
          <>
            <Button variant="outline" onClick={() => setPlaybook(true)}>
              <BookText className="h-4 w-4" aria-hidden="true" />
              <span className="max-md:sr-only">{t('leads.prospects.playbook')}</span>
            </Button>
            {canAdd && (
              <Button data-tour="prospects-add" onClick={() => setAdding(true)}>
                <Plus className="h-4 w-4" aria-hidden="true" />
                <span className="max-md:sr-only">{copy('addProspect')}</span>
              </Button>
            )}
          </>
        }
      />

      <PoolFilters
        className={cn(prospectId && 'hidden lg:flex')}
        search={view.name}
        onSearch={(name) => show({ name })}
        fields={fields}
        sort={view.sort}
        onSort={(sort) => show({ sort })}
        total={counts?.total ?? null}
        onClear={() => show({ ...cleared(view), name: view.name })}
      />

      <div className={cn('grid min-h-0 min-w-0 flex-1 grid-cols-1', prospectId && 'lg:grid-cols-[23rem_minmax(0,1fr)]')}>
        <section data-tour="prospects-list"
          aria-label={copy('listLabel')}
          className={cn('flex min-h-0 min-w-0 flex-col border-border', prospectId && 'hidden lg:flex lg:border-e')}
        >
          <div
            {...(selecting ? { role: 'toolbar', 'aria-label': t('leads.bulk.label') } : {})}
            className={cn('flex min-h-12 flex-wrap items-center gap-2 px-4 py-1.5 text-sm', !prospectId && 'md:px-6', selecting && 'bg-primary/10')}
          >
            {selecting ? (
              <>
                <label className="me-auto flex min-h-9 max-sm:-order-1 items-center gap-3">
                  <input
                    type="checkbox"
                    className="h-4 w-4"
                    aria-label={t('leads.prospects.selectPage')}
                    disabled={rows.length === 0}
                    checked={allOnPage}
                    onChange={() => setSelected(allOnPage ? new Set() : new Set(rows.map((r) => r.id)))}
                  />
                  <span className="font-medium">{chosen.length ? t('leads.bulk.selected', { n: chosen.length }) : t('leads.prospects.selectPage')}</span>
                </label>
                <Button size="sm" variant="outline" disabled={!chosen.some(open)} onClick={() => setRejecting(targets(chosen.filter(open)))}>
                  {t('leads.bulk.reject')}
                </Button>
                <Button size="sm" variant="outline" className="text-danger" disabled={blockable.length === 0} onClick={() => setBlocking(targets(blockable))}>
                  {t('leads.bulk.dnc')}
                </Button>
                <Button size="sm" variant="ghost" className="max-sm:-order-1" onClick={stopSelecting}>
                  {copy('cancel')}
                </Button>
                <span aria-hidden="true" className="-order-1 h-0 basis-full sm:hidden" />
              </>
            ) : (
              <>
                <h2 className="me-auto font-medium" aria-live="polite">{counts ? copy('total', { n: counts.total }) : copy('listLabel')}</h2>
                {rows.length > 0 && (
                  <Button size="sm" variant="ghost" onClick={() => setSelecting(true)}>
                    <ListChecks className="h-4 w-4" aria-hidden="true" />
                    {copy('select')}
                  </Button>
                )}
              </>
            )}
          </div>
          {outcomes && (
            <div className="border-b border-border p-3">
              <BulkOutcomes outcomes={outcomes} onDismiss={() => setOutcomes(null)} />
            </div>
          )}
          <QueryState query={list}>
            {rows.length === 0 ? (
              <div className="p-4">
                {narrowed(view) ? (
                  <EmptyState
                    title={t('leads.filteredEmpty.title')}
                    description={t('leads.filteredEmpty.body')}
                    action={
                      <Button variant="outline" onClick={() => show(cleared(view))}>
                        {t('leads.filteredEmpty.clear')}
                      </Button>
                    }
                  />
                ) : (
                  <EmptyState
                    icon={<img src="/brand/scenes/prospects.svg" width="120" height="96" alt="" />}
                    title={t('leads.prospects.empty')}
                    description={t('leads.prospects.emptyBody')}
                    action={
                      <div className="flex flex-wrap justify-center gap-2">
                        <Button asChild variant="outline">
                          <Link to="/prospects/tasks">{t('leads.prospects.tasksLink')}</Link>
                        </Button>
                        {canAdd && <Button onClick={() => setAdding(true)}>{copy('addProspect')}</Button>}
                      </div>
                    }
                  />
                )}
              </div>
            ) : (
              <ul
                ref={listBox}
                className={cn('flex min-h-0 flex-1 flex-col gap-1.5 overflow-y-auto px-3 pb-3', !prospectId && 'md:px-6')}
                aria-label={copy('listLabel')}
                onClickCapture={() => {
                  listScroll.current = document.documentElement.scrollTop;
                }}
              >
                {rows.map((row) => (
                  <PoolRow
                    key={row.id}
                    row={row}
                    group={groupOf(row)}
                    current={row.id === prospectId}
                    wide={!prospectId}
                    selecting={selecting}
                    checked={selected.has(row.id)}
                    onToggle={() => toggle(row.id)}
                  />
                ))}
              </ul>
            )}
            {(view.page > 1 || list.data?.next_offset !== undefined) && (
              <nav aria-label={copy('pages')} className={cn('flex items-center justify-between gap-2 border-t border-border bg-surface px-4 py-1.5', !prospectId && 'md:px-6')}>
                <span className="text-xs tabular-nums text-muted-foreground">
                  {rows.length > 0 && copy(counts ? 'rangeOf' : 'range', { from: offset + 1, to: offset + rows.length, n: counts?.total ?? 0 })}
                </span>
                <span className="flex items-center gap-1">
                  <IconButton variant="outline" aria-label={t('leads.prospects.previous')} disabled={view.page === 1} onClick={() => turnTo(view.page - 1)}>
                    <ChevronLeft className="h-4 w-4" />
                  </IconButton>
                  <IconButton variant="outline" aria-label={t('leads.prospects.next')} disabled={list.data?.next_offset === undefined} onClick={() => turnTo(view.page + 1)}>
                    <ChevronRight className="h-4 w-4" />
                  </IconButton>
                </span>
              </nav>
            )}
          </QueryState>
        </section>

        {prospectId && (
          <section className="flex min-h-0 min-w-0 flex-col">
            <ProspectPane prospectId={prospectId} />
          </section>
        )}
      </div>

      {playbook && <PlaybookDialog onClose={() => setPlaybook(false)} />}
      {adding && (
        <ProspectFormDialog
          segments={segments}
          onClose={() => setAdding(false)}
          onSaved={(saved) => navigate({ pathname: `/prospects/${encodeURIComponent(saved.id)}`, search: params.toString() })}
        />
      )}
      {rejecting && rejecting.length > 0 && (
        <RejectDialog key={rejecting.map((x) => x.id).join()} targets={rejecting} onClose={() => setRejecting(null)} onDone={finished} />
      )}
      {blocking && blocking.length > 0 && (
        <DncDialog key={blocking.map((x) => x.id).join()} targets={blocking} onClose={() => setBlocking(null)} onDone={finished} />
      )}
    </div>
  );
}
