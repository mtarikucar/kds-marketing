import { useMemo, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { ChevronLeft, ChevronRight, Plus } from 'lucide-react';
import { useMutation } from '@tanstack/react-query';
import type { Idea } from '@/api/ideas';
import { stageOf, type PostRow } from '@/api/postsPage';
import { versionSchedule } from '@/api/social';
import { Button, cn, SegmentedControl, Skeleton, toast } from '@/components/ui';
import { IdeaChip, IdeaDialog, ShootList, usePlan, usePlanCopy, type PlannedIdea } from './Plan';
import { PlanLinkButton } from './PlanLink';
import { FeedGrid } from './FeedGrid';
import { refusalText } from './PickTime';
import { ChannelBadge, StatusPill } from './PostsTable';
import { useInvalidatePosts } from './queries';
import { failReason } from './words';

const COPY = {
  view: 'View', week: 'Week', month: 'Month', grid: 'Profile', today: 'Today', prev: 'Previous', next: 'Next',
  approvals: 'Waiting for your approval',
  problems: 'Could not post', undated: 'No day yet', nothing: 'Nothing posted this day.',
  days: ['Mon', 'Tue', 'Wed', 'Thu', 'Fri', 'Sat', 'Sun'],
};

const dayKey = (d: Date) => `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, '0')}-${String(d.getDate()).padStart(2, '0')}`;
function mondayOf(d: Date): Date {
  const m = new Date(d.getFullYear(), d.getMonth(), d.getDate());
  m.setDate(m.getDate() - ((m.getDay() + 6) % 7));
  return m;
}
const when = (r: PostRow) => r.published_at ?? r.publish_at;

/** Outside its day it says the day too (`withDay`); under a heading that says how it stands, no status (`noStatus`). */
function Entry({ row, onSelect, selected, withDay = false, noStatus = false }: { row: PostRow; onSelect: (r: PostRow) => void; selected: boolean; withDay?: boolean; noStatus?: boolean }) {
  const { t } = useTranslation();
  const at = when(row);
  const time = at ? new Date(at).toLocaleString('en-GB', { ...(withDay && { day: 'numeric', month: 'short' }), hour: '2-digit', minute: '2-digit' }) : '';
  return (
    <li>
      <button type="button" draggable={!!row.actions.pick_time?.move_from} onDragStart={(e) => { e.dataTransfer.setData(DRAGGED, row.id); e.dataTransfer.effectAllowed = 'move'; }} onClick={() => onSelect(row)} className={cn('flex w-full flex-col gap-1 rounded-lg border bg-background p-2 text-left text-xs hover:border-primary focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring', selected ? 'border-primary' : 'border-border')}>
        {time && <span className="whitespace-nowrap font-semibold tabular-nums">{time}</span>}
        <span className="min-w-0"><ChannelBadge channel={row.channel} /></span>
        <span className="line-clamp-3 min-w-0 text-[0.8125rem] font-medium leading-4 [overflow-wrap:anywhere]">{row.title}</span>
        {!noStatus && <span className="max-w-full [&>span]:whitespace-normal [&>span]:rounded-md [&>span]:px-1.5"><StatusPill row={row} /></span>}
        {row.status === 'failed' && (
          <span className="line-clamp-2 text-xs leading-4 text-danger first-letter:uppercase">{failReason(t, row.fail_reason ?? row.waits.find((w) => w.code === 'failed')?.facts.reason)}</span>
        )}
      </button>
    </li>
  );
}

/** What a planned post dragged to another day carries. */
const DRAGGED = 'text/x-jeeta-post';

/** Moves a planned post to another day at the same hour (`social.version_schedule` with `move_from`). */
function useMove() {
  const { t } = useTranslation();
  const refresh = useInvalidatePosts();
  return useMutation({
    mutationFn: async ({ row, day }: { row: PostRow; day: Date }) => {
      const pick = row.actions.pick_time;
      if (!pick?.move_from || !row.publish_at) return;
      const at = new Date(row.publish_at);
      at.setFullYear(day.getFullYear(), day.getMonth(), day.getDate());
      await versionSchedule({ project_id: pick.project_id, version_id: pick.version_id, capability_id: pick.accounts[0], publish_at: at.toISOString(), move_from: pick.move_from, request_key: crypto.randomUUID() });
    },
    onSuccess: () => toast.success(t('postsPage.actions.moved')),
    onError: (e) => toast.error(t('postsPage.actions.moveRefused', { reason: refusalText(t, e) })),
    onSettled: () => refresh(),
  });
}

type View = 'month' | 'week' | 'grid';
/** The weeks the month view shows, from the week it stands on; its arrows move by four. */
const MONTH_WEEKS = 6;

/**
 * Takvim's own screen: six weeks (or one), day by day, with what went out, what goes out and what
 * is planned; before it what the owner has to shoot for the plan and what waits for their yes. A
 * post opens its panel to approve, move or cancel; a planned idea opens to be moved or taken off.
 */
export function PublishCalendar({ rows, needs, loading, onSelect, selectedId, more }: {
  rows: PostRow[];
  /** What the owner has to shoot or upload. */
  needs: PostRow[];
  loading: boolean;
  onSelect: (row: PostRow) => void;
  selectedId?: string;
  more?: React.ReactNode;
}) {
  const copy = COPY;
  const [view, setView] = useState<View>('month');
  const month = view !== 'week';
  const [start, setStart] = useState(() => mondayOf(new Date()));
  const plan = usePlan(needs);
  const planCopy = usePlanCopy();
  const move = useMove();
  const [over, setOver] = useState<string | null>(null);
  const [idea, setIdea] = useState<{ idea?: Idea; day: string } | null>(null);
  const days = useMemo(() => Array.from({ length: month ? MONTH_WEEKS * 7 : 7 }, (_, i) => { const d = new Date(start); d.setDate(d.getDate() + i); return d; }), [start, month]);
  const today = dayKey(new Date());
  const posting = useMemo(() => rows.filter((r) => r.kind !== 'content' && r.kind !== 'need' && (!!when(r) || ['onay', 'yayin', 'sonuc'].includes(stageOf(r)))), [rows]);
  const byDay = useMemo(() => {
    const map = new Map<string, PostRow[]>();
    for (const r of posting) {
      const at = when(r);
      if (!at) continue;
      const k = dayKey(new Date(at));
      map.set(k, [...(map.get(k) ?? []), r]);
    }
    for (const list of map.values()) list.sort((a, b) => (when(a) ?? '').localeCompare(when(b) ?? ''));
    return map;
  }, [posting]);
  const ideasOn = new Map<string, PlannedIdea[]>();
  for (const p of plan.planned) ideasOn.set(p.day, [...(ideasOn.get(p.day) ?? []), p]);
  const approvals = posting.filter((r) => r.waits.some((w) => w.code === 'approval' || w.code === 'posting_screen'));
  const failed = posting.filter((r) => r.status === 'failed');
  const undated = posting.filter((r) => !when(r) && !approvals.includes(r) && !failed.includes(r));
  const shift = (n: number) => setStart((s) => { const d = new Date(s); d.setDate(d.getDate() + n * (month ? 28 : 7)); return d; });
  const range = `${days[0].toLocaleDateString('en-GB', { day: 'numeric', month: 'short' })} – ${days[days.length - 1].toLocaleDateString('en-GB', { day: 'numeric', month: 'short', year: 'numeric' })}`;

  const side = (title: string, list: PostRow[], { tone, noStatus }: { tone?: string; noStatus?: boolean } = {}) => (
    <section className="rounded-lg border border-border bg-surface p-3">
      <h2 className={cn('flex items-center justify-between text-sm font-semibold', tone)}>{title}<span className="rounded-full bg-surface-muted px-2 text-xs text-muted-foreground">{list.length}</span></h2>
      <ul className="mt-2 grid grid-cols-[repeat(auto-fill,minmax(13rem,1fr))] gap-2">{list.map((r) => <Entry key={r.id} withDay noStatus={noStatus} row={r} onSelect={onSelect} selected={r.id === selectedId} />)}</ul>
    </section>
  );

  return (
    // What waits stands first, beside the days; with a post open the days keep the width they need and it stands above them.
    <div className="calendar">
    <div className="calendar-parts">
      <div className="calendar-waits flex min-w-0 flex-col gap-3 empty:hidden">
        <ShootList needs={needs} ideaOf={plan.ideaOf} askOf={plan.askOf} onSelect={onSelect} />
        {approvals.length > 0 && side(copy.approvals, approvals, { noStatus: true })}
        {failed.length > 0 && side(copy.problems, failed, { tone: 'text-danger', noStatus: true })}
        {undated.length > 0 && side(copy.undated, undated)}
      </div>
      <div className="min-w-0">
        <div className="mb-3 flex flex-wrap items-center gap-2">
          <SegmentedControl<View> aria-label={copy.view} value={view} onChange={setView} options={[{ value: 'week', label: copy.week }, { value: 'month', label: copy.month }, { value: 'grid', label: copy.grid }]} />
          {view !== 'grid' && <><div className="flex items-center gap-2"><Button size="sm" variant="outline" aria-label={copy.prev} onClick={() => shift(-1)}><ChevronLeft className="h-4 w-4" aria-hidden="true" /></Button>
          <Button size="sm" variant="outline" onClick={() => setStart(mondayOf(new Date()))}>{copy.today}</Button>
          <Button size="sm" variant="outline" aria-label={copy.next} onClick={() => shift(1)}><ChevronRight className="h-4 w-4" aria-hidden="true" /></Button></div>
          <span className="text-sm font-semibold">{range}</span></>}
          <span className="ms-auto"><PlanLinkButton /></span>
        </div>
        {view === 'grid' ? <FeedGrid rows={posting} planned={plan.planned} onSelect={onSelect} onIdea={(open, day) => setIdea({ idea: open, day })} /> : <>
        {month && (
          <div aria-hidden="true" className="mb-1 hidden grid-cols-7 gap-1.5 sm:grid">
            {copy.days.map((n) => <span key={n} className="px-1 text-xs font-semibold text-muted-foreground">{n}</span>)}
          </div>
        )}
        <ol data-tour="posts-list" aria-label={month ? copy.month : copy.week} className={cn('grid grid-cols-1 sm:grid-cols-7', month ? 'gap-1.5' : 'gap-2')}>
          {days.map((d, i) => {
            const k = dayKey(d);
            const list = byDay.get(k) ?? [];
            const ideas = ideasOn.get(k) ?? [];
            const empty = list.length === 0 && ideas.length === 0;
            const named = d.getDate() === 1 ? d.toLocaleDateString('en-GB', { day: 'numeric', month: 'short' }) : d.getDate();
            return (
              // On a phone the month is a list of the days that have something.
              <li key={k}
                onDragOver={(e) => { if (k >= today && e.dataTransfer.types.includes(DRAGGED)) { e.preventDefault(); setOver(k); } }}
                onDragLeave={() => setOver((o) => (o === k ? null : o))}
                onDrop={(e) => {
                  setOver(null);
                  const row = posting.find((r) => r.id === e.dataTransfer.getData(DRAGGED));
                  if (!row || list.includes(row) || move.isPending) return;
                  e.preventDefault();
                  move.mutate({ row, day: d });
                }}
                className={cn(over === k && 'ring-2 ring-primary', 'group flex min-w-0 flex-col rounded-lg border', month ? 'p-1.5 sm:min-h-[7.5rem]' : 'p-2 sm:min-h-[8rem]', month && empty && k !== today && 'max-sm:hidden', k === today ? 'border-primary bg-primary/5' : 'border-border bg-surface')}>
                <p className="mb-1.5 flex items-center justify-between text-xs touch:mb-3">
                  <span className={cn('font-semibold', month && 'sm:sr-only')}>{copy.days[i % 7]}</span>
                  {plan.on && k >= plan.today && (
                    <button type="button" aria-label={`${planCopy.add}: ${d.toLocaleDateString('en-GB', { day: 'numeric', month: 'long' })}`} title={planCopy.add} onClick={() => setIdea({ day: k })} className="tap rounded p-0.5 text-muted-foreground opacity-0 touch:opacity-100 hover:bg-surface-muted hover:text-foreground focus-visible:opacity-100 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring group-hover:opacity-100 max-sm:opacity-100"><Plus aria-hidden="true" className="h-3.5 w-3.5" /></button>
                  )}
                  <span className={cn('ms-auto tabular-nums', k === today ? 'font-bold text-primary' : 'text-muted-foreground')}>{named}</span>
                </p>
                {loading ? <Skeleton className={month ? 'h-6 w-full' : 'h-12 w-full'} /> : empty ? <p className="text-xs text-muted-foreground sm:sr-only">{copy.nothing}</p> : (
                  <div className="flex flex-1 flex-col gap-1.5">
                    {list.length > 0 && <ul className="flex flex-col gap-1.5">{list.map((r) => <Entry key={r.id} row={r} onSelect={onSelect} selected={r.id === selectedId} />)}</ul>}
                    {ideas.map((p) => <IdeaChip key={p.idea.id} plan={p} onOpen={(open) => setIdea({ idea: open, day: k })} />)}
                  </div>
                )}
              </li>
            );
          })}
        </ol>
        </>}
        {more && <div className="mt-3">{more}</div>}
      </div>
      {idea && <IdeaDialog idea={idea.idea} day={idea.day} onClose={() => setIdea(null)} />}
    </div>
    </div>
  );
}
