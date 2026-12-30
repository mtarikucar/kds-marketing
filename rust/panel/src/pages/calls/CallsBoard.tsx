import { useEffect, useState, type ReactNode } from 'react';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { ArrowDownLeft, ArrowUpRight, Ear, MessageSquareText, Pause, PhoneForwarded, TrendingDown, Users } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { Link } from 'react-router-dom';
import { getCallBoard, getCallMeasures, getCallPolicy, monitorCall, takeCallOver, whisperCall, type CallBoard, type CallMeasures, type MeasureSlice } from '@/api/calls';
import { QueryState } from '@/components/QueryState';
import { Badge, Button, IconButton, Input, SegmentedControl, Skeleton, cn, toast, SideScroll } from '@/components/ui';
import { errorMessage } from '@/lib/errors';
import { formatNumber } from '@/lib/format';
import { POLICY_KEY } from './CallsDesk';
import { STATE_TONE } from './CallsQueues';

export const BOARD_KEY = ['calls', 'board'] as const;
export const MEASURES_KEY = ['calls', 'measures'] as const;
const PERIODS = [1, 7, 30, 90] as const;
type Period = (typeof PERIODS)[number];

/** `m:ss`, or `h:mm:ss` past the hour. */
export function clock(seconds: number): string {
  const s = Math.max(0, Math.floor(seconds));
  const two = (n: number) => String(n).padStart(2, '0');
  const h = Math.floor(s / 3600);
  return h > 0 ? `${h}:${two(Math.floor((s % 3600) / 60))}:${two(s % 60)}` : `${Math.floor(s / 60)}:${two(s % 60)}`;
}

/** Seconds since the board was read, so the clocks run between two reads. */
function useTick(at: string): (since: string) => number {
  const [read, setRead] = useState(() => ({ at, local: Date.now() }));
  const [now, setNow] = useState(() => Date.now());
  if (read.at !== at) setRead({ at, local: Date.now() });
  useEffect(() => {
    const timer = window.setInterval(() => setNow(Date.now()), 1000);
    return () => window.clearInterval(timer);
  }, []);
  const passed = Math.max(0, now - read.local);
  return (since) => (new Date(read.at).getTime() + passed - new Date(since).getTime()) / 1000;
}

/** What a supervisor does on a live call: hear it on their own phone, whisper to its agent, take it over. */
function Supervise({ call, extension }: { call: CallBoard['live'][number]; extension: string | null }) {
  const { t } = useTranslation();
  const client = useQueryClient();
  const [open, setOpen] = useState(false);
  const [note, setNote] = useState('');
  const act = useMutation({
    mutationFn: (run: () => Promise<unknown>) => run(),
    onSuccess: () => client.invalidateQueries({ queryKey: BOARD_KEY }),
    onError: (err) => toast.error(errorMessage(t, err)),
  });
  const phone = extension ? undefined : t('calls.board.noExtension');
  return (
    <>
      <span className="flex items-center gap-1">
        {call.agent && (
          <>
            <IconButton
              size="sm"
              aria-label={call.monitor ? t('calls.board.stopListening') : t('calls.board.listen')}
              title={call.monitor ? t('calls.board.stopListening') : (phone ?? t('calls.board.listen'))}
              aria-pressed={!!call.monitor}
              disabled={act.isPending || (!call.monitor && !extension)}
              className={cn(call.monitor && (call.monitor.listening ? 'text-success' : 'animate-pulse text-info'))}
              onClick={() => act.mutate(() => monitorCall(call.id, call.monitor ? { end: true } : {}))}
            >
              <Ear className="h-4 w-4" aria-hidden="true" />
            </IconButton>
            <IconButton size="sm" aria-label={t('calls.board.whisper')} title={t('calls.board.whisper')} aria-expanded={open} onClick={() => setOpen(!open)}>
              <MessageSquareText className="h-4 w-4" aria-hidden="true" />
            </IconButton>
          </>
        )}
        <IconButton
          size="sm"
          aria-label={t('calls.board.takeOver')}
          title={phone ?? t('calls.board.takeOver')}
          disabled={act.isPending || !extension}
          onClick={() => act.mutate(() => takeCallOver(call.id))}
        >
          <PhoneForwarded className="h-4 w-4" aria-hidden="true" />
        </IconButton>
      </span>
      {open && (
        <form
          className="flex w-full gap-2"
          onSubmit={(e) => {
            e.preventDefault();
            act.mutate(() => whisperCall(call.id, note.trim()), { onSuccess: () => { setNote(''); setOpen(false); } });
          }}
        >
          <Input autoFocus value={note} maxLength={600} aria-label={t('calls.board.whisperNote')} onChange={(e) => setNote(e.target.value)} />
          <Button type="submit" size="sm" disabled={act.isPending || !note.trim()}>{t('calls.board.send')}</Button>
        </form>
      )}
    </>
  );
}

