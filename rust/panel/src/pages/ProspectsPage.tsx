import { useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react';
import { keepPreviousData, useQuery } from '@tanstack/react-query';
import { useTranslation } from 'react-i18next';
import { Link, useNavigate, useParams, useSearchParams } from 'react-router-dom';
import { BookText, ChevronLeft, ChevronRight, ListChecks, Plus } from 'lucide-react';
import { getPlaybook, listProspects } from '@/api/prospects';
import {
  SCORE_BUCKETS,
  type NextPage,
  type ProspectListQuery,
  type ProspectRow,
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
import { usePoolCopy } from './prospects/copy';
import { PoolFilters, type Facet } from './prospects/PoolFilters';
import { PoolHeader } from './prospects/PoolHeader';
import { PoolColumns, PoolRow } from './prospects/PoolRow';
import { ProspectFormDialog } from './prospects/ProspectFormDialog';
import { countOf, filterChoices, keyWords, shortDate } from './prospects/purpose';
import { usePoolPurposes, usePoolSegments } from './prospects/segments';
import { useTaskCopy } from './research/copy';
import { useAllTasks, useSegmentNames } from './research/data';
import { taskName } from './research/words';
import { TourHere, pageShown } from '@/tour/TourProvider';

export { promoteOutcomeText } from './prospects/words';
export { segmentOptions, type SegmentOption } from './prospects/segments';

/** Prospects per page; the server pages by `(created_at, id)`, newest first. */
export const PROSPECTS_PAGE = 50;

interface Filters {
  status: ProspectStatus | '';
  bucket: ScoreBucket | '';
  city: string;
  segment: string;
  /** The purpose: an ICP entry key. */
  purpose: string;
  task: string;
  /** Part of the business name. */
  name: string;
}

const NO_FILTERS: Filters = { status: '', bucket: '', city: '', segment: '', purpose: '', task: '', name: '' };

/** The score bands, the best first: the order a person works through them. */
const BUCKETS_BEST_FIRST: readonly ScoreBucket[] = [...SCORE_BUCKETS].reverse();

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
 * 2026-11-10-prospects-pool-redesign-design.md). The list on the left, filtered and paged, with
 * bulk reject and do-not-contact, in columns across the page until a prospect is chosen; the
 * chosen one then opens on the right. On a narrow screen it replaces the list.
 */
export function ProspectsPage() {
  const { t } = useTranslation();
  const copy = usePoolCopy();
  const key = useLeadsKey();
  const { prospectId } = useParams();
  const [params] = useSearchParams();
  const linkedTask = params.get('task') ?? '';
  const [filters, setFilters] = useState<Filters>(() => ({ ...NO_FILTERS, task: linkedTask }));
  // The cursors of the pages before this one: empty on the first page.
  const [cursors, setCursors] = useState<NextPage[]>([]);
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

  const page = cursors.at(-1);
  const filtered: ProspectListQuery = {
    status: filters.status || undefined,
    bucket: filters.bucket || undefined,
    city: filters.city.trim() || undefined,
    segment_key: filters.segment.trim() || undefined,
    icp_key: filters.purpose || undefined,
    research_task_id: filters.task || undefined,
    q: filters.name || undefined,
  };
  const query: ProspectListQuery = {
    ...filtered,
    limit: PROSPECTS_PAGE,
    before_at: page?.before_at,
    before_id: page?.before_id,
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
  const segments = usePoolSegments(
    rows.map((r) => r.segment_key),
    filters.segment,
  );
  const purposes = usePoolPurposes(
    rows.map((r) => r.icp_key),
    filters.purpose,
  );
  const language = taskCopy.language;
  const purposeName = (icpKey: string) => purposes.find((x) => x.key === icpKey)?.name ?? keyWords(icpKey, language);
  const segmentName = (segmentKey: string | null) => segments.find((s) => s.key === segmentKey)?.name;
  // An audience has a name of its own; a purpose only its key, so it speaks when there is no audience.
  const audienceOf = (r: ProspectRow) => segmentName(r.segment_key) ?? r.segment_key ?? (r.icp_key ? purposeName(r.icp_key) : undefined);

  // A link to a task's prospects (`?task=`) chooses that task, also while the page is open.
  useEffect(() => {
    if (!linkedTask) return;
    setFilters((f) => (f.task === linkedTask ? f : { ...f, task: linkedTask }));
    setCursors([]);
    setSelected(new Set());
  }, [linkedTask]);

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

  const setFilter = <K extends keyof Filters>(name: K, value: Filters[K]) => {
    setFilters((f) => ({ ...f, [name]: value }));
    setCursors([]);
    setSelected(new Set());
  };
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

  const hasFilters = Object.values(filters).some(Boolean);
  const clearFilters = () => {
    setFilters(NO_FILTERS);
    setCursors([]);
    setSelected(new Set());
  };
  const clearClasses = () => {
    setFilters((f) => ({ ...NO_FILTERS, status: f.status, name: f.name }));
    setCursors([]);
    setSelected(new Set());
  };
  const allOnPage = rows.length > 0 && rows.every((r) => selected.has(r.id));
  const blockable = chosen.filter((r) => r.status !== 'promoted' && r.status !== 'do_not_contact');

  // Each filter's choices: the workspace's own values first, then whatever the pool holds.
  const allTasks = (tasks.data?.pages ?? []).flatMap((p) => p.items.map((x) => x.task));
  const countedTasks = new Set((counts?.research_task_id ?? []).map((c) => c.key));
  const taskLabel = (id: string) => {
    const task = allTasks.find((x) => x.id === id);
    if (task) return `${taskName(taskCopy, task, segmentNames)} · ${shortDate(task.created_at, language)}`;
    return id === filters.task ? t('leads.prospects.filters.thisTask') : copy('olderTask');
  };
  const choices = {
    purpose: filterChoices(
      purposes.map((x) => x.key),
      counts?.icp_key,
      filters.purpose,
      purposeName,
    ),
    segment: filterChoices(
      segments.map((x) => x.key),
      counts?.segment_key,
      filters.segment,
      (k) => segmentName(k) ?? k,
    ),
    bucket: filterChoices(BUCKETS_BEST_FIRST, counts?.bucket, filters.bucket, (b) => b),
    city: filterChoices(
      [],
      counts?.city,
      filters.city,
      (c) => c,
    ),
    task: filterChoices(
      allTasks.filter((x) => x.status === 'open' || countedTasks.has(x.id)).map((x) => x.id),
      counts?.research_task_id,
      filters.task,
      taskLabel,
    ),
  };
  const facets: Facet[] = [
    { name: copy('fltSegment'), label: t('leads.prospects.filters.segment'), value: filters.segment, choices: choices.segment, onChange: (v) => setFilter('segment', v) },
    { name: copy('fltPurpose'), label: t('leads.prospects.filters.purpose'), value: filters.purpose, choices: choices.purpose, onChange: (v) => setFilter('purpose', v) },
    { name: copy('fltScore'), label: t('leads.prospects.filters.bucket'), value: filters.bucket, choices: choices.bucket, onChange: (v) => setFilter('bucket', v as ScoreBucket | '') },
    { name: copy('fltCity'), label: t('leads.prospects.filters.city'), value: filters.city, choices: choices.city, onChange: (v) => setFilter('city', v) },
    { name: copy('fltTask'), label: t('leads.prospects.filters.task'), value: filters.task, choices: choices.task, onChange: (v) => setFilter('task', v) },
  ];
  const first = cursors.length * PROSPECTS_PAGE + 1;
  const statusCount = (status: ProspectStatus | '') =>
    status === '' ? (counts ? counts.status.reduce((n, c) => n + c.count, 0) : null) : countOf(counts?.status, status);

  return (
    <div className="flex min-w-0 flex-col lg:h-dvh lg:min-h-[36rem]">
      <TourHere tour="prospects" {...pageShown(list)} />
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
        status={filters.status}
        onStatus={(status) => setFilter('status', status)}
        countOf={statusCount}
        search={filters.name}
        onSearch={(name) => setFilter('name', name)}
        facets={facets}
        total={counts?.total ?? null}
        onClear={clearClasses}
      />

      <div className={cn('grid min-h-0 min-w-0 flex-1 grid-cols-1', prospectId && 'lg:grid-cols-[23rem_minmax(0,1fr)]')}>
        <section data-tour="prospects-list"
          aria-label={copy('listLabel')}
          className={cn('flex min-h-0 min-w-0 flex-col border-border bg-surface', prospectId && 'hidden lg:flex lg:border-e')}
        >
          <div
            {...(selecting ? { role: 'toolbar', 'aria-label': t('leads.bulk.label') } : {})}
            className={cn('flex min-h-12 flex-wrap items-center gap-2 border-b border-border px-4 py-1.5 text-sm', !prospectId && 'md:px-6', selecting && 'bg-primary/10')}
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
          {!prospectId && rows.length > 0 && <PoolColumns selecting={selecting} />}
          <QueryState query={list}>
            {rows.length === 0 ? (
              <div className="p-4">
                {hasFilters ? (
                  <EmptyState
                    title={t('leads.filteredEmpty.title')}
                    description={t('leads.filteredEmpty.body')}
                    action={
                      <Button variant="outline" onClick={clearFilters}>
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
                className="min-h-0 flex-1 overflow-y-auto"
                aria-label={copy('listLabel')}
                onClickCapture={() => {
                  listScroll.current = document.documentElement.scrollTop;
                }}
              >
                {rows.map((row) => (
                  <PoolRow
                    key={row.id}
                    row={row}
                    audience={audienceOf(row)}
                    current={row.id === prospectId}
                    wide={!prospectId}
                    selecting={selecting}
                    checked={selected.has(row.id)}
                    onToggle={() => toggle(row.id)}
                  />
                ))}
              </ul>
            )}
            {(cursors.length > 0 || list.data?.next) && (
              <nav aria-label={copy('pages')} className={cn('flex items-center justify-between gap-2 border-t border-border px-4 py-1.5', !prospectId && 'md:px-6')}>
                <span className="text-xs tabular-nums text-muted-foreground">
                  {rows.length > 0 && copy(counts ? 'rangeOf' : 'range', { from: first, to: first + rows.length - 1, n: counts?.total ?? 0 })}
                </span>
                <span className="flex items-center gap-1">
                  <IconButton variant="outline" aria-label={t('leads.prospects.previous')} disabled={cursors.length === 0} onClick={() => {
                      setCursors((c) => c.slice(0, -1));
                      setSelected(new Set());
                      toListTop();
                    }}
                  >
                    <ChevronLeft className="h-4 w-4" />
                  </IconButton>
                  <IconButton
                    variant="outline"
                    aria-label={t('leads.prospects.next')}
                    disabled={!list.data?.next}
                    onClick={() => {
                      const next = list.data?.next;
                      if (next) {
                        setCursors((c) => [...c, next]);
                        setSelected(new Set());
                        toListTop();
                      }
                    }}
                  >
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
          onSaved={(saved) => navigate(`/prospects/${encodeURIComponent(saved.id)}`)}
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
