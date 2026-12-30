import { KeepForm } from '@/lib/keepForm';
import { useState, type FormEvent, type KeyboardEvent } from 'react';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { useTranslation } from 'react-i18next';
import { ArrowRight, FlaskConical, Plus, Trash2, X } from 'lucide-react';
import {
  INBOUND_TARGETS,
  getCallPolicy,
  listInboundCalls,
  setCallInbound,
  tryInboundRoute,
  type CallQueue,
  type Inbound,
  type InboundCall,
  type InboundReason,
  type InboundRoute,
  type InboundStep,
  type InboundTarget,
  type InboundTargetKind,
} from '@/api/calls';
import { QueryState } from '@/components/QueryState';
import { Badge, Button, Field, IconButton, Input, Switch, Tag, toast } from '@/components/ui';
import { errorMessage } from '@/lib/errors';
import { formatDateTime } from '@/lib/format';
import { selectClass } from '../InboxShared';
import { POLICY_KEY } from './CallsDesk';
import { SCREEN_REFRESH_MS } from '@/lib/refresh';

export const INBOUND_KEY = ['calls', 'inbound'] as const;

const DAYS = [1, 2, 3, 4, 5, 6, 7] as const;
const MENU_KEYS = ['1', '2', '3', '4', '5', '6', '7', '8', '9', '0', '*', '#'] as const;
const MAX_RANGES = 2;

type Range = { from: string; to: string };
export type Week = Record<number, Range[]>;

/** The stored hours as a week: each day with its own ranges (`24:00` shown as midnight). */
export function weekOf(hours: Inbound['hours']): Week {
  const week: Week = Object.fromEntries(DAYS.map((d) => [d, []]));
  for (const h of hours) {
    for (const d of h.days) week[d]?.push({ from: h.from, to: h.to === '24:00' ? '00:00' : h.to });
  }
  return week;
}

/** A week as the hours the server keeps: the days that share a range are one entry. */
export function hoursOf(week: Week): Inbound['hours'] {
  const byRange = new Map<string, number[]>();
  for (const d of DAYS) {
    for (const r of week[d] ?? []) {
      if (!r.from || !r.to) continue;
      const key = `${r.from}|${r.to === '00:00' ? '24:00' : r.to}`;
      byRange.set(key, [...(byRange.get(key) ?? []), d]);
    }
  }
  return [...byRange.entries()].map(([key, days]) => {
    const [from = '', to = ''] = key.split('|');
    return { days, from, to };
  });
}

function zones(current: string): string[] {
  const intl = Intl as unknown as { supportedValuesOf?: (key: string) => string[] };
  const all = intl.supportedValuesOf?.('timeZone') ?? [];
  return all.includes(current) ? all : [current, ...all];
}

function dayName(day: number): string {
  // 2024-01-01 is a Monday.
  return new Intl.DateTimeFormat('en-GB', { weekday: 'short', timeZone: 'UTC' }).format(new Date(Date.UTC(2024, 0, day)));
}

const REASON_TONE: Record<InboundReason, 'success' | 'primary' | 'warning' | 'neutral' | 'danger'> = {
  menu: 'primary',
  known: 'success',
  otherwise: 'neutral',
  closed: 'warning',
  holiday: 'warning',
  overflow: 'warning',
  blocked: 'danger',
};

/** Where a call went, in a few words: the kind and its code, number or skill. */
function TargetTag({ to, extension }: { to: InboundTarget; extension?: string }) {
  const { t } = useTranslation();
  const detail = to.kind === 'line' ? to.code : to.kind === 'number' ? to.to : to.kind === 'worker' ? (extension ?? to.skill) : undefined;
  return <Tag size="sm" label={detail ? `${t(`calls.inbound.targets.${to.kind}`)} · ${detail}` : t(`calls.inbound.targets.${to.kind}`)} />;
}

function targetOf(kind: InboundTargetKind, before: InboundTarget): InboundTarget {
  if (kind === before.kind) return before;
  if (kind === 'line') return { kind, code: '' };
  if (kind === 'number') return { kind, to: '+' };
  return { kind } as InboundTarget;
}