/** A share drawn as a ring with its number inside. */
function Ring({ share, label }: { share: number; label: string }) {
  const r = 20;
  const length = 2 * Math.PI * r;
  return (
    <svg viewBox="0 0 48 48" className="h-12 w-12 shrink-0" role="img" aria-label={label}>
      <circle cx="24" cy="24" r={r} fill="none" strokeWidth="6" className="stroke-surface-muted" />
      <circle cx="24" cy="24" r={r} fill="none" strokeWidth="6" strokeDasharray={`${(length * share) / 100} ${length}`} transform="rotate(-90 24 24)" className="stroke-success" />
      <text x="24" y="28" textAnchor="middle" className="fill-foreground text-[12px] font-semibold tabular-nums">{Math.round(share)}</text>
    </svg>
  );
}

function Live({ board, canManage }: { board: CallBoard; canManage: boolean }) {
  const { t } = useTranslation();
  const since = useTick(board.at);
  const extension = board.workers.find((w) => w.own)?.extension ?? null;
  const nameOf = (key: string | null) => (key ? (board.workers.find((w) => w.key === key)?.name ?? key) : null);
  return (
    <>
      {board.queues.length > 0 && (
        <ul className="grid gap-3 border-b border-border bg-surface px-5 py-5 sm:grid-cols-2 xl:grid-cols-4" aria-label={t('calls.queues.queues')}>
          {board.queues.map((q) => {
            const closed = q.done + q.dropped;
            const total = closed + q.due + q.later + q.taken;
            return (
              <li key={q.queue} className={cn('flex items-center gap-4 rounded-md border border-border px-4 py-3', !q.active && 'opacity-60')}>
                <Ring share={total ? (closed * 100) / total : 0} label={t('calls.board.finished', { n: closed, total })} />
                <div className="min-w-0">
                  <p className="truncate text-sm font-medium">{q.name}</p>
                  <p className="flex items-baseline gap-2">
                    <span className="font-display text-h2 leading-tight tabular-nums">{q.due}</span>
                    <span className="text-caption text-muted-foreground">
                      {q.due_since ? t('calls.board.waitingLongest', { time: clock(since(q.due_since)) }) : t('calls.board.waiting')}
                    </span>
                  </p>
                </div>
              </li>
            );
          })}
        </ul>
      )}
      <div className="grid border-b border-border bg-surface lg:grid-cols-5">
        <section className="px-5 py-5 lg:col-span-2" aria-label={t('calls.queues.workers')}>
          <h2 className="mb-3 text-sm font-medium">{t('calls.queues.workers')}</h2>
          {board.workers.length === 0 ? (
            <p className="text-sm text-muted-foreground">—</p>
          ) : (
            <ul className="divide-y divide-border">
              {board.workers.map((w) => (
                <li key={w.key} className="flex items-center gap-3 py-2 text-sm">
                  <span className="min-w-0 flex-1">
                    <span className="block truncate font-medium">{w.name ?? w.key}</span>
                    <span className="block truncate text-caption text-muted-foreground">{[t(`calls.queues.kinds.${w.kind}`), ...w.skills].join(' · ')}</span>
                  </span>
                  <Badge size="sm" tone={STATE_TONE[w.state]}>
                    {t(`calls.queues.states.${w.state}`)}
                    {w.state !== 'offline' && <span className="ml-1 tabular-nums">{clock(since(w.since))}</span>}
                  </Badge>
                </li>
              ))}
            </ul>
          )}
        </section>
        <section className="border-t border-border px-5 py-5 lg:col-span-3 lg:border-l lg:border-t-0" aria-label={t('calls.board.live')}>
          <h2 className="mb-3 text-sm font-medium">{t('calls.board.live')}</h2>
          {board.live.length === 0 ? (
            <p className="text-sm text-muted-foreground">{t('calls.board.noLive')}</p>
          ) : (
            <ul className="divide-y divide-border">
              {board.live.map((c) => (
                <li key={c.id} className="flex flex-wrap items-center gap-x-3 gap-y-1 py-2 text-sm">
                  <span className={cn('h-2.5 w-2.5 shrink-0 rounded-full', c.held ? 'bg-warning' : c.answered_at ? 'bg-danger' : 'bg-info')} aria-hidden="true" />
                  {c.direction === 'inbound' ? <ArrowDownLeft className="h-4 w-4 text-muted-foreground" aria-label={t('calls.directions.inbound')} /> : <ArrowUpRight className="h-4 w-4 text-muted-foreground" aria-label={t('calls.directions.outbound')} />}
                  <Link to={`/calls/${encodeURIComponent(c.id)}`} className="min-w-0 flex-1 truncate rounded-sm font-medium underline-offset-4 hover:underline focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring">
                    {c.person_name ?? <span className="tabular-nums">{c.counterpart}</span>}
                  </Link>
                  <span className="truncate text-muted-foreground">{nameOf(c.worker) ?? '—'}</span>
                  {c.held && <Pause className="h-4 w-4 text-warning" aria-label={t('calls.board.held')} />}
                  {c.consult && <Users className="h-4 w-4 text-info" aria-label={t('calls.board.consult')} />}
                  <Badge size="sm" tone={c.answered_at ? 'neutral' : 'info'}>
                    {!c.answered_at && <span className="mr-1">{t(`calls.states.${c.state}`)}</span>}
                    <span className="tabular-nums">{clock(since(c.answered_at ?? c.started_at))}</span>
                  </Badge>
                  {canManage && c.answered_at && <Supervise call={c} extension={extension} />}
                </li>
              ))}
            </ul>
          )}
        </section>
      </div>
    </>
  );
}

