import { useState, type FormEvent, type ReactNode } from 'react';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { useTranslation } from 'react-i18next';
import { Link, useNavigate } from 'react-router-dom';
import { ArrowDownRight, ArrowRight, ArrowUpRight, Lightbulb, Minus, BookText, Settings, Workflow } from 'lucide-react';
import { emitFlowRecord, getFlowRecords, type FlowRecord } from '@/api/flow';
import { brake as brakeWrite } from '@/api/studio';
import { Composer } from '@/pages/posts/Composer';
import { useSession } from '@/auth/useSession';
import { ErrorCallout } from '@/components/ErrorCallout';
import { QueryState } from '@/components/QueryState';
import { Button, cn, Input, PageHeader, Skeleton, Textarea } from '@/components/ui';
import { flowKey, useKindWords } from '@/lib/flow';
import { moduleSettingsPath, useModules } from '@/lib/modules';
import { SpecialDays } from '@/pages/posts/SpecialDays';
import { usePosts } from '@/pages/posts/queries';
import { placeSearch, usePostsPlace } from '@/pages/posts/location';
import { SettingsSheet } from '@/pages/posts/SettingsSheet';
import { Learned } from '@/pages/knowledge/Learned';
import { can, currentMembership } from '@/lib/roles';

const TR = {
  settings: 'Ayarlar', onMap: 'Haritada gör', more: 'Daha fazla göster',
  ideas: {
    title: 'Fikir ve kampanya', subtitle: 'Haftanın içerik ve reklam fikirleri; Stüdyo bunlardan üretir.',
    list: 'Fikirler', empty: 'Henüz fikir yok. Planlayıcı her hafta yenilerini yazar, ya da sağdan kendin ekle.',
    organic: 'Organik', paid: 'Reklam', planned: 'Planlanan gün', fed: 'Neyle besleniyor', fedHint: 'Bilgi bankasından, geçmiş sonuçlardan ve günlük notlardan gelenler.',
    noFeed: 'Henüz bir şey gelmedi.', add: 'Fikir ekle', addTitle: 'Fikir', addBody: 'Ne anlatsın, kime, hangi açıdan', send: 'Stüdyo\'ya gönder', sent: 'Fikir Stüdyo\'ya gitti.',
    toStudio: 'Stüdyo\'da aç',
  },
  results: {
    title: 'Geçmiş sonuçlar', subtitle: 'Paylaşımların ve reklamların ölçülen sonuçları, her birinden öğrenilen.',
    learned: 'Öğrenilenler', empty: 'Henüz ölçülen bir sonuç yok. Paylaşımlar yayınlandıkça burada birikir.',
    up: 'öne çıktı', down: 'geriledi', same: 'yerinde kaldı', chance: 'Seçilme şansı', measured: 'Son ölçümler', noMeasured: 'Henüz ölçüm gelmedi.',
    goesTo: 'Fikir ve kampanyaya gidiyor: bir sonraki haftanın fikirleri buna göre seçilir.',
  },
  daily: {
    title: 'Günlük içerik ajanı', subtitle: 'İçerik ajanının her gün bıraktığı not: bugün ne paylaşılmalı, neye dikkat.',
    list: 'Günlük notlar', empty: 'Henüz not yok. Ajan her gün bir not bırakır, ya da bugünün notunu kendin yaz.',
    write: 'Bugünün notu', noteTitle: 'Başlık', noteBody: 'Bugün ne paylaşılmalı, neye dikkat edilmeli', send: 'Notu bırak', sent: 'Not Fikir ve kampanyaya gitti.',
    goesTo: 'Her not Fikir ve kampanyaya gider.', agent: 'Notu hangi ajan yazsın? Ayarlar\'dan seç.',
  },
};
const EN: typeof TR = {
  settings: 'Settings', onMap: 'See on the map', more: 'Show more',
  ideas: {
    title: 'Ideas and campaigns', subtitle: 'The week\'s content and ad ideas; the Studio makes them.',
    list: 'Ideas', empty: 'No idea yet. The planner writes new ones each week, or add your own on the right.',
    organic: 'Organic', paid: 'Ad', planned: 'Planned day', fed: 'What feeds it', fedHint: 'From the knowledge base, past results and daily notes.',
    noFeed: 'Nothing came yet.', add: 'Add an idea', addTitle: 'Idea', addBody: 'What it says, to whom, from which angle', send: 'Send to the Studio', sent: 'The idea went to the Studio.',
    toStudio: 'Open in the Studio',
  },
  results: {
    title: 'Past results', subtitle: 'Measured results of posts and ads, and what each taught.',
    learned: 'Learned', empty: 'Nothing measured yet. Results gather here as posts go out.',
    up: 'rose', down: 'fell', same: 'held', chance: 'Chance of being picked', measured: 'Latest measurements', noMeasured: 'No measurement yet.',
    goesTo: 'Goes to Ideas and campaigns: next week\'s ideas are picked by it.',
  },
  daily: {
    title: 'Daily content agent', subtitle: 'The note the content agent leaves each day: what to post today, what to watch.',
    list: 'Daily notes', empty: 'No note yet. The agent leaves one each day, or write today\'s yourself.',
    write: 'Today\'s note', noteTitle: 'Title', noteBody: 'What to post today, what to watch', send: 'Leave the note', sent: 'The note went to Ideas and campaigns.',
    goesTo: 'Each note goes to Ideas and campaigns.', agent: 'Which agent writes it? Choose in Settings.',
  },
};
function useCopy() {
  const { i18n } = useTranslation();
  return i18n.language?.startsWith('en') ? EN : TR;
}