/** One step: where the call goes and what is read first. */
function StepEditor({ name, step, onChange, disabled }: { name: string; step: InboundStep; onChange: (step: InboundStep) => void; disabled: boolean }) {
  const { t } = useTranslation();
  const to = step.to;
  const set = (next: InboundTarget) => onChange({ ...step, to: next });
  return (
    <div className="flex min-w-0 flex-1 basis-64 flex-wrap items-center gap-2" role="group" aria-label={name}>
      <span className="w-40 shrink-0"><select className={selectClass} aria-label={t('calls.inbound.targetOf', { name })} disabled={disabled} value={to.kind} onChange={(e) => set(targetOf(e.target.value as InboundTargetKind, to))}>
        {INBOUND_TARGETS.map((k) => (
          <option key={k} value={k}>{t(`calls.inbound.targets.${k}`)}</option>
        ))}
      </select></span>
      {to.kind === 'line' && <Input className="h-9 w-28" required maxLength={40} disabled={disabled} aria-label={t('calls.inbound.codeOf', { name })} placeholder={t('calls.inbound.code')} value={to.code} onChange={(e) => set({ kind: 'line', code: e.target.value })} />}
      {to.kind === 'number' && <Input className="h-9 w-40" required type="tel" pattern="\+[1-9][0-9]{6,14}" disabled={disabled} aria-label={t('calls.inbound.numberOf', { name })} placeholder="+905…" value={to.to} onChange={(e) => set({ kind: 'number', to: e.target.value.replace(/[^+0-9]/g, '') })} />}
      {to.kind === 'worker' && <Input className="h-9 w-32" maxLength={40} pattern="[a-z][a-z0-9_]*" disabled={disabled} aria-label={t('calls.inbound.skillOf', { name })} placeholder={t('calls.queues.skill')} value={to.skill ?? ''} onChange={(e) => set(e.target.value ? { kind: 'worker', skill: e.target.value } : { kind: 'worker' })} />}
      <Input className="h-9 min-w-0 flex-1 basis-40" maxLength={300} disabled={disabled} aria-label={t('calls.inbound.sayOf', { name })} placeholder={t('calls.inbound.say')} value={step.say} onChange={(e) => onChange({ ...step, say: e.target.value })} />
    </div>
  );
}

function Row({ label, children }: { label: string; children: React.ReactNode }) {
  return (
    <div className="flex flex-wrap items-center gap-3 py-2">
      <span className="w-full shrink-0 text-sm font-medium sm:w-36">{label}</span>
      {children}
    </div>
  );
}

/** A week's hours: each day with its ranges. */
export function WeekHours({ week, onChange, disabled = false }: { week: Week; onChange: (week: Week) => void; disabled?: boolean }) {
  const { t } = useTranslation();
  const setRange = (day: number, index: number, patch: Partial<Range>) =>
    onChange({ ...week, [day]: (week[day] ?? []).map((r, i) => (i === index ? { ...r, ...patch } : r)) });
  return (
    <ul className="divide-y divide-border">
      {DAYS.map((day) => {
        const ranges = week[day] ?? [];
        const name = dayName(day);
        return (
          <li key={day} className="flex flex-wrap items-center gap-2 py-2 text-sm">
            <span className="w-12 shrink-0 font-medium">{name}</span>
            {ranges.length === 0 && <Badge size="sm" tone="neutral">{t('calls.inbound.dayClosed')}</Badge>}
            {ranges.map((r, i) => (
              <span key={i} className="flex items-center gap-1">
                <Input className="h-8 w-28" type="time" required disabled={disabled} aria-label={t('calls.inbound.fromOf', { day: name })} value={r.from} onChange={(e) => setRange(day, i, { from: e.target.value })} />
                <span aria-hidden="true">–</span>
                <Input className="h-8 w-28" type="time" required disabled={disabled} aria-label={t('calls.inbound.toOf', { day: name })} value={r.to} onChange={(e) => setRange(day, i, { to: e.target.value })} />
                {!disabled && (
                  <IconButton variant="ghost" aria-label={t('calls.inbound.removeRangeOf', { day: name })} onClick={() => onChange({ ...week, [day]: ranges.filter((_, j) => j !== i) })}>
                    <X className="h-4 w-4" aria-hidden="true" />
                  </IconButton>
                )}
              </span>
            ))}
            {!disabled && ranges.length < MAX_RANGES && (
              <IconButton variant="ghost" aria-label={t('calls.inbound.addRangeOf', { day: name })} onClick={() => onChange({ ...week, [day]: [...ranges, ranges.length ? { from: '13:00', to: '18:00' } : { from: '09:00', to: '18:00' }] })}>
                <Plus className="h-4 w-4" aria-hidden="true" />
              </IconButton>
            )}
          </li>
        );
      })}
    </ul>
  );
}

