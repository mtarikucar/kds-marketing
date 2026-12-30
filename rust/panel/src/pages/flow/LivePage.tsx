import type { ReactNode } from 'react';
import { keepPreviousData, useQuery } from '@tanstack/react-query';
import { ArrowRight, Ban, Bot, Check, Hand, Layers, X, type LucideIcon } from 'lucide-react';
import { Link, useSearchParams } from 'react-router-dom';
import { getFlowLive, type FlowLive, type LiveEvent, type LiveTopic } from '@/api/flow';
import { useSession } from '@/auth/useSession';
import { QueryState } from '@/components/QueryState';
import { Badge, PageHeader } from '@/components/ui';
import { cn } from '@/components/ui/cn';
import { MODULE_ICONS } from '@/layout/place';
import { isOutside, portNode, useFlowGraph, useKindWords } from '@/lib/flow';
import { formatNumber, formatRelative, formatWhen } from '@/lib/format';
import { useFlowCopy } from './copy';
import { JobRow, useEndName } from './Jobs';

/** How often the flow is read again. */
const EVERY_MS = 5_000;
/** An event this young stands out. */
const FRESH_MS = 15_000;

const iconOf = (id: string): LucideIcon => MODULE_ICONS[id] ?? (isOutside(id) ? Bot : Layers);
const quiet = 'text-xs text-muted-foreground';
const focusable = 'rounded focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring';

/** The flow as it runs: what is written to each topic and who takes it, who is at work, what is still going on. */
export function LivePage() {
  const copy = useFlowCopy();
  const words = useKindWords();
  const nameOf = useEndName();
  const graph = useFlowGraph().data;
  const workspaceId = useSession().data?.current_workspace;
  const [params, setParams] = useSearchParams();
  const topic = params.get('topic'), module = params.get('module');
  const live = useQuery({
    queryKey: ['flow-live', workspaceId, topic, module], queryFn: () => getFlowLive({ topic, module }),
    enabled: !!workspaceId, refetchInterval: EVERY_MS, placeholderData: keepPreviousData,
  });
  // The topics stay listed while one of them is followed; that one is read as often as the rest.
  const all = useQuery({
    queryKey: ['flow-live', workspaceId, null, module], queryFn: () => getFlowLive({ topic: null, module }),
    enabled: !!workspaceId && !!topic, refetchInterval: 6 * EVERY_MS, placeholderData: keepPreviousData,
  });
  const keep = (key: 'topic' | 'module', to: string | null) => setParams(now => { const next = new URLSearchParams(now); if (to) next.set(key, to); else next.delete(key); return next; }, { replace: true });
  const chip = (key: 'topic' | 'module', label: string) => <button type="button" aria-label={copy('unfollow', label)} title={copy('unfollow', label)} onClick={() => keep(key, null)}
    className="inline-flex h-8 items-center gap-1.5 rounded-full border border-primary/40 bg-primary/5 px-3 text-sm font-medium hover:border-primary focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring">{label}<X className="h-3.5 w-3.5" aria-hidden="true" /></button>;
  const data = live.data;
  const topics = topic && all.data ? all.data.topics.map(row => data?.topics.find(t => t.topic === row.topic) ?? row) : data?.topics ?? [];
  // What was taken out since is named, and not followed.
  const there = (id: string) => !!portNode(graph, id)?.installed;
  return <>
    <PageHeader title={copy('live')} up={{ name: copy('title'), to: '/' }}
      actions={(topic || module) && <>{module && chip('module', nameOf(module))}{topic && chip('topic', words.name(topic))}</>} />
    <QueryState query={live} keepOnError>{data && <div className="grid min-w-0 items-start gap-5 lg:grid-cols-[17rem_minmax(0,1fr)] xl:grid-cols-[17rem_minmax(0,1fr)_19rem]">
      <Panel title={copy('topicList')} className="max-lg:order-2">
        {!topics.length && <p className="text-sm text-muted-foreground">{copy('noTopics')}</p>}
        <ul aria-label={copy('topicList')} className="flex flex-col">{topics.map(row => <TopicRow key={row.topic} row={row} now={data.at} on={row.topic === topic} nameOf={nameOf} onPick={() => keep('topic', row.topic === topic ? null : row.topic)} />)}</ul>
      </Panel>
      <section aria-label={copy('stream')} className="min-w-0 rounded-xl border border-border bg-surface shadow-xs max-lg:order-1 lg:row-span-2 xl:row-span-1">
        <div className="flex items-center gap-2.5 border-b border-border px-4 py-3">
          <span aria-hidden="true" className="relative flex h-2.5 w-2.5">{!live.isError && <span className="absolute inset-0 rounded-full bg-success opacity-60 motion-safe:animate-ping" />}<span className={cn('relative h-2.5 w-2.5 rounded-full', live.isError ? 'bg-muted-foreground' : 'bg-success')} /></span>
          <h2 className="font-display text-h3 font-semibold">{copy('stream')}</h2>
        </div>
        {data.events.length ? <ol aria-label={copy('stream')} className="max-lg:max-h-[70vh] max-lg:overflow-y-auto divide-y divide-border">{data.events.map(e => <EventRow key={`${e.happened}:${e.module_id}:${e.record_id}`} event={e} now={data.at} nameOf={nameOf} onTopic={topics.some(t => t.topic === e.topic) ? () => keep('topic', e.topic) : undefined} onModule={there(e.module_id) ? () => keep('module', e.module_id) : undefined} />)}</ol>
          : <p className="px-4 py-10 text-center text-sm text-muted-foreground">{copy('streamEmpty')}</p>}
      </section>
      <Panel title={copy('atWork')} className="max-lg:order-3"><AtWork data={data} nameOf={nameOf} onModule={id => keep('module', id)} /></Panel>
    </div>}</QueryState>
  </>;
}