/** One number; red with its target beside it when the target was missed. */
function Figure({ label, value, target, missed = false }: { label: string; value: string; target?: string; missed?: boolean }) {
  return (
    <div className="min-w-0 bg-surface px-5 py-4">
      <dt className="text-caption text-muted-foreground">{label}</dt>
      <dd className={cn('mt-1 font-display text-h2 tabular-nums leading-tight', missed && 'text-danger')}>{value}</dd>
      {target && <dd className={cn('mt-1 text-caption tabular-nums', missed ? 'text-danger' : 'text-muted-foreground')}>{target}</dd>}
    </div>
  );
}

function Bars({ title, slices, label }: { title: string; slices: MeasureSlice[]; label: (key: string) => string }) {
  const top = Math.max(1, ...slices.map((s) => s.count));
  if (slices.length === 0) return null;
  return (
    <section className="min-w-0 flex-1 basis-72 px-5 py-5" aria-label={title}>
      <h3 className="mb-3 text-sm font-medium">{title}</h3>
      <ul className="flex flex-col gap-2 text-sm">
        {slices.slice(0, 8).map((s) => (
          <li key={s.key} className="grid grid-cols-[minmax(0,1fr)_minmax(0,1fr)_2.5rem] items-center gap-3">
            <span className="truncate" title={label(s.key)}>{label(s.key)}</span>
            <span className="h-2 rounded-full bg-surface-muted">
              <span className="block h-2 rounded-full bg-primary" style={{ width: `${(s.count * 100) / top}%` }} />
            </span>
            <span className="text-right tabular-nums">{s.count}</span>
          </li>
        ))}
      </ul>
    </section>
  );
}