/** The rules' editor: hours, closed days, menu, fallbacks, blocked numbers. One save for all. */
function Rules({ rules, queues, scenarios, canManage }: { rules: Inbound; queues: CallQueue[]; scenarios: { key: string; name: string }[]; canManage: boolean }) {
  const { t } = useTranslation();
  const client = useQueryClient();
  const fresh = !rules.active && rules.tz === 'UTC' && rules.hours.length === 0 && rules.menu.length === 0;
  const [d, setD] = useState<Inbound>(fresh ? { ...rules, tz: Intl.DateTimeFormat().resolvedOptions().timeZone || 'UTC' } : rules);
  const [week, setWeek] = useState<Week>(() => weekOf(rules.hours));
  const [block, setBlock] = useState('');
  const set = (patch: Partial<Inbound>) => setD({ ...d, ...patch });
  const off = !canManage;
  const save = useMutation({
    mutationFn: () =>
      setCallInbound({
        ...d,
        hours: hoursOf(week),
        holidays: d.holidays.filter((h) => h.date).map((h) => ({ date: h.date, name: h.name.trim() })),
        menu: d.menu.map((m) => ({ ...m, label: m.label.trim(), step: { ...m.step, say: m.step.say.trim() } })),
        closed: { ...d.closed, say: d.closed.say.trim() },
        otherwise: { ...d.otherwise, say: d.otherwise.say.trim() },
        overflow: { ...d.overflow, say: d.overflow.say.trim() },
        known: d.known ? { ...d.known, say: d.known.say.trim() } : null,
        missed_queue: queues.some((q) => q.key === d.missed_queue) ? d.missed_queue : null,
        scenario: scenarios.some((x) => x.key === d.scenario) ? d.scenario : undefined,
      }),
    onSuccess: async () => {
      toast.success(t('calls.desk.saved'));
      await client.invalidateQueries({ queryKey: INBOUND_KEY });
      await client.invalidateQueries({ queryKey: POLICY_KEY });
    },
    onError: (err) => toast.error(errorMessage(t, err)),
  });
  const submit = (e: FormEvent) => {
    e.preventDefault();
    if (!save.isPending) save.mutate();
  };
  const addBlocked = () => {
    const value = block.replace(/[^+0-9*]/g, '');
    if (!value || d.blocked.includes(value)) return;
    set({ blocked: [...d.blocked, value] });
    setBlock('');
  };
  const onBlockKey = (e: KeyboardEvent<HTMLInputElement>) => {
    if (e.key === 'Enter') {
      e.preventDefault();
      addBlocked();
    }
  };
  const freeKey = MENU_KEYS.find((k) => !d.menu.some((m) => m.key === k));
  return (
    <KeepForm onSubmit={submit}>
      <section className="border-b border-border bg-surface px-5 py-5" aria-label={t('calls.inbound.hours')}>
        <div className="mb-2 flex flex-wrap items-center gap-3">
          <h2 className="flex-1 text-sm font-medium">{t('calls.inbound.hours')}</h2>
          <span className="w-56 shrink-0"><select className={selectClass} aria-label={t('calls.inbound.tz')} disabled={off} value={d.tz} onChange={(e) => set({ tz: e.target.value })}>
            {zones(d.tz).map((z) => (
              <option key={z} value={z}>{z}</option>
            ))}
          </select></span>
        </div>
        <WeekHours week={week} onChange={setWeek} disabled={off} />
        <div className="mt-3 flex flex-col gap-2" role="group" aria-label={t('calls.inbound.holidays')}>
          <div className="flex items-center gap-3">
            <h3 className="flex-1 text-sm font-medium">{t('calls.inbound.holidays')}</h3>
            {canManage && (
              <Button type="button" size="sm" variant="outline" onClick={() => set({ holidays: [...d.holidays, { date: '', name: '' }] })}>
                <Plus className="h-4 w-4" aria-hidden="true" />
                {t('calls.inbound.addHoliday')}
              </Button>
            )}
          </div>
          {d.holidays.map((h, i) => (
            <div key={i} className="flex flex-wrap items-center gap-2">
              <Input className="h-8 w-44" type="date" required disabled={off} aria-label={t('calls.inbound.holidayDate')} value={h.date} onChange={(e) => set({ holidays: d.holidays.map((x, j) => (j === i ? { ...x, date: e.target.value } : x)) })} />
              <Input className="h-8 min-w-[10rem] flex-1" maxLength={60} disabled={off} aria-label={t('calls.inbound.holidayName')} placeholder={t('calls.desk.name')} value={h.name} onChange={(e) => set({ holidays: d.holidays.map((x, j) => (j === i ? { ...x, name: e.target.value } : x)) })} />
              {canManage && (
                <IconButton variant="ghost" aria-label={t('calls.inbound.removeHoliday')} onClick={() => set({ holidays: d.holidays.filter((_, j) => j !== i) })}>
                  <Trash2 className="h-4 w-4" aria-hidden="true" />
                </IconButton>
              )}
            </div>
          ))}
        </div>
      </section>

      <section className="border-b border-border bg-surface px-5 py-5" aria-label={t('calls.inbound.menu')}>
        <div className="mb-2 flex items-center gap-3">
          <h2 className="flex-1 text-sm font-medium">{t('calls.inbound.menu')}</h2>
          {canManage && freeKey && (
            <Button type="button" size="sm" variant="outline" onClick={() => set({ menu: [...d.menu, { key: freeKey, label: '', step: { say: '', to: { kind: 'worker' } } }] })}>
              <Plus className="h-4 w-4" aria-hidden="true" />
              {t('calls.inbound.addKey')}
            </Button>
          )}
        </div>
        <ul className="divide-y divide-border">
          {d.menu.map((m, i) => {
            const patch = (next: Partial<Inbound['menu'][number]>) => set({ menu: d.menu.map((x, j) => (j === i ? { ...x, ...next } : x)) });
            return (
              <li key={i} className="flex flex-wrap items-center gap-2 py-2">
                <span className="w-16 shrink-0"><select className={selectClass} aria-label={t('calls.inbound.key')} disabled={off} value={m.key} onChange={(e) => patch({ key: e.target.value })}>
                  {MENU_KEYS.filter((k) => k === m.key || !d.menu.some((x) => x.key === k)).map((k) => (
                    <option key={k} value={k}>{k}</option>
                  ))}
                </select></span>
                <Input className="h-9 w-40" required maxLength={60} disabled={off} aria-label={t('calls.inbound.keyLabel', { key: m.key })} placeholder={t('calls.desk.name')} value={m.label} onChange={(e) => patch({ label: e.target.value })} />
                <StepEditor name={m.label || m.key} step={m.step} disabled={off} onChange={(step) => patch({ step })} />
                {canManage && (
                  <IconButton variant="ghost" aria-label={t('calls.inbound.removeKey', { key: m.key })} onClick={() => set({ menu: d.menu.filter((_, j) => j !== i) })}>
                    <Trash2 className="h-4 w-4" aria-hidden="true" />
                  </IconButton>
                )}
              </li>
            );
          })}
        </ul>
        <div className="mt-2 divide-y divide-border border-t border-border">
          <Row label={t('calls.inbound.otherwise')}>
            <StepEditor name={t('calls.inbound.otherwise')} step={d.otherwise} disabled={off} onChange={(otherwise) => set({ otherwise })} />
          </Row>
          <Row label={t('calls.inbound.closedStep')}>
            <StepEditor name={t('calls.inbound.closedStep')} step={d.closed} disabled={off} onChange={(closed) => set({ closed })} />
          </Row>
          <Row label={t('calls.inbound.overflow')}>
            <StepEditor name={t('calls.inbound.overflow')} step={{ ...d.overflow, to: d.overflow.to.kind === 'worker' ? { kind: 'callback' } : d.overflow.to }} disabled={off} onChange={(overflow) => set({ overflow: overflow.to.kind === 'worker' ? { ...overflow, to: { kind: 'callback' } } : overflow })} />
          </Row>
          <Row label={t('calls.inbound.known')}>
            <Switch aria-label={t('calls.inbound.known')} disabled={off} checked={d.known !== null} onCheckedChange={(on) => set({ known: on ? { say: '', to: { kind: 'worker' } } : null })} />
            {d.known && <StepEditor name={t('calls.inbound.known')} step={d.known} disabled={off} onChange={(known) => set({ known })} />}
          </Row>
          <Row label={t('calls.inbound.missedQueue')}>
            <span className="w-56 shrink-0"><select className={selectClass} aria-label={t('calls.inbound.missedQueue')} disabled={off} value={queues.some((q) => q.key === d.missed_queue) ? (d.missed_queue ?? '') : ''} onChange={(e) => set({ missed_queue: e.target.value || null })}>
              <option value="">{t('calls.inbound.noQueue')}</option>
              {queues.map((q) => (
                <option key={q.key} value={q.key}>{q.name}</option>
              ))}
            </select></span>
          </Row>
          <Row label={t('calls.inbound.agentScenario')}>
            <span className="w-56 shrink-0"><select className={selectClass} aria-label={t('calls.inbound.agentScenario')} disabled={off} value={scenarios.some((x) => x.key === d.scenario) ? (d.scenario ?? '') : ''} onChange={(e) => set({ scenario: e.target.value || undefined })}>
              <option value="">{t('calls.inbound.noScenario')}</option>
              {scenarios.map((x) => (
                <option key={x.key} value={x.key}>{x.name}</option>
              ))}
            </select></span>
          </Row>
        </div>
      </section>

      <section className="border-b border-border bg-surface px-5 py-5" aria-label={t('calls.inbound.blocked')}>
        <h2 className="mb-2 text-sm font-medium">{t('calls.inbound.blocked')}</h2>
        <div className="flex flex-wrap items-center gap-2">
          {d.blocked.map((b) => (
            <span key={b} className="flex items-center">
              <Tag size="sm" label={b} />
              {canManage && (
                <IconButton variant="ghost" aria-label={t('calls.inbound.unblock', { number: b })} onClick={() => set({ blocked: d.blocked.filter((x) => x !== b) })}>
                  <X className="h-4 w-4" aria-hidden="true" />
                </IconButton>
              )}
            </span>
          ))}
          {canManage && (
            <span className="flex items-center gap-1">
              <Input className="h-8 w-44" type="tel" aria-label={t('calls.inbound.blockNumber')} placeholder="+905…" value={block} onChange={(e) => setBlock(e.target.value)} onKeyDown={onBlockKey} />
              <IconButton variant="ghost" aria-label={t('calls.inbound.block')} onClick={addBlocked}>
                <Plus className="h-4 w-4" aria-hidden="true" />
              </IconButton>
            </span>
          )}
        </div>
      </section>

      {canManage && (
        <div className="sticky bottom-0 z-10 flex flex-wrap items-center gap-3 border-b border-t border-border bg-surface px-5 py-3">
          <label className="flex items-center gap-2 text-sm font-medium">
            <Switch aria-label={t('calls.inbound.active')} checked={d.active} onCheckedChange={(active) => set({ active })} />
            {t('calls.inbound.active')}
          </label>
          <span className="flex-1" />
          <Button type="submit" loading={save.isPending}>{t('common.save')}</Button>
        </div>
      )}
    </KeepForm>
  );
}