function Panel({ title, className, children }: { title: string; className?: string; children: ReactNode }) {
  return <section className={cn('min-w-0', className)}><h2 className="mb-2 text-sm font-medium text-muted-foreground">{title}</h2>{children}</section>;
}

/** The marks of who stands on one side of a topic, the rest counted. */
function Marks({ ids, nameOf }: { ids: string[]; nameOf: (id: string) => string }) {
  if (!ids.length) return <span aria-hidden="true">–</span>;
  return <span className="inline-flex items-center gap-1">{ids.slice(0, 4).map(id => { const I = iconOf(id); return <I key={id} className="h-3.5 w-3.5" role="img" aria-label={nameOf(id)} />; })}{ids.length > 4 && `+${ids.length - 4}`}</span>;
}

function TopicRow({ row, now, on, nameOf, onPick }: { row: LiveTopic; now: string; on: boolean; nameOf: (id: string) => string; onPick: () => void }) {
  const copy = useFlowCopy();
  const words = useKindWords();
  const writers = row.writers.map(w => w.module_id), listeners = row.listeners.map(l => l.module_id);
  const names = (ids: string[]) => ids.map(nameOf).join(', ') || copy('nobodyYet');
  return <li><button type="button" aria-pressed={on} title={copy('topicLine', names(writers), names(listeners))} onClick={onPick}
    className={cn('grid w-full grid-cols-[minmax(0,1fr)_auto] gap-x-3 gap-y-0.5 rounded-md px-2.5 py-2 text-left hover:bg-surface-muted focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring', on && 'bg-primary/10 hover:bg-primary/10')}>
    <span className={cn('truncate text-sm', row.last_at ? 'font-medium' : 'text-muted-foreground')}>{words.name(row.topic)}</span>
    <span className={cn('text-end tabular-nums', quiet, row.last_hour > 0 && 'font-medium text-success')}>{row.last_hour ? copy('anHour', formatNumber(row.last_hour)) : row.last_at ? formatRelative(row.last_at, new Date(now)) : ''}</span>
    <span className={cn('inline-flex items-center gap-1.5', quiet)}><Marks ids={writers} nameOf={nameOf} /><ArrowRight className="h-3 w-3" aria-hidden="true" /><Marks ids={listeners} nameOf={nameOf} /></span>
    <span className={cn('text-end tabular-nums', quiet)}>{row.waiting ? copy('waitN', formatNumber(row.waiting)) : ''}</span>
  </button></li>;
}

const DID = {
  written: { Icon: ArrowRight, tone: 'text-primary' }, given: { Icon: Hand, tone: 'text-primary' },
  used: { Icon: Check, tone: 'text-success' }, skipped: { Icon: Ban, tone: 'text-muted-foreground' },
} as const;