function useRecords(moduleId: string, view: 'produced' | 'inbox' | 'received', limit = 50) {
  const workspaceId = useSession().data?.current_workspace;
  return useQuery({
    queryKey: ['flow-records', workspaceId, moduleId, view, limit],
    queryFn: () => getFlowRecords(moduleId, view, limit),
    enabled: !!workspaceId,
    refetchInterval: 30_000,
  });
}

function useCanWork() {
  const session = useSession();
  return currentMembership(session.data)?.workspace_status === 'active' && can(session.data, 'flow.work');
}

function Frame({ id, fallback, children }: { id: string; fallback: { title: string; subtitle: string }; children: ReactNode }) {
  const copy = useCopy();
  const modules = useModules();
  const blueprint = modules.data?.modules.find((m) => m.blueprint.id === id)?.blueprint;
  const actions = (
    <div className="flex items-center gap-2">
      <Button variant="ghost" asChild><Link to="/"><Workflow className="h-4 w-4" aria-hidden="true" /><span className="max-sm:sr-only">{copy.onMap}</span></Link></Button>
      <Button variant="outline" asChild><Link to={moduleSettingsPath(id)}><Settings className="h-4 w-4" aria-hidden="true" /><span className="max-sm:sr-only">{copy.settings}</span></Link></Button>
    </div>
  );
  return (
    <>
      <PageHeader title={blueprint?.name ?? fallback.title} description={blueprint?.description ?? fallback.subtitle} actions={actions} />
      {children}
    </>
  );
}

function dateWords(iso: unknown, language: string, withTime = false): string {
  if (typeof iso !== 'string') return '';
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return '';
  return d.toLocaleDateString(language, { weekday: 'short', day: 'numeric', month: 'short', ...(withTime ? { hour: '2-digit', minute: '2-digit' } : {}) });
}