/** Where one call would go, asked without recording anything. */
function Trial() {
  const { t } = useTranslation();
  const [from, setFrom] = useState('');
  const [key, setKey] = useState('');
  const [at, setAt] = useState('');
  const [out, setOut] = useState<InboundRoute | null>(null);
  const ask = useMutation({
    mutationFn: () => tryInboundRoute({ from, key: key || undefined, at: at ? new Date(at).toISOString() : undefined }),
    onSuccess: setOut,
    onError: (err) => toast.error(errorMessage(t, err)),
  });
  const submit = (e: FormEvent) => {
    e.preventDefault();
    if (!ask.isPending) ask.mutate();
  };
  return (
    <section className="border-b border-border bg-surface px-5 py-5" aria-label={t('calls.inbound.trial')}>
      <KeepForm className="flex flex-wrap items-end gap-2" onSubmit={submit}>
        <Field label={t('calls.inbound.caller')}>
          {(ids) => <Input id={ids.id} className="h-9 w-44" type="tel" required placeholder="+905…" value={from} onChange={(e) => setFrom(e.target.value)} />}
        </Field>
        <Field label={t('calls.inbound.key')}>
          {(ids) => (
            <select id={ids.id} className={`${selectClass} !w-20`} value={key} onChange={(e) => setKey(e.target.value)}>
              <option value="">–</option>
              {MENU_KEYS.map((k) => (
                <option key={k} value={k}>{k}</option>
              ))}
            </select>
          )}
        </Field>
        <Field label={t('calls.inbound.when')}>
          {(ids) => <Input id={ids.id} className="h-9 w-56" type="datetime-local" value={at} onChange={(e) => setAt(e.target.value)} />}
        </Field>
        <Button type="submit" variant="outline" loading={ask.isPending}>
          <FlaskConical className="h-4 w-4" aria-hidden="true" />
          {t('calls.inbound.try')}
        </Button>
      </KeepForm>
      {out && (
        <p className="mt-3 flex flex-wrap items-center gap-2 text-sm" role="status">
          {out.caller && <span className="font-medium">{out.caller.name}</span>}
          {out.active && out.reason && out.to ? (
            <>
              <Badge size="sm" tone={REASON_TONE[out.reason]}>{t(`calls.inbound.reasons.${out.reason}`)}</Badge>
              <ArrowRight className="h-4 w-4 text-muted-foreground" aria-hidden="true" />
              <TargetTag to={out.to} extension={out.extension} />
              {out.say && <span className="text-muted-foreground">“{out.say}”</span>}
            </>
          ) : (
            <Badge size="sm" tone="neutral">{t('calls.inbound.off')}</Badge>
          )}
        </p>
      )}
    </section>
  );
}