function Heat({ heat }: { heat: number[][] }) {
  const { t } = useTranslation();
  const top = Math.max(1, ...heat.flat());
  // 2026-12-21 is a Monday.
  const day = (d: number) => new Intl.DateTimeFormat('en-GB', { weekday: 'short', timeZone: 'UTC' }).format(new Date(Date.UTC(2026, 11, 21 + d)));
  return (
    <section className="border-b border-border bg-surface px-5 py-5" aria-label={t('calls.board.heat')}>
      <h3 className="mb-3 text-sm font-medium">{t('calls.board.heat')}</h3>
      <SideScroll label={t('calls.board.heat')}>
        <table className="w-full min-w-[40rem] table-fixed border-separate border-spacing-0.5 text-caption">
          <thead>
            <tr>
              <td className="w-10" />
              {heat[0]?.map((_, h) => <th key={h} scope="col" className="font-normal tabular-nums text-muted-foreground">{h % 3 === 0 ? h : ''}</th>)}
            </tr>
          </thead>
          <tbody>
            {heat.map((row, d) => (
              <tr key={d}>
                <th scope="row" className="w-10 pr-2 text-left font-normal text-muted-foreground">{day(d)}</th>
                {row.map((n, h) => (
                  <td key={h} title={`${day(d)} ${String(h).padStart(2, '0')}:00 · ${n}`} className="h-5 rounded-sm bg-surface-muted p-0">
                    {n > 0 && <span className="block h-5 rounded-sm bg-brand-accent" style={{ opacity: 0.2 + (0.8 * n) / top }}><span className="sr-only">{n}</span></span>}
                  </td>
                ))}
              </tr>
            ))}
          </tbody>
        </table>
      </SideScroll>
    </section>
  );
}

function Measured({ m }: { m: CallMeasures }) {
  const { t } = useTranslation();
  const policy = useQuery({ queryKey: POLICY_KEY, queryFn: getCallPolicy });
  const number = (v: number | null, unit = '') => (v === null ? '—' : unit === '%' ? new Intl.NumberFormat('en-GB', { style: 'percent', maximumFractionDigits: 1 }).format(v / 100) : formatNumber(v) + unit);
  const time = (v: number | null) => (v === null ? '—' : clock(v));
  const missed = (key: string) => m.missed.includes(key);
  const outcome = (key: string) => policy.data?.desk.outcomes.find((o) => o.key === key)?.label ?? t(`calls.outcomes.${key}`, { defaultValue: key });
  const working = m.workers.filter((w) => w.calls > 0 || w.occupancy_percent !== null);
  return (
    <>
      <dl className="grid grid-cols-2 gap-px border-b border-border bg-border sm:grid-cols-3 xl:grid-cols-6">
        <Figure label={t('calls.board.service')} value={number(m.came_in.service_percent, '%')} missed={missed('service')} target={t('calls.board.serviceTarget', { percent: m.targets.service_percent, seconds: m.targets.answer_within_s })} />
        <Figure label={t('calls.board.abandoned')} value={number(m.came_in.abandoned_percent, '%')} missed={missed('abandoned')} target={t('calls.board.abandonedTarget', { percent: m.targets.abandoned_percent })} />
        <Figure label={t('calls.board.answer')} value={time(m.came_in.answer_s)} />
        <Figure label={t('calls.board.handle')} value={time(m.handle_s)} target={m.handle_s === null ? undefined : t('calls.board.handleParts', { talk: time(m.talk_s), wrap: time(m.wrap_s) })} />
        <Figure label={t('calls.board.firstContact')} value={number(m.first_contact_percent, '%')} />
        <Figure label={t('calls.board.csat')} value={m.csat === null ? '—' : `${number(m.csat)} / 5`} missed={missed('csat')} target={t('calls.board.csatTarget', { target: m.targets.csat, n: m.csat_answers })} />
        <Figure label={t('calls.board.quality')} value={number(m.quality)} missed={missed('quality')} target={t('calls.board.qualityTarget', { target: m.targets.quality, n: m.reviewed })} />
        <Figure label={t('calls.board.offered')} value={number(m.came_in.offered)} />
        <Figure label={t('calls.board.answered')} value={number(m.came_in.answered)} />
        <Figure label={t('calls.board.turnedAway')} value={number(m.came_in.turned_away)} />
        <Figure label={t('calls.board.placed')} value={number(m.placed.placed)} />
        <Figure label={t('calls.board.reached')} value={number(m.placed.reached)} />
        <Figure label={t('calls.board.reachedShare')} value={number(m.placed.reached_percent, '%')} />
      </dl>
      <Heat heat={m.heat} />
      {(m.outcomes.length > 0 || m.topics.length > 0) && (
        <div className="flex flex-wrap border-b border-border bg-surface">
          <Bars title={t('calls.columns.outcome')} slices={m.outcomes} label={outcome} />
          <Bars title={t('calls.board.topics')} slices={m.topics} label={(k) => k} />
        </div>
      )}
      {working.length > 0 && (
        <Rows title={t('calls.queues.workers')} heads={[t('calls.board.calls'), t('calls.board.reached'), t('calls.board.handle'), t('calls.board.csat'), t('calls.board.quality'), t('calls.board.occupancy')]}>
          {working.map((w) => (
            <Row key={w.worker} name={m.names[w.worker] ?? w.worker} cells={[number(w.calls), number(w.reached), time(w.handle_s), number(w.csat), number(w.quality), number(w.occupancy_percent, '%')]} />
          ))}
        </Rows>
      )}
      {m.lines.length > 0 && (
        <Rows title={t('calls.board.lines')} heads={[t('calls.board.placed'), t('calls.board.answerRate'), t('calls.board.before'), t('calls.board.short')]}>
          {m.lines.map((l) => (
            <Row
              key={l.capability_id}
              name={
                <span className="inline-flex items-center gap-2">
                  {m.names[l.capability_id] ?? l.capability_id}
                  {l.falling && <Badge size="sm" tone="danger"><TrendingDown className="mr-1 h-3 w-3" aria-hidden="true" />{t('calls.board.falling')}</Badge>}
                </span>
              }
              cells={[number(l.placed), number(l.answered_percent, '%'), number(l.before_percent, '%'), number(l.short_percent, '%')]}
            />
          ))}
        </Rows>
      )}
    </>
  );
}