/** A small form that puts a record down as this module's own output, for its consumers. */
function WriteRecord({ moduleId, kind, title, titleLabel, bodyLabel, send, sent, defaultTitle = '', before }: {
  moduleId: string; kind: string; title: string; titleLabel: string; bodyLabel: string; send: string; sent: string; defaultTitle?: string;
  /** Done first, the record after it: the idea's production in the Studio. */
  before?: (title: string, body: string) => Promise<unknown>;
}) {
  const workspaceId = useSession().data?.current_workspace;
  const client = useQueryClient();
  const [head, setHead] = useState(defaultTitle);
  const [body, setBody] = useState('');
  const [done, setDone] = useState(false);
  const write = useMutation({
    mutationFn: async () => { if (before) await before(head.trim(), body.trim()); return emitFlowRecord({ module_id: moduleId, kind, request_key: crypto.randomUUID(), title: head.trim(), summary: body.trim() }); },
    onSuccess: async () => {
      setHead(defaultTitle); setBody(''); setDone(true);
      await Promise.all([client.invalidateQueries({ queryKey: ['flow-records', workspaceId] }), client.invalidateQueries({ queryKey: flowKey(workspaceId) })]);
    },
  });
  const submit = (e: FormEvent) => { e.preventDefault(); setDone(false); if (head.trim()) write.mutate(); };
  return (
    <form onSubmit={submit} className="flex flex-col gap-2 rounded-2xl border border-border bg-surface p-4">
      <h2 className="text-sm font-semibold">{title}</h2>
      <label className="text-xs text-muted-foreground" htmlFor={`${moduleId}-head`}>{titleLabel}</label>
      <Input id={`${moduleId}-head`} value={head} onChange={(e) => setHead(e.target.value)} maxLength={200} />
      <label className="text-xs text-muted-foreground" htmlFor={`${moduleId}-body`}>{bodyLabel}</label>
      <Textarea id={`${moduleId}-body`} value={body} onChange={(e) => setBody(e.target.value)} rows={4} maxLength={4000} />
      <ErrorCallout error={write.error} />
      {done && <p role="status" className="text-xs text-success">{sent}</p>}
      <Button type="submit" size="sm" className="self-end" loading={write.isPending} disabled={!head.trim()}>{send}</Button>
    </form>
  );
}

// --- Fikir ve kampanya ------------------------------------------------------------------------

function IdeaCard({ record }: { record: FlowRecord }) {
  const copy = useCopy();
  const { i18n } = useTranslation();
  const lane = record.data.lane === 'paid' ? 'paid' : 'organic';
  const day = dateWords(record.data.scheduled_at, i18n.language);
  const channel = typeof record.data.channel === 'string' ? record.data.channel : '';
  return (
    <li className="flex flex-col gap-2 rounded-xl border border-border bg-surface p-4">
      <div className="flex flex-wrap items-center gap-2 text-xs">
        <span className={cn('rounded-full px-2 py-0.5 font-semibold', lane === 'paid' ? 'bg-primary/10 text-primary' : 'bg-success-subtle text-success')}>{lane === 'paid' ? copy.ideas.paid : copy.ideas.organic}</span>
        {channel && <span className="rounded bg-surface-muted px-1.5 py-0.5 font-medium">{channel}</span>}
        {day && <span className="text-muted-foreground">{copy.ideas.planned}: {day}</span>}
      </div>
      <p className="font-medium [overflow-wrap:anywhere]">{record.title}</p>
      {record.summary && <p className="text-sm text-muted-foreground [overflow-wrap:anywhere]">{record.summary}</p>}
      <Button asChild size="sm" variant="ghost" className="self-start"><Link to="/content">{copy.ideas.toStudio}<ArrowRight className="h-3.5 w-3.5" aria-hidden="true" /></Link></Button>
    </li>
  );
}