/** One thing that happened, drawn the way it went: a module to a topic, or a topic to the one who took it. */
function EventRow({ event: e, now, nameOf, onTopic, onModule }: { event: LiveEvent; now: string; nameOf: (id: string) => string; onTopic?: () => void; onModule?: () => void }) {
  const copy = useFlowCopy();
  const words = useKindWords();
  const { Icon, tone } = DID[e.happened];
  const Mark = iconOf(e.module_id);
  const who = <button type="button" disabled={!onModule} onClick={onModule} className={cn('inline-flex min-w-0 items-center gap-1.5 font-medium enabled:hover:underline', focusable)}><Mark className="h-4 w-4 shrink-0 text-muted-foreground" aria-hidden="true" /><span className="truncate">{nameOf(e.module_id)}</span></button>;
  const topic = <button type="button" disabled={!onTopic} onClick={onTopic} className="shrink-0 rounded-full border border-border bg-surface-muted px-2 text-xs leading-5 enabled:hover:border-primary focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring">{words.name(e.topic)}</button>;
  const did = <span className={cn('inline-flex shrink-0 items-center gap-1 text-xs', tone)}><Icon className="h-3.5 w-3.5" aria-hidden="true" />{copy(`did_${e.happened}`)}</span>;
  const inside = e.link?.startsWith('/') && !e.link.startsWith('//') ? e.link : null;
  return <li className={cn('flex gap-3 px-4 py-2.5', new Date(now).getTime() - new Date(e.at).getTime() < FRESH_MS && 'bg-primary/5', e.happened === 'skipped' && 'text-muted-foreground')}>
    <time dateTime={e.at} className={cn('w-12 shrink-0 pt-0.5 tabular-nums', quiet)}>{formatWhen(e.at, new Date(now))}</time>
    <div className="min-w-0 flex-1">
      <div className="flex min-w-0 flex-wrap items-center gap-x-2 gap-y-1 text-sm">{e.happened === 'written' ? <>{who}{did}{topic}</> : <>{topic}{did}{who}</>}</div>
      <p className="mt-0.5 truncate text-sm text-muted-foreground" title={e.title}>{inside ? <Link to={inside} className={cn('hover:text-foreground hover:underline', focusable)}>{e.title}</Link> : e.title}</p>
      {(e.from || e.note) && <p className={cn('truncate', quiet)} title={e.note || undefined}>{[e.from && copy('fromWhom', nameOf(e.from)), e.note].filter(Boolean).join(' · ')}</p>}
    </div>
  </li>;
}

/** The agents of the last hour, each with where it worked, and the jobs still going on. */
function AtWork({ data, nameOf, onModule }: { data: FlowLive; nameOf: (id: string) => string; onModule: (id: string) => void }) {
  const copy = useFlowCopy();
  if (!data.agents.length && !data.jobs.length) return <p className="text-sm text-muted-foreground">{copy('nobodyAtWork')}</p>;
  const agents = [...new Set(data.agents.map(a => a.agent))];
  return <div className="flex flex-col gap-3">
    {agents.length > 0 && <ul aria-label={copy('atWork')} className="flex flex-col gap-3">{agents.map(id => {
      const rows = data.agents.filter(a => a.agent === id);
      return <li key={id} className="rounded-lg border border-border bg-surface p-3">
        <p className="flex items-center gap-2 text-sm font-medium"><Bot className="h-4 w-4 shrink-0 text-muted-foreground" aria-hidden="true" /><span className="min-w-0 flex-1 truncate">{rows[0]!.name}</span><span className={quiet}>{formatRelative(rows[0]!.last_at, new Date(data.at))}</span></p>
        <ul className="mt-1.5 flex flex-wrap gap-1.5">{rows.flatMap(a => (a.module_id ? [<li key={a.module_id}><button type="button" title={copy('callsN', a.calls)} onClick={() => onModule(a.module_id!)} className={focusable}><Badge size="sm">{nameOf(a.module_id)} · {a.calls}</Badge></button></li>] : []))}</ul>
      </li>;
    })}</ul>}
    {data.jobs.length > 0 && <ul aria-label={copy('jobs')} className="flex flex-col gap-3">{data.jobs.map(j => <JobRow key={j.id} job={j} busy={false} />)}</ul>}
  </div>;
}