function Rows({ title, heads, children }: { title: string; heads: string[]; children: ReactNode }) {
  return (
    <section className="border-b border-border bg-surface px-5 py-5" aria-label={title}>
      <SideScroll label={title}>
        <table className="w-full text-sm">
          <thead>
            <tr className="text-caption text-muted-foreground">
              <th scope="col" className="pb-2 text-left font-medium text-foreground">{title}</th>
              {heads.map((h) => <th key={h} scope="col" className="whitespace-nowrap pb-2 pl-4 text-right font-normal">{h}</th>)}
            </tr>
          </thead>
          <tbody className="divide-y divide-border">{children}</tbody>
        </table>
      </SideScroll>
    </section>
  );
}

function Row({ name, cells }: { name: ReactNode; cells: string[] }) {
  return (
    <tr>
      <th scope="row" className="py-2 text-left font-normal">{name}</th>
      {cells.map((c, i) => <td key={i} className="whitespace-nowrap py-2 pl-4 text-right tabular-nums">{c}</td>)}
    </tr>
  );
}

/** The supervisor's board: the calls right now and, for a manager, how a period went. */
export function CallsBoardView({ canManage }: { canManage: boolean }) {
  const { t } = useTranslation();
  const [days, setDays] = useState<Period>(7);
  const board = useQuery({ queryKey: BOARD_KEY, queryFn: getCallBoard, refetchInterval: (q) => (q.state.data?.live.length ? 5_000 : 15_000) });
  const measures = useQuery({ queryKey: [...MEASURES_KEY, days], queryFn: () => getCallMeasures(days), enabled: canManage, refetchInterval: 60_000 });
  return (
    <>
      <QueryState query={board}>{board.data && <Live board={board.data} canManage={canManage} />}</QueryState>
      {canManage && (
        <>
          <div className="flex flex-wrap items-center justify-between gap-3 border-b border-border bg-surface px-5 py-4">
            <h2 className="text-sm font-medium">{t('calls.board.measures')}</h2>
            <SegmentedControl
              aria-label={t('calls.board.period')}
              value={String(days)}
              onChange={(v) => setDays(Number(v) as Period)}
              options={PERIODS.map((d) => ({ value: String(d), label: d === 1 ? t('calls.board.today') : t('calls.board.days', { n: d }) }))}
            />
          </div>
          {measures.isPending ? <Skeleton className="h-40 w-full" /> : <QueryState query={measures}>{measures.data && <Measured m={measures.data} />}</QueryState>}
        </>
      )}
    </>
  );
}