export function IdeasScreen() {
  const copy = useCopy();
  const words = useKindWords();
  const { i18n } = useTranslation();
  const ideas = useRecords('ideas', 'produced');
  const feed = useRecords('ideas', 'received', 20);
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
  const composer = first?.composer;
  const incoming = [...(waiting.data?.records ?? []), ...(feed.data?.records ?? [])];
  const seen = new Set<string>();
  const fed = incoming.filter((r) => (seen.has(r.id) ? false : (seen.add(r.id), true))).slice(0, 12);
  return (
    <Frame id="ideas" fallback={copy.ideas}>
      <div className="grid min-w-0 gap-6 lg:grid-cols-[minmax(0,1fr)_340px]">
        <section aria-labelledby="ideas-list" className="min-w-0">
          {first && <div className="mb-5"><SpecialDays days={first.days} more={first.days_more} onMore={() => go(daysPlace)} /></div>}
          <h2 id="ideas-list" className="mb-3 flex items-center gap-2 text-sm font-semibold"><Lightbulb aria-hidden="true" className="h-4 w-4 text-warning" />{copy.ideas.list}</h2>
          <QueryState query={ideas}>
            {(ideas.data?.records.length ?? 0) === 0 ? <p className="text-sm text-muted-foreground">{copy.ideas.empty}</p> : (
              <ul className="grid gap-3 sm:grid-cols-2">{ideas.data!.records.map((r) => <IdeaCard key={r.id} record={r} />)}</ul>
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
              onCreated={(row) => {
                const done = () => client.invalidateQueries({ queryKey: ['flow-records', workspaceId, 'ideas'] });
                if (canWork) void emitFlowRecord({ module_id: 'ideas', kind: 'idea', request_key: `post:${row.id}`, title: row.title || copy.ideas.add }).then(done, done);
                else void done();
              }}
            />
          ) : canWork && <WriteRecord moduleId="ideas" kind="idea" title={copy.ideas.add} titleLabel={copy.ideas.addTitle} bodyLabel={copy.ideas.addBody} send={copy.ideas.send} sent={copy.ideas.sent} />}
          <section className="rounded-2xl border border-border bg-surface p-4">
            <h2 className="text-sm font-semibold">{copy.ideas.fed}</h2>
            <p className="mb-3 text-xs text-muted-foreground">{copy.ideas.fedHint}</p>
            {feed.isLoading || waiting.isLoading ? <Skeleton className="h-16 w-full" /> : fed.length === 0 ? <p className="text-sm text-muted-foreground">{copy.ideas.noFeed}</p> : (
              <ul className="flex flex-col gap-2 text-sm">
                {fed.map((r) => (
                  <li key={r.id} className="border-l-2 border-border pl-3">
                    <span className="block text-xs text-muted-foreground">{words.name(r.kind)} · {dateWords(r.created_at, i18n.language)}</span>
                    <span className="[overflow-wrap:anywhere]">{r.title}</span>
                  </li>
                ))}
              </ul>
            )}
          </section>
        </aside>
      </div>
      {place.settings && <SettingsSheet place={place} go={go} brake={first?.brake ?? null} scope="ideas" />}
    </Frame>
  );
}

// --- Geçmiş sonuçlar --------------------------------------------------------------------------

function num(v: unknown): number | null { return typeof v === 'number' && Number.isFinite(v) ? v : null; }

function LearningCard({ record }: { record: FlowRecord }) {
  const copy = useCopy();
  const { i18n } = useTranslation();
  const before = num(record.data.weight_before);
  const after = num(record.data.weight_after);
  const move = before == null || after == null ? 0 : after - before;
  const dir = Math.abs(move) < 0.005 ? 'same' : move > 0 ? 'up' : 'down';
  const Icon = dir === 'up' ? ArrowUpRight : dir === 'down' ? ArrowDownRight : Minus;
  const metrics = record.data.metrics && typeof record.data.metrics === 'object' ? Object.entries(record.data.metrics as Record<string, unknown>).filter(([, v]) => typeof v === 'number').slice(0, 4) : [];
  const pct = (v: number | null) => (v == null ? '—' : `%${Math.round(v * 100)}`);
  return (
    <li className="flex gap-3 rounded-xl border border-border bg-surface p-4">
      <span className={cn('flex h-9 w-9 shrink-0 items-center justify-center rounded-full', dir === 'up' ? 'bg-success-subtle text-success' : dir === 'down' ? 'bg-danger-subtle text-danger' : 'bg-surface-muted text-muted-foreground')}>
        <Icon aria-hidden="true" className="h-5 w-5" />
      </span>
      <div className="min-w-0 flex-1">
        <p className="font-medium [overflow-wrap:anywhere]">{record.title}</p>
        <p className="mt-0.5 text-xs text-muted-foreground">{dateWords(record.created_at, i18n.language, true)}</p>
        {(before != null || after != null) && <p className="mt-2 text-sm">{copy.results.chance}: {pct(before)} → <strong>{pct(after)}</strong> ({copy.results[dir]})</p>}
        {metrics.length > 0 && (
          <dl className="mt-2 flex flex-wrap gap-x-4 gap-y-1 text-xs text-muted-foreground">
            {metrics.map(([k, v]) => <div key={k} className="flex gap-1"><dt>{k}</dt><dd className="font-semibold text-foreground">{String(v)}</dd></div>)}
          </dl>
        )}
      </div>
    </li>
  );
}

