import { useState, type FormEvent, type ReactNode } from 'react';
import { useInfiniteQuery, useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { useTranslation } from 'react-i18next';
import { Link, useNavigate, useSearchParams } from 'react-router-dom';
import { ArrowDownRight, ArrowUpRight, Clock, Minus, Send, Plus, Settings, Trophy } from 'lucide-react';
import { getCompare, getGoal, setGoal, type Goal, type SourceRow } from '@/api/results';
import { getFlowRecords, type FlowRecord } from '@/api/flow';
import { decideIdea, IDEA_STATUSES, listIdeas, proposeIdea, startIdea, type Idea, type IdeaStatus, type TraceStage } from '@/api/ideas';
import { StartBlocked } from '../ideas/StartBlocked';
import { formatName, platformName } from '@/pages/posts/words';
import { brake as brakeWrite } from '@/api/studio';
import { Composer } from '@/pages/posts/Composer';
import { useSession } from '@/auth/useSession';
import { OwnFieldsButton } from '@/components/OwnFields';
import { ErrorCallout } from '@/components/ErrorCallout';
import { QueryState } from '@/components/QueryState';
import { Button, ChooseButton, ChoosingBar, cn, filterChip, Input, LoadMore, PageHeader, SegmentedControl, Skeleton, Tabs, TabsList, TabsTrigger, Textarea, toast, useChoosing, useShown, writeEach, SideScroll, TabsContent } from '@/components/ui';
import { errorMessage } from '@/lib/errors';
import { fieldLabel, flowKey, useKindWords } from '@/lib/flow';
import { moduleSettingsPath, useInstalled, useModules } from '@/lib/modules';
import { AddResult } from './AddResult';
import { Accounts, Formats } from '@/pages/results/Growth';
import { Notices, ReviewDetail, Reviews, useReviews } from '@/pages/results/Reviews';
import { SiteVisits } from '@/pages/results/SiteVisits';
import { percentWords } from '@/pages/results/words';
import { SpecialDays } from '@/pages/posts/SpecialDays';
import { usePosts } from '@/pages/posts/queries';
import { placeSearch, usePostsPlace } from '@/pages/posts/location';
import { SettingsSheet } from '@/pages/posts/SettingsSheet';
import { Learned } from '@/pages/knowledge/Learned';
import { can, currentMembership } from '@/lib/roles';
import { BOARD_TABS, BoardSection, boardWaits, useBoard, type BoardTab } from '@/pages/ideas/Board';
import { ReasonDialog } from '@/pages/ideas/ReasonDialog';
import { boardWords } from '@/pages/ideas/words';
import { SCREEN_REFRESH_MS } from '@/lib/refresh';

const WORDS = {
  settings: 'Settings', more: 'Show more',
  ideas: {
    title: 'Ideas and campaigns', subtitle: 'The week\'s content and ad ideas; the Studio makes them.',
    list: 'Ideas', empty: 'No idea yet. The planner writes new ones each week, or add your own on the right.',
    organic: 'Organic', paid: 'Ad', planned: 'Planned day', fed: 'What feeds it', fedHint: 'From the knowledge base and past results.',
    noFeed: 'Nothing came yet.', add: 'Add an idea', addTitle: 'Idea', addBody: 'What it says, to whom, from which angle', send: 'Add the idea', sent: 'The idea was added.',
    toStudio: 'Open in the Studio', decide: 'Waits for your decision', decided: 'Decided',
    status: { new: 'New', accepted: 'Accepted', in_production: 'In production', parked: 'Parked', rejected: 'Rejected' },
    all: 'All', accept: 'Accept', park: 'Park', reject: 'Reject', back: 'Bring back', start: 'Start production',
    steps: { idea: 'Idea', production: 'Production', posted: 'Post', measured: 'Result' },
    by: { person: 'Person', agent: 'Agent', system: 'Planner' },
  },
  results: {
    title: 'Past results', subtitle: 'Measured results of posts and ads, and what each taught.',
    learned: 'Learned', empty: 'Nothing learned yet.',
    up: 'rose', down: 'fell', same: 'held', chance: 'Chance of being picked', measured: 'Latest measurements', noMeasured: 'No measurement yet.',
    goesTo: 'Goes to Ideas and campaigns: next week\'s ideas are picked by it.',
    sources: 'Sources', days: 'days', spent: 'Spend', reach: 'Reach', engagements: 'Engagement', comments: 'Comments', watched: (s: string) => `Watched ${s} s on average`, skipped: (n: number) => `${n}% left in the first 3 seconds`, rates: 'Rates', ratesHint: 'Engagement, saves and shares of 100 people reached', own: 'against the middle of your 10 posts before it', usual: 'Middle reach of accounts this size', resultsCol: 'Results', salesCol: 'Sales', revenue: 'Revenue', sample: 'Sample',
    noSources: 'No source measured in this period.', untraced: 'sales of unknown source', leader: 'Ahead',
    smallSample: 'Small sample', reported: 'Reported to Meta', reportWaiting: 'Waiting to be reported to Meta', goals: { revenue: 'Revenue', sales: 'Sales', leads: 'Leads', conversations: 'Conversations' },
    kinds: { ad: 'Ad', post: 'Post', channel: 'Channel', unknown: 'Unknown' },
  },
};
function useCopy() {
  return WORDS;
}

function useRecords(moduleId: string, view: 'produced' | 'inbox' | 'received' | 'arrived', limit = 50) {
  const workspaceId = useSession().data?.current_workspace;
  return useQuery({
    queryKey: ['flow-records', workspaceId, moduleId, view, limit],
    queryFn: () => getFlowRecords(moduleId, view, limit),
    enabled: !!workspaceId,
    refetchInterval: SCREEN_REFRESH_MS,
  });
}

function useCanWork() {
  const session = useSession();
  return currentMembership(session.data)?.workspace_status === 'active' && can(session.data, 'flow.work');
}

function Frame({ id, fallback, main, summary, children }: { id: string; fallback: { title: string; subtitle: string }; main?: ReactNode; summary?: ReactNode; children: ReactNode }) {
  const copy = useCopy();
  const modules = useModules();
  const blueprint = modules.data?.modules.find((m) => m.blueprint.id === id)?.blueprint;
  const actions = (
    <div className="flex items-center gap-2">
      <Button variant="outline" asChild><Link to={moduleSettingsPath(id)}><Settings className="h-4 w-4" aria-hidden="true" /><span className="max-sm:sr-only">{copy.settings}</span></Link></Button>
      {main}
    </div>
  );
  return (
    <>
      <PageHeader title={blueprint?.name ?? fallback.title} description={blueprint?.description ?? fallback.subtitle} summary={summary} actions={actions} />
      {children}
    </>
  );
}

function dateWords(iso: unknown, withTime = false): string {
  if (typeof iso !== 'string') return '';
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return '';
  return d.toLocaleDateString('en-GB', { weekday: 'short', day: 'numeric', month: 'short', ...(withTime ? { hour: '2-digit', minute: '2-digit' } : {}) });
}

/** The ideas of `statuses`, newest first, a page at a time. */
function useIdeas(statuses: IdeaStatus[], enabled = true) {
  const workspaceId = useSession().data?.current_workspace;
  const pages = useInfiniteQuery({
    queryKey: ['ideas', workspaceId, 'list', statuses.join()],
    queryFn: ({ pageParam }) => listIdeas(statuses, 30, pageParam),
    initialPageParam: undefined as string | undefined,
    getNextPageParam: (last) => last.next_after ?? undefined,
    enabled: !!workspaceId && enabled,
    refetchInterval: SCREEN_REFRESH_MS,
  });
  const first = pages.data?.pages[0];
  return { ...pages, ideas: pages.data?.pages.flatMap((p) => p.ideas) ?? [], total: first?.total ?? 0, counts: first?.counts ?? {} };
}

/** A new idea, written to the ideas module's own record; the Studio makes it once it is started. */
function IdeaForm() {
  const copy = useCopy();
  const workspaceId = useSession().data?.current_workspace;
  const client = useQueryClient();
  const [head, setHead] = useState('');
  const [body, setBody] = useState('');
  const [done, setDone] = useState(false);
  const write = useMutation({
    mutationFn: () => proposeIdea({ title: head.trim(), angle: body.trim() }),
    onSuccess: async () => {
      setHead(''); setBody(''); setDone(true);
      await Promise.all([client.invalidateQueries({ queryKey: ['ideas', workspaceId] }), client.invalidateQueries({ queryKey: flowKey(workspaceId) })]);
    },
  });
  const submit = (e: FormEvent) => { e.preventDefault(); setDone(false); if (head.trim()) write.mutate(); };
  return (
    <form onSubmit={submit} className="flex flex-col gap-2 rounded-lg border border-border bg-surface p-4 shadow-xs">
      <h2 className="text-sm font-semibold">{copy.ideas.add}</h2>
      <label className="text-xs text-muted-foreground" htmlFor="ideas-head">{copy.ideas.addTitle}</label>
      <Input id="ideas-head" value={head} onChange={(e) => setHead(e.target.value)} maxLength={160} />
      <label className="text-xs text-muted-foreground" htmlFor="ideas-body">{copy.ideas.addBody}</label>
      <Textarea id="ideas-body" value={body} onChange={(e) => setBody(e.target.value)} rows={4} maxLength={1000} />
      <ErrorCallout error={write.error} />
      {done && <p role="status" className="text-xs text-success">{copy.ideas.sent}</p>}
      <Button type="submit" size="sm" className="self-end" loading={write.isPending} disabled={!head.trim()}>{copy.ideas.send}</Button>
    </form>
  );
}

// --- Fikir ve kampanya ------------------------------------------------------------------------

const STATUS_TONE: Record<IdeaStatus, { text: string; dot: string }> = {
  new: { text: 'text-warning', dot: 'bg-warning' },
  accepted: { text: 'text-primary', dot: 'border-2 border-primary' },
  in_production: { text: 'text-success', dot: 'bg-success' },
  parked: { text: 'text-muted-foreground', dot: 'bg-border-strong' },
  rejected: { text: 'text-muted-foreground', dot: 'bg-border-strong' },
};
const STEPS: TraceStage[] = ['idea', 'production', 'posted', 'measured'];

/** Fikir › Üretim › Paylaşım › Sonuç: how far the idea got, each reached step filled. */
function TraceStrip({ idea }: { idea: Idea }) {
  const copy = useCopy();
  const { t } = useTranslation();
  const reached = STEPS.indexOf(idea.trace.stage);
  const studio = useInstalled('content');
  const post = idea.trace.posts[0];
  const result = idea.trace.results[0];
  const firstMetric = result ? Object.entries(result.metrics).find(([, v]) => typeof v === 'number') : undefined;
  const detail: Record<TraceStage, string> = {
    idea: '',
    production: idea.trace.area?.title ?? '',
    posted: idea.trace.posts.length > 0 ? [formatName(t, post?.format), idea.trace.posts.length > 1 ? `×${idea.trace.posts.length}` : ''].filter(Boolean).join(' ') : '',
    measured: firstMetric ? `${firstMetric[0]} ${firstMetric[1]}` : '',
  };
  return (
    <ol className="grid grid-cols-4 gap-1 text-xs" aria-label={STEPS.slice(0, reached + 1).map((s) => copy.ideas.steps[s]).join(' › ')}>
      {STEPS.map((step, i) => {
        const on = i <= reached;
        const body = (
          <span className="block min-w-0">
            <span aria-hidden="true" className={cn('block h-1 rounded-full', on ? 'bg-primary' : 'bg-border')} />
            <span className={cn('mt-1 block truncate', i === reached ? 'font-medium text-foreground' : 'text-muted-foreground')}>{copy.ideas.steps[step]}</span>
            {on && detail[step] && <span className="block truncate text-muted-foreground" title={detail[step]}>{detail[step]}</span>}
          </span>
        );
        return (
          <li key={step} className="min-w-0">
            {step === 'posted' && on && post?.url ? <a href={post.url} target="_blank" rel="noreferrer">{body}</a>
              : step === 'production' && on && studio ? <Link to="/content">{body}</Link> : body}
          </li>
        );
      })}
    </ol>
  );
}

function IdeaCard({ idea, canWork, belongs, chosen = false, onChoose, held = false }: { idea: Idea; canWork: boolean; belongs?: string; chosen?: boolean; onChoose?: () => void; held?: boolean }) {
  const copy = useCopy();
  const { t } = useTranslation();
  const workspaceId = useSession().data?.current_workspace;
  const client = useQueryClient();
  const done = () => Promise.all([client.invalidateQueries({ queryKey: ['ideas', workspaceId] }), client.invalidateQueries({ queryKey: flowKey(workspaceId) })]);
  const decide = useMutation({ mutationFn: ({ to, reason }: { to: IdeaStatus; reason?: string }) => decideIdea(idea.id, to, reason), onSuccess: done });
  // Parking and turning down say why.
  const [asking, setAsking] = useState<'parked' | 'rejected' | null>(null);
  const start = useMutation({ mutationFn: () => startIdea(idea.id), onSuccess: done });
  const actions: { key: string; label: string; run: () => void; main?: boolean; off?: boolean }[] = [];
  if (idea.status === 'new' || idea.status === 'accepted') actions.push({ key: 'start', label: copy.ideas.start, run: () => start.mutate(), main: true, off: !!idea.start_blocked });
  if (idea.status === 'new' || idea.status === 'parked') actions.push({ key: 'accept', label: copy.ideas.accept, run: () => decide.mutate({ to: 'accepted' }) });
  if (idea.status === 'new' || idea.status === 'accepted') actions.push({ key: 'park', label: copy.ideas.park, run: () => setAsking('parked') });
  if (idea.status === 'parked') actions.push({ key: 'back', label: copy.ideas.back, run: () => decide.mutate({ to: 'new' }) });
  if (idea.status !== 'rejected' && idea.status !== 'in_production') actions.push({ key: 'reject', label: copy.ideas.reject, run: () => setAsking('rejected') });
  const busy = decide.isPending || start.isPending;
  return (
    <li className={cn('flex flex-col rounded-lg border border-border bg-surface shadow-xs', idea.status === 'rejected' && 'opacity-60')}>
      <div className="flex flex-1 flex-col gap-2 p-4">
      <div className="flex items-start gap-3">
        {onChoose && <input type="checkbox" className="tap mt-1 h-4 w-4 shrink-0" checked={chosen} disabled={held} onChange={onChoose} aria-label={t('kit.choosing.one', { name: idea.title })} />}
        <p className="min-w-0 text-base font-semibold leading-6 [overflow-wrap:anywhere]">{idea.title}</p>
      </div>
      {idea.angle && <p className="line-clamp-3 text-sm text-muted-foreground [overflow-wrap:anywhere]">{idea.angle}</p>}
      <div className="mt-auto flex flex-wrap items-center gap-2 pt-1 text-xs">
        {idea.format && <span className="rounded bg-surface-muted px-1.5 py-0.5 font-medium">{formatName(t, idea.format)}</span>}
        {idea.channel && <span className="rounded bg-surface-muted px-1.5 py-0.5 font-medium">{platformName(idea.channel)}</span>}
        {belongs && <span className="min-w-0 truncate rounded bg-primary/10 px-1.5 py-0.5 font-medium text-primary">{belongs}</span>}
        <span className="ml-auto text-muted-foreground">{copy.ideas.by[idea.created_by.kind]} · {dateWords(idea.created_at)}</span>
      </div>
      {idea.basis && <p className="text-xs text-muted-foreground [overflow-wrap:anywhere]"><span className="font-medium text-foreground">{boardWords().basis}:</span> {idea.basis}</p>}
      {idea.trace.stage !== 'idea' && <TraceStrip idea={idea} />}
      <StartBlocked idea={idea} />
      <ErrorCallout error={decide.error ?? start.error} />
      </div>
      {(idea.status !== 'new' || canWork) && <div className="flex min-h-12 flex-wrap items-center gap-1 rounded-b-lg border-t border-border px-4 py-2">
        {/* What waits stands together under one heading that says so, not on every card. */}
        {idea.status !== 'new' && <span className={cn('me-auto inline-flex items-center gap-1.5 text-xs font-medium', STATUS_TONE[idea.status].text)}><span aria-hidden="true" className={cn('h-2 w-2 rounded-full', STATUS_TONE[idea.status].dot)} />{copy.ideas.status[idea.status]}</span>}
        <OwnFieldsButton module="ideas" record={idea.id} title={idea.title} />
        {canWork && actions.length > 0 && (
        // While several are chosen the card's own buttons only keep their room, so no card moves.
        <div className={cn('flex min-w-0 flex-1 flex-wrap justify-end gap-1', onChoose && 'invisible')}>
          {actions.map((a) => <Button key={a.key} size="sm" variant={a.main ? 'outline' : 'ghost'} disabled={busy || a.off} loading={a.main ? start.isPending : undefined} onClick={a.run}>{a.label}</Button>)}
        </div>
        )}
      </div>}
      {asking && <ReasonDialog title={idea.title} action={asking === 'parked' ? copy.ideas.park : copy.ideas.reject} onClose={() => setAsking(null)} onSend={(reason) => decide.mutate({ to: asking, reason })} />}
    </li>
  );
}

const belongsTo = (idea: Idea, names: Map<string, string>) => names.get(idea.campaign_id ?? idea.series_id ?? '');

/** The ideas that wait for a decision: one by one on each card, or several with one answer. */
function WaitingIdeas({ list, canWork, names }: { list: ReturnType<typeof useIdeas>; canWork: boolean; names: Map<string, string> }) {
  const copy = useCopy();
  const { t } = useTranslation();
  const workspaceId = useSession().data?.current_workspace;
  const client = useQueryClient();
  const choosing = useChoosing(list.ideas);
  const [asking, setAsking] = useState<'parked' | 'rejected' | null>(null);
  const decide = useMutation({
    mutationFn: ({ to, reason }: { to: IdeaStatus; reason?: string }) => writeEach(choosing.chosen, (idea) => decideIdea(idea.id, to, reason)),
    onSuccess: async ({ failed, done }, { to }) => {
      if (done) toast.success(t('kit.choosing.ideasDecided', { count: done, as: copy.ideas.status[to].toLowerCase() }));
      if (failed.length) toast.error(`${t('kit.choosing.ideasNotDecided', { count: failed.length })} ${errorMessage(t, failed[0].error)}`);
      choosing.keep(failed.map((f) => f.row.id));
      await Promise.all([client.invalidateQueries({ queryKey: ['ideas', workspaceId] }), client.invalidateQueries({ queryKey: flowKey(workspaceId) })]);
    },
  });
  const off = choosing.chosen.length === 0 || decide.isPending;
  return (
    <section aria-label={copy.ideas.decide}>
      <div className="mb-2">
        {choosing.on ? (
          <ChoosingBar choosing={choosing} busy={decide.isPending}>
            <Button size="sm" variant="outline" disabled={off} loading={decide.isPending} onClick={() => decide.mutate({ to: 'accepted' })}>{copy.ideas.accept}</Button>
            <Button size="sm" variant="ghost" disabled={off} onClick={() => setAsking('parked')}>{copy.ideas.park}</Button>
            <Button size="sm" variant="ghost" disabled={off} onClick={() => setAsking('rejected')}>{copy.ideas.reject}</Button>
          </ChoosingBar>
        ) : (
          <div className="flex min-h-9 items-center gap-2">
            <h3 className="me-auto flex items-center gap-2 text-sm font-medium text-warning"><span aria-hidden="true" className="h-2 w-2 rounded-full bg-warning" />{copy.ideas.decide} <span className="tabular-nums">{list.total}</span></h3>
            {canWork && list.ideas.length > 1 && <ChooseButton choosing={choosing} />}
          </div>
        )}
      </div>
      <ul className="grid gap-3 sm:grid-cols-2 2xl:grid-cols-3">{list.ideas.map((i) => <IdeaCard key={i.id} idea={i} canWork={canWork} belongs={belongsTo(i, names)} chosen={choosing.has(i.id)} onChoose={choosing.on ? () => choosing.toggle(i.id) : undefined} held={decide.isPending} />)}</ul>
      <LoadMore query={list} shown={list.ideas.length} total={list.total} />
      {asking && <ReasonDialog title={t('kit.choosing.chosen', { count: choosing.chosen.length })} action={asking === 'parked' ? copy.ideas.park : copy.ideas.reject} onClose={() => setAsking(null)} onSend={(reason) => decide.mutate({ to: asking, reason })} />}
    </section>
  );
}

function DecidedIdeas({ list, canWork, names }: { list: ReturnType<typeof useIdeas>; canWork: boolean; names: Map<string, string> }) {
  const copy = useCopy();
  return (
    <section aria-label={copy.ideas.decided}>
      <h3 className="mb-2 flex items-center gap-2 text-sm font-medium text-muted-foreground">{copy.ideas.decided} <span className="tabular-nums">{list.total}</span></h3>
      <ul className="grid gap-3 sm:grid-cols-2 2xl:grid-cols-3">{list.ideas.map((i) => <IdeaCard key={i.id} idea={i} canWork={canWork} belongs={belongsTo(i, names)} />)}</ul>
      <LoadMore query={list} shown={list.ideas.length} total={list.total} />
    </section>
  );
}

const DECIDED: IdeaStatus[] = ['accepted', 'in_production', 'parked'];

export function IdeasScreen() {
  const copy = useCopy();
  const words = useKindWords();
  const [shown, setShown] = useState<IdeaStatus | null>(null);
  // What waits for a decision is read apart, so none of it hides behind newer ideas.
  const waitingIdeas = useIdeas(['new'], shown === null || shown === 'new');
  const decidedIdeas = useIdeas(shown && shown !== 'new' ? [shown] : DECIDED, shown !== 'new');
  const lists = [...(shown === null || shown === 'new' ? [waitingIdeas] : []), ...(shown !== 'new' ? [decidedIdeas] : [])];
  const unread = lists.find((l) => !l.data) ?? lists[0]!;
  const board = useBoard();
  const names = new Map((board.data?.records ?? []).map((r) => [r.id, r.title]));
  const waits = boardWaits(board.data?.records ?? []);
  const [params, setParams] = useSearchParams();
  const tab = BOARD_TABS.find((id) => id === params.get('tab')) ?? 'ideas';
  const w = boardWords();
  const feed = useRecords('ideas', 'arrived', 20);
  const waiting = useRecords('ideas', 'inbox', 20);
  const canWork = useCanWork();
  const navigate = useNavigate();
  // The special days ahead: what a campaign is planned around, so they are the ideas' to show.
  const posts = usePosts(undefined, true);
  const first = posts.data?.pages[0];
  const [place, go] = usePostsPlace();
  const daysPlace = { settings: true, section: 'days' as const };
  const client = useQueryClient();
  const workspaceId = useSession().data?.current_workspace;
  const resume = useMutation({
    mutationFn: () => brakeWrite(false, 'organic', first!.brake!.revision),
    onSuccess: () => client.invalidateQueries(),
  });
  // "Ne paylaşalım?": a new idea is the ideas' to take (owner request 2026-12-11), not the studio's.
  // The production it opens writes its own idea, so the list shows it on the next read.
  const composer = first?.composer;
  const incoming = [...(waiting.data?.records ?? []), ...(feed.data?.records ?? [])];
  const seen = new Set<string>();
  const fed = incoming.filter((r) => (seen.has(r.id) ? false : (seen.add(r.id), true))).slice(0, 12);
  // Each read counts every status, one with none left out: the list on screen knows best, whole.
  const counts = (lists.find((l) => l.data) ?? (waitingIdeas.data ? waitingIdeas : decidedIdeas)).counts;
  const fit = lists.reduce((n, l) => n + l.total, 0);
  return (
    <Frame id="ideas" fallback={copy.ideas} main={canWork && tab === 'ideas' && (
      <Button onClick={() => (document.getElementById('posts-composer') ?? document.getElementById('ideas-head'))?.focus()}><Plus className="h-4 w-4" aria-hidden="true" />{copy.ideas.add}</Button>
    )}>
      <Tabs value={tab} onValueChange={(next) => setParams(next === 'ideas' ? {} : { tab: next })}>
        <TabsList className="mb-4 overflow-x-auto" aria-label={copy.ideas.title}>
          {(['ideas', ...BOARD_TABS] as const).map((id) => (
            <TabsTrigger
              key={id}
              value={id}
              className="shrink-0 gap-2"
              // On a phone the row scrolls: the open tab is always in sight.
              ref={id === tab ? (el) => el?.scrollIntoView?.({ block: 'nearest', inline: 'center' }) : undefined}
            >
              {w.tabs[id]}
              {id !== 'ideas' && waits[id as BoardTab] > 0 && <span className="rounded-full bg-warning-subtle px-1.5 text-xs font-semibold tabular-nums text-warning">{waits[id as BoardTab]}</span>}
            </TabsTrigger>
          ))}
        </TabsList>
      <TabsContent value={tab} className="mt-0">
      {tab !== 'ideas' ? <BoardSection tab={tab} canWork={canWork} /> : (
      <div className="grid min-w-0 gap-6 lg:grid-cols-[minmax(0,1fr)_340px]">
        {first && first.days.length > 0 && <div className="lg:col-span-2"><SpecialDays days={first.days} more={first.days_more} onMore={() => go(daysPlace)} /></div>}
        <section aria-labelledby="ideas-list" className="min-w-0 self-start rounded-lg bg-surface-muted p-3">
          <h2 id="ideas-list" className="mb-3 flex items-center gap-2 text-sm font-semibold">{copy.ideas.list}{fit > 0 && <span className="rounded-full bg-surface px-2 text-xs font-medium leading-5 text-muted-foreground">{fit}</span>}</h2>
          {Object.values(counts).some((n) => n > 0) && (
            <div role="group" aria-label={copy.ideas.list} className="mb-3 flex flex-wrap gap-1.5">
              <button type="button" className={filterChip(shown === null)} aria-pressed={shown === null} onClick={() => setShown(null)}>{copy.ideas.all}</button>
              {IDEA_STATUSES.filter((s) => (counts[s] ?? 0) > 0).map((s) => (
                <button key={s} type="button" className={filterChip(shown === s)} aria-pressed={shown === s} onClick={() => setShown(s)}>
                  {copy.ideas.status[s]} <span className="tabular-nums text-muted-foreground">{counts[s]}</span>
                </button>
              ))}
            </div>
          )}
          <QueryState query={unread} keepOnError>
            {lists.every((l) => l.ideas.length === 0) ? <p className="text-sm text-muted-foreground">{copy.ideas.empty}</p> : (
              <div className="flex flex-col gap-6">
                {lists.map((l) => l.ideas.length > 0 && (l === waitingIdeas
                  ? <WaitingIdeas key="waiting" list={l} canWork={canWork} names={names} />
                  : <DecidedIdeas key="decided" list={l} canWork={canWork} names={names} />))}
              </div>
            )}
          </QueryState>
        </section>
        <aside className="flex min-w-0 flex-col gap-4">
          {composer?.allowed ? (
            <Composer
              state={composer}
              canResume={!!first?.brake?.can_resume}
              onResume={() => resume.mutate()}
              onAccounts={() => navigate(`/social${placeSearch({ accounts: true })}`)}
              onCreated={() => void client.invalidateQueries({ queryKey: ['ideas', workspaceId] })}
            />
          ) : canWork && <IdeaForm />}
          <section className="rounded-lg border border-border bg-surface p-4 shadow-xs">
            <h2 className="text-sm font-semibold">{copy.ideas.fed}</h2>
            <p className="mb-3 text-xs text-muted-foreground">{copy.ideas.fedHint}</p>
            {feed.isLoading || waiting.isLoading ? <Skeleton className="h-16 w-full" /> : fed.length === 0 ? <p className="text-sm text-muted-foreground">{copy.ideas.noFeed}</p> : (
              <ul className="flex flex-col gap-2 text-sm">
                {fed.map((r) => (
                  <li key={r.id} className="border-l-2 border-border pl-3">
                    <span className="block text-xs text-muted-foreground">{words.name(r.kind)} · {dateWords(r.created_at)}</span>
                    <span className="[overflow-wrap:anywhere]">{r.title}</span>
                  </li>
                ))}
              </ul>
            )}
          </section>
        </aside>
      </div>
      )}
      </TabsContent>
      </Tabs>
      {place.settings && <SettingsSheet place={place} go={go} brake={first?.brake ?? null} scope="ideas" />}
    </Frame>
  );
}

// --- Geçmiş sonuçlar --------------------------------------------------------------------------

function num(v: unknown): number | null { return typeof v === 'number' && Number.isFinite(v) ? v : null; }

function LearningCard({ record }: { record: FlowRecord }) {
  const copy = useCopy();
  const before = num(record.data.weight_before);
  const after = num(record.data.weight_after);
  const move = before == null || after == null ? 0 : after - before;
  const dir = Math.abs(move) < 0.005 ? 'same' : move > 0 ? 'up' : 'down';
  const Icon = dir === 'up' ? ArrowUpRight : dir === 'down' ? ArrowDownRight : Minus;
  const metrics = record.data.metrics && typeof record.data.metrics === 'object' ? Object.entries(record.data.metrics as Record<string, unknown>).filter(([k, v]) => typeof v === 'number' && k !== 'window_days').slice(0, 4) : [];
  const pct = (v: number | null) => (v == null ? '—' : `${Math.round(v * 100)}%`);
  return (
    <li className="flex gap-3 rounded-lg border border-border bg-surface p-4 shadow-xs">
      <span className={cn('flex h-9 w-9 shrink-0 items-center justify-center rounded-full', dir === 'up' ? 'bg-success-subtle text-success' : dir === 'down' ? 'bg-danger-subtle text-danger' : 'bg-surface-muted text-muted-foreground')}>
        <Icon aria-hidden="true" className="h-5 w-5" />
      </span>
      <div className="min-w-0 flex-1">
        <p className="font-medium [overflow-wrap:anywhere]">{record.title}</p>
        <p className="mt-0.5 text-xs text-muted-foreground">{dateWords(record.created_at, true)}</p>
        {(before != null || after != null) && <p className="mt-2 text-sm">{copy.results.chance}: {pct(before)} → <strong>{pct(after)}</strong> ({copy.results[dir]})</p>}
        {metrics.length > 0 && (
          <dl className="mt-2 flex flex-wrap gap-x-4 gap-y-1 text-xs text-muted-foreground">
            {metrics.map(([k, v]) => <div key={k} className="flex gap-1"><dt>{fieldLabel(k)}</dt><dd className="font-semibold text-foreground">{String(v)}</dd></div>)}
          </dl>
        )}
      </div>
    </li>
  );
}

function money(minor: number | undefined, currency: string | undefined): string {
  if (minor == null) return '—';
  try {
    return new Intl.NumberFormat('en-GB', { style: 'currency', currency: currency || 'TRY', maximumFractionDigits: 0 }).format(minor / 100);
  } catch {
    return String(Math.round(minor / 100));
  }
}

const WINDOWS = [7, 30, 90] as const;

/** Nothing to say: it stands back, so the numbers that are there are read. */
function None() {
  return <span className="font-normal text-muted-foreground/60">—</span>;
}

/** Every source side by side by what it brought, measured by the workspace's goal. */
function SourcesCompare() {
  const copy = useCopy();
  const workspaceId = useSession().data?.current_workspace;
  const client = useQueryClient();
  const canWork = useCanWork();
  const [days, setDays] = useState<number | undefined>(undefined);
  const goal = useQuery({ queryKey: ['results-goal', workspaceId], queryFn: getGoal, enabled: !!workspaceId });
  const compare = useQuery({ queryKey: ['results-compare', workspaceId, days], queryFn: () => getCompare(days), enabled: !!workspaceId, refetchInterval: 60_000 });
  const change = useMutation({
    mutationFn: (g: Goal) => setGoal({ goal: g }),
    onSuccess: () => Promise.all([client.invalidateQueries({ queryKey: ['results-goal', workspaceId] }), client.invalidateQueries({ queryKey: ['results-compare', workspaceId] })]),
  });
  const c = compare.data;
  const current = goal.data?.goal ?? c?.goal;
  const table = useShown(c?.sources ?? [], 25);
  // Until something brings the goal, posts stand by how many people they reached.
  const valued = (c?.sources ?? []).some((r) => r.value > 0);
  const weight = (r: SourceRow) => (valued ? r.value : r.reach ?? 0);
  const top = Math.max(1, ...(c?.sources ?? []).map(weight));
  // Only the columns some source fills: a period of posts alone says nothing of money.
  const has = (f: (r: SourceRow) => unknown) => (c?.sources ?? []).some((r) => !!f(r));
  const cols = {
    seen: has((r) => r.reach != null || r.engagements != null),
    rates: has((r) => r.post?.engagement_rate != null),
    spent: has((r) => r.spent_minor),
    results: has((r) => r.results),
    sales: has((r) => r.sales),
  };
  const window = days ?? goal.data?.window_days ?? 30;
  // How far a post's reach is from the middle, as a small signed percent.
  const against = (v: number | undefined) => (v == null ? null : (
    <span aria-label={`${percentWords(v)} ${copy.results.own}`} className={cn('block text-xs', v === 0 ? 'text-muted-foreground' : v > 0 ? 'text-success' : 'text-danger')}>
      {v > 0 ? '+' : ''}{percentWords(v)}
    </span>
  ));
  // What accounts of the same size reach, once per account.
  const usual = new Map((c?.sources ?? []).flatMap((r) => (r.post?.usual == null ? [] : [[r.post.capability_id, r.post.usual] as const])));
  const legend = [
    has((r) => r.post?.against_own != null) && `% ${copy.results.own}`,
    ...[...usual.values()].map((v) => `${copy.results.usual}: ${v}`),
  ].filter(Boolean).join(' · ');
  const row = (r: SourceRow) => {
    const leader = c?.leader === r.source;
    return (
      <tr key={r.source} className={cn('border-t border-border align-top', leader && 'bg-success-subtle/40')}>
        <td className="min-w-[17rem] py-2 pr-3">
          <div className="flex items-center gap-2">
            {leader && <Trophy aria-label={copy.results.leader} className="h-4 w-4 shrink-0 text-success" />}
            <span className="shrink-0 text-xs text-muted-foreground">{copy.results.kinds[r.kind] ?? r.kind}</span>
            {r.url ? <a href={r.url} target="_blank" rel="noreferrer" className="min-w-0 font-medium hover:underline [overflow-wrap:anywhere]">{r.label || r.source}</a>
              : <span className="min-w-0 font-medium [overflow-wrap:anywhere]">{r.kind === 'channel' ? platformName(r.label) : r.label || r.source}</span>}
            {r.published_at && <span className="ml-auto shrink-0 text-xs text-muted-foreground">{dateWords(r.published_at)}</span>}
          </div>
          <div className="mt-1 h-1.5 w-full rounded-full bg-surface-muted"><div className={cn('h-1.5 rounded-full', r.enough || !valued ? 'bg-primary' : 'bg-muted-foreground/40')} style={{ width: `${Math.round((weight(r) / top) * 100)}%` }} /></div>
        </td>
        {cols.seen && <td className="py-2 pr-3 text-right tabular-nums"><span className="font-medium">{r.reach ?? <None />}</span>{against(r.post?.against_own)}</td>}
        {cols.seen && <td className="py-2 pr-3 text-right tabular-nums">{r.engagements ?? <None />}</td>}
        {cols.seen && <td className="py-2 pr-3 text-right tabular-nums">{r.comments ?? <None />}</td>}
        {cols.rates && <td className="whitespace-nowrap py-2 pr-3 text-right tabular-nums">{r.post?.engagement_rate == null ? <None /> : [r.post.engagement_rate, r.post.save_rate, r.post.share_rate].filter((v): v is number => v != null).map((v) => percentWords(v)).join(' · ')}</td>}
        {cols.spent && <td className="py-2 pr-3 text-right tabular-nums">{money(r.spent_minor, r.currency)}</td>}
        {cols.results && <td className="py-2 pr-3 text-right tabular-nums">{r.results ?? <None />}</td>}
        {cols.sales && <td className="py-2 pr-3 text-right tabular-nums">
          <span className="inline-flex items-center justify-end gap-1.5">
            {!!r.sales_reported && <span title={copy.results.reported} aria-label={`${copy.results.reported}: ${r.sales_reported}`} className="inline-flex items-center gap-0.5 text-xs text-success"><Send className="h-3 w-3" />{r.sales_reported}</span>}
            {!!r.sales_report_waiting && <span title={copy.results.reportWaiting} aria-label={`${copy.results.reportWaiting}: ${r.sales_report_waiting}`} className="inline-flex items-center gap-0.5 text-xs text-muted-foreground"><Clock className="h-3 w-3" />{r.sales_report_waiting}</span>}
            {r.sales}
          </span>
        </td>}
        {cols.sales && <td className="py-2 pr-3 text-right tabular-nums">{money(r.revenue_minor, r.currency)}</td>}
        <td className="py-2 text-right tabular-nums">
          <span className={cn('rounded-full px-2 py-0.5 text-xs', r.enough ? 'bg-success-subtle text-success' : 'bg-surface-muted text-muted-foreground')} title={r.enough ? undefined : copy.results.smallSample}>
            {r.sample}/{c?.min_sample}
          </span>
        </td>
      </tr>
    );
  };
  return (
    <>
    <section aria-labelledby="results-sources" className="min-w-0 rounded-lg border border-border bg-surface p-4 shadow-xs">
      <div className="mb-3 flex flex-wrap items-center gap-3">
        <h2 id="results-sources" className="text-sm font-semibold">{copy.results.sources}</h2>
        <div role="radiogroup" aria-label={copy.results.sources} className="flex flex-wrap gap-1.5">
          {(goal.data?.goals ?? (['revenue', 'sales', 'leads', 'conversations'] as Goal[])).map((g) => (
            <button key={g} type="button" role="radio" aria-checked={current === g} disabled={!canWork || change.isPending}
              onClick={() => current !== g && change.mutate(g)}
              className={filterChip(current === g)}>
              {copy.results.goals[g]}
            </button>
          ))}
        </div>
        <SegmentedControl className="ms-auto" aria-label={copy.results.days} value={String(window)} onChange={(d) => setDays(Number(d))}
          options={WINDOWS.map((d) => ({ value: String(d), label: `${d} ${copy.results.days}` }))} />
      </div>
      <ErrorCallout error={change.error} />
      <QueryState query={compare}>
        {!c || c.sources.length === 0 ? <p className="text-sm text-muted-foreground">{copy.results.noSources}</p> : (
          <>
            <SideScroll label={copy.results.sources}>
              <table className="w-full min-w-[560px] text-sm">
                <thead>
                  <tr className="text-xs text-muted-foreground">
                    <th scope="col" className="pb-2 text-left font-medium"><span className="sr-only">{copy.results.sources}</span></th>
                    {cols.seen && <th scope="col" className="pb-2 pr-3 text-right font-medium">{copy.results.reach}</th>}
                    {cols.seen && <th scope="col" className="pb-2 pr-3 text-right font-medium">{copy.results.engagements}</th>}
                    {cols.seen && <th scope="col" className="pb-2 pr-3 text-right font-medium">{copy.results.comments}</th>}
                    {cols.rates && <th scope="col" className="pb-2 pr-3 text-right font-medium" title={copy.results.ratesHint}>{copy.results.rates}</th>}
                    {cols.spent && <th scope="col" className="pb-2 pr-3 text-right font-medium">{copy.results.spent}</th>}
                    {cols.results && <th scope="col" className="pb-2 pr-3 text-right font-medium">{copy.results.resultsCol}</th>}
                    {cols.sales && <th scope="col" className="pb-2 pr-3 text-right font-medium">{copy.results.salesCol}</th>}
                    {cols.sales && <th scope="col" className="pb-2 pr-3 text-right font-medium">{copy.results.revenue}</th>}
                    <th scope="col" className="pb-2 text-right font-medium">{copy.results.sample}</th>
                  </tr>
                </thead>
                <tbody>{table.shown.map(row)}</tbody>
              </table>
            </SideScroll>
            <LoadMore query={table.query} shown={table.shown.length} total={c.sources.length} />
            {legend && <p className="mt-2 text-xs text-muted-foreground">{legend}</p>}
            {c.totals.untraced_sales > 0 && <p className="mt-2 text-xs text-muted-foreground">{c.totals.untraced_sales} {copy.results.untraced}</p>}
          </>
        )}
      </QueryState>
    </section>
    {c && (c.accounts.length > 0 || c.formats.length > 0) && (
      <div className={cn('grid min-w-0 items-start gap-6', c.accounts.length > 0 && c.formats.length > 0 && 'xl:grid-cols-2')}><Accounts accounts={c.accounts} /><Formats rows={c.formats} /></div>
    )}
    </>
  );
}

export function ResultsScreen() {
  const copy = useCopy();
  const workspaceId = useSession().data?.current_workspace;
  const canWork = useCanWork();
  // The same read the comparison opens with: the sources a new result can name.
  const compare = useQuery({ queryKey: ['results-compare', workspaceId, undefined], queryFn: () => getCompare(undefined), enabled: !!workspaceId });
  const learned = useRecords('results', 'produced');
  const ideas = useInstalled('ideas');
  const measured = useRecords('results', 'arrived', 20);
  const reviews = useReviews();
  // The report the email's address names (`/results?rapor=<id>`).
  const [query, setQuery] = useSearchParams();
  const open = query.get('rapor');
  const named = new Map((compare.data?.sources ?? []).map((r) => [r.source, r.label]));
  const counts = (r: FlowRecord) => {
    const m = (r.data.metrics ?? {}) as Record<string, unknown>;
    return [[copy.results.reach, m.reach], [copy.results.engagements, m.engagements ?? m.total_interactions], [copy.results.comments, m.comments]]
      .filter(([, v]) => typeof v === 'number').map(([k, v]) => `${k} ${v}`)
      .concat(typeof m.avg_watch_ms === 'number' ? copy.results.watched((m.avg_watch_ms / 1000).toLocaleString('en-GB', { maximumFractionDigits: 1 })) : [])
      .concat(typeof m.skip_rate_bp === 'number' ? copy.results.skipped(Math.round(m.skip_rate_bp / 100)) : [])
      .join(' · ');
  };
  const records = learned.data?.records ?? [];
  const tally = records.reduce((acc, r) => {
    const b = num(r.data.weight_before); const a = num(r.data.weight_after);
    const m = b == null || a == null ? 0 : a - b;
    if (Math.abs(m) < 0.005) acc.same += 1; else if (m > 0) acc.up += 1; else acc.down += 1;
    return acc;
  }, { up: 0, down: 0, same: 0 });
  if (open) return <ReviewDetail key={open} id={open} onBack={() => setQuery({})} />;
  return (
    <Frame id="results" fallback={copy.results} main={canWork && <AddResult sources={compare.data?.sources ?? []} />}>
      <Notices notices={reviews.data?.notices ?? []} />
      <SourcesCompare />
      <div className="grid min-w-0 gap-6 lg:grid-cols-[minmax(0,1fr)_320px]">
        <section aria-labelledby="results-learned" className="min-w-0 self-start rounded-lg bg-surface-muted p-3">
          <div className="mb-3 flex flex-wrap items-center gap-3">
            <h2 id="results-learned" className="flex items-center gap-2 text-sm font-semibold">{copy.results.learned}{records.length > 0 && <span className="rounded-full bg-surface px-2 text-xs font-medium leading-5 text-muted-foreground">{records.length}</span>}</h2>
            {records.length > 0 && <span className="flex gap-2 text-xs">
              <span className="rounded-full bg-success-subtle px-2 py-0.5 text-success">{tally.up} {copy.results.up}</span>
              <span className="rounded-full bg-danger-subtle px-2 py-0.5 text-danger">{tally.down} {copy.results.down}</span>
              <span className="rounded-full bg-surface-muted px-2 py-0.5 text-muted-foreground">{tally.same} {copy.results.same}</span>
            </span>}
          </div>
          <QueryState query={learned}>
            {records.length === 0 ? <p className="text-sm text-muted-foreground">{copy.results.empty}</p> : (
              <ul className="flex flex-col gap-3">{records.map((r) => <LearningCard key={r.id} record={r} />)}</ul>
            )}
          </QueryState>
          {ideas && <p className="mt-4 text-xs text-muted-foreground">{copy.results.goesTo}</p>}
          {/* What each topic drew: the results' own reading (owner 2026-12-11), no longer on Bilgi bankası. */}
          <div className="mt-5"><Learned /></div>
        </section>
        <aside className="flex min-w-0 flex-col gap-6 self-start">
          {canWork && <Reviews onOpen={(id) => setQuery({ rapor: id })} />}
          {canWork && <SiteVisits />}
          <section className="min-w-0 rounded-lg border border-border bg-surface p-4 shadow-xs">
          <h2 className="mb-3 text-sm font-semibold">{copy.results.measured}</h2>
          {measured.isLoading ? <Skeleton className="h-16 w-full" /> : (measured.data?.records.length ?? 0) === 0 ? <p className="text-sm text-muted-foreground">{copy.results.noMeasured}</p> : (
            <ul className="flex flex-col gap-2 text-sm">
              {measured.data!.records.map((r) => (
                <li key={r.id} className="border-l-2 border-border pl-3">
                  <span className="block text-xs text-muted-foreground">{dateWords(r.created_at)}</span>
                  <span className="[overflow-wrap:anywhere]">{named.get(`post:${r.data.publication_id}`) || r.title}</span>
                  {(r.data.publication_id ? counts(r) : r.summary) && <span className="block text-xs text-muted-foreground">{r.data.publication_id ? counts(r) : r.summary}</span>}
                </li>
              ))}
            </ul>
          )}
          </section>
        </aside>
      </div>
    </Frame>
  );
}