function CallLine({ call }: { call: InboundCall }) {
  const { t } = useTranslation();
  return (
    <li className="flex flex-wrap items-center gap-2 py-2 text-sm">
      <span className="shrink-0 tabular-nums text-muted-foreground sm:w-36">{formatDateTime(call.at)}</span>
      <span className="min-w-[9rem] flex-1 truncate font-medium">{call.person_name || call.from || '—'}</span>
      {call.key && <Tag size="sm" label={call.key} />}
      <Badge size="sm" tone={REASON_TONE[call.reason]}>{t(`calls.inbound.reasons.${call.reason}`)}</Badge>
      <ArrowRight className="h-4 w-4 text-muted-foreground" aria-hidden="true" />
      <TargetTag to={call.to} />
      {call.answered === true && <Badge size="sm" tone="success">{t('calls.inbound.answered')}</Badge>}
      {call.answered === false && <Badge size="sm" tone="danger">{t('calls.inbound.unanswered')}</Badge>}
      {call.queue_item && <Badge size="sm" tone="primary">{t('calls.inbound.queued')}</Badge>}
    </li>
  );
}

/** The calls that come in: whether the workspace is open, the rules, a trial, and what came in. */
export function CallsInbound({ canManage }: { canManage: boolean }) {
  const { t } = useTranslation();
  const inbound = useQuery({ queryKey: INBOUND_KEY, queryFn: () => listInboundCalls(), refetchInterval: SCREEN_REFRESH_MS });
  const policy = useQuery({ queryKey: POLICY_KEY, queryFn: getCallPolicy });
  const data = inbound.data;
  return (
    <QueryState query={inbound}>
      {data && (
        <>
          <section className="flex flex-wrap items-center gap-3 border-b border-border bg-surface px-5 py-4" aria-label={t('calls.inbound.state')}>
            {!data.rules.active ? (
              <Badge tone="neutral">{t('calls.inbound.off')}</Badge>
            ) : data.open_now ? (
              <Badge tone="success">{t('calls.inbound.open')}</Badge>
            ) : (
              <Badge tone="warning">{t('calls.inbound.closedNow')}</Badge>
            )}
            <span className="text-sm text-muted-foreground">{data.rules.tz}</span>
          </section>
          <Rules key={JSON.stringify(data.rules)} rules={data.rules} queues={policy.data?.desk.queues ?? []} scenarios={(policy.data?.desk.scenarios ?? []).filter((x) => x.active)} canManage={canManage} />
          {data.rules.active && <Trial />}
          {data.calls.length > 0 && (
            <section className="border-b border-border bg-surface px-5 py-5" aria-label={t('calls.inbound.calls')}>
              <h2 className="mb-2 text-sm font-medium">{t('calls.inbound.calls')}</h2>
              <ul className="divide-y divide-border">
                {data.calls.map((c) => (
                  <CallLine key={c.id} call={c} />
                ))}
              </ul>
            </section>
          )}
        </>
      )}
    </QueryState>
  );
}