export function ResultsScreen() {
  const copy = useCopy();
  const { i18n } = useTranslation();
  const learned = useRecords('results', 'produced');
  const measured = useRecords('results', 'received', 20);
  const records = learned.data?.records ?? [];
  const tally = records.reduce((acc, r) => {
    const b = num(r.data.weight_before); const a = num(r.data.weight_after);
    const m = b == null || a == null ? 0 : a - b;
    if (Math.abs(m) < 0.005) acc.same += 1; else if (m > 0) acc.up += 1; else acc.down += 1;
    return acc;
  }, { up: 0, down: 0, same: 0 });
  return (
    <Frame id="results" fallback={copy.results}>
      <div className="grid min-w-0 gap-6 lg:grid-cols-[minmax(0,1fr)_320px]">
        <section aria-labelledby="results-learned" className="min-w-0">
          <div className="mb-3 flex flex-wrap items-center gap-3">
            <h2 id="results-learned" className="text-sm font-semibold">{copy.results.learned}</h2>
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
          <p className="mt-4 text-xs text-muted-foreground">{copy.results.goesTo}</p>
          {/* What each topic drew: the results' own reading (owner 2026-12-11), no longer on Bilgi bankası. */}
          <div className="mt-5"><Learned /></div>
        </section>
        <aside className="min-w-0 rounded-2xl border border-border bg-surface p-4">
          <h2 className="mb-3 text-sm font-semibold">{copy.results.measured}</h2>
          {measured.isLoading ? <Skeleton className="h-16 w-full" /> : (measured.data?.records.length ?? 0) === 0 ? <p className="text-sm text-muted-foreground">{copy.results.noMeasured}</p> : (
            <ul className="flex flex-col gap-2 text-sm">
              {measured.data!.records.map((r) => (
                <li key={r.id} className="border-l-2 border-border pl-3">
                  <span className="block text-xs text-muted-foreground">{dateWords(r.created_at, i18n.language)}</span>
                  <span className="[overflow-wrap:anywhere]">{r.title}</span>
                  {r.summary && <span className="block text-xs text-muted-foreground">{r.summary}</span>}
                </li>
              ))}
            </ul>
          )}
        </aside>
      </div>
    </Frame>
  );
}

// --- Günlük içerik ajanı ----------------------------------------------------------------------

export function DailyScreen() {
  const copy = useCopy();
  const { i18n } = useTranslation();
  const notes = useRecords('daily', 'produced');
  const canWork = useCanWork();
  const today = new Date().toLocaleDateString(i18n.language, { day: 'numeric', month: 'long' });
  return (
    <Frame id="daily" fallback={copy.daily}>
      <div className="grid min-w-0 gap-6 lg:grid-cols-[minmax(0,1fr)_340px]">
        <section aria-labelledby="daily-notes" className="min-w-0">
          <h2 id="daily-notes" className="mb-3 flex items-center gap-2 text-sm font-semibold"><BookText aria-hidden="true" className="h-4 w-4" />{copy.daily.list}</h2>
          <QueryState query={notes}>
            {(notes.data?.records.length ?? 0) === 0 ? <p className="text-sm text-muted-foreground">{copy.daily.empty}</p> : (
              <ol className="relative flex flex-col gap-4 border-l border-border pl-5">
                {notes.data!.records.map((r) => (
                  <li key={r.id} className="relative">
                    <span className="absolute -left-[1.6rem] top-1.5 h-2.5 w-2.5 rounded-full bg-primary" aria-hidden="true" />
                    <p className="text-xs font-semibold text-muted-foreground">{dateWords(r.created_at, i18n.language, true)}</p>
                    <div className="mt-1 rounded-xl border border-border bg-surface p-4">
                      <p className="font-medium [overflow-wrap:anywhere]">{r.title}</p>
                      {r.summary && <p className="mt-1 whitespace-pre-line text-sm text-muted-foreground [overflow-wrap:anywhere]">{r.summary}</p>}
                    </div>
                  </li>
                ))}
              </ol>
            )}
          </QueryState>
        </section>
        <aside className="flex min-w-0 flex-col gap-4">
          {canWork && <WriteRecord moduleId="daily" kind="brief" title={copy.daily.write} titleLabel={copy.daily.noteTitle} bodyLabel={copy.daily.noteBody} send={copy.daily.send} sent={copy.daily.sent} defaultTitle={today} />}
          <p className="text-xs text-muted-foreground">{copy.daily.goesTo} <Link className="underline" to={moduleSettingsPath('daily')}>{copy.daily.agent}</Link></p>
        </aside>
      </div>
    </Frame>
  );
}
