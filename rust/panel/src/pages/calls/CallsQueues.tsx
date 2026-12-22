import { useState, type FormEvent } from 'react';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import type { TFunction } from 'i18next';
import { useTranslation } from 'react-i18next';
import { useNavigate } from 'react-router-dom';
import { CalendarClock, Clock, Phone, PhoneForwarded, Plus, UserPlus, X } from 'lucide-react';
import { isApiError } from '@/api/client';
import {
  CALL_PURPOSES,
  REFUSAL_REASONS,
  addToCallQueue,
  getCallPolicy,
  listCallQueueItems,
  listCallWorkers,
  nextCallItem,
  placeCall,
  releaseCallItem,
  setCallQueue,
  setCallWorker,
  type CallPurpose,
  type CallQueue,
  type CallWorker,
  type Desk,
  type NextItem,
  type QueueCount,
  type QueueItem,
  type WorkerState,
} from '@/api/calls';
import { listCapabilities } from '@/api/capabilities';
import { searchPeople } from '@/api/inbox';
import { QueryState } from '@/components/QueryState';
import {
  Badge,
  Button,
  Checkbox,
  Dialog,
  DialogContent,
  DialogFooter,
  DialogHeader,
  DialogTitle,
  Field,
  IconButton,
  Input,
  SegmentedControl,
  Switch,
  Tag,
  toast,
} from '@/components/ui';
import { errorMessage } from '@/lib/errors';
import { formatDateTime } from '@/lib/format';
import { callFailure } from './callFailure';
import { repLine } from './repLine';
import { selectClass } from '../InboxShared';
import { POLICY_KEY, keyFrom } from './CallsDesk';
import { WeekHours, hoursOf, weekOf, type Week } from './CallsInbound';

export const QUEUE_ITEMS_KEY = ['calls', 'queue-items'] as const;
export const WORKERS_KEY = ['calls', 'workers'] as const;

const QUEUE_REASONS = ['worker_not_available', 'queue_paused', 'skill_missing', 'item_not_taken', 'item_closed', 'outside_shift'] as const;
export const STATE_TONE: Record<WorkerState, 'success' | 'primary' | 'warning' | 'neutral'> = {
  available: 'success',
  on_call: 'primary',
  break: 'warning',
  offline: 'neutral',
};

/** What a refused step says: the queue's or the fence's own reason when the server named one. */
function refusalText(t: TFunction, err: unknown): string {
  const reason = isApiError(err) && err.code === 'CONFLICT' ? err.details.reason : null;
  const queueReason = QUEUE_REASONS.find((r) => r === reason);
  if (queueReason) return t(`calls.queues.reasons.${queueReason}`);
  const fence = REFUSAL_REASONS.find((r) => r === reason);
  if (fence) return t('calls.place.refused', { reason: t(`calls.refusals.${fence}`) });
  return errorMessage(t, err);
}

/** The capabilities a call goes over: a rep's PBX, an agent's voice bridge. */
const LINE_KINDS = ['netgsm_pbx', 'voice_bridge'] as const;
const blankQueue: CallQueue = { key: '', name: '', purpose: 'service', scenario: null, skill: null, priority: 0, max_attempts: 3, retry_minutes: 240, active: true };

/** One queue's editor. */
function QueueDialog({ desk, queue, onClose }: { desk: Desk; queue: CallQueue | null; onClose: () => void }) {
  const { t } = useTranslation();
  const client = useQueryClient();
  const [d, setD] = useState<CallQueue>(queue ?? blankQueue);
  const set = (patch: Partial<CallQueue>) => setD({ ...d, ...patch });
  const lines = useQuery({
    queryKey: ['calls', 'lines'],
    queryFn: async () => (await Promise.all(LINE_KINDS.map((kind) => listCapabilities({ kind })))).flat().map((c) => c.capability).filter((c) => c.status !== 'retired' || c.id === d.line),
  });
  const scenarios = desk.scenarios.filter((s) => s.active && (!s.purpose || s.purpose === d.purpose));
  const save = useMutation({
    mutationFn: () =>
      setCallQueue({
        ...d,
        key: queue ? d.key : keyFrom(d.name, (desk.queues ?? []).map((q) => q.key)),
        name: d.name.trim(),
        skill: d.skill?.trim() || null,
        scenario: scenarios.some((s) => s.key === d.scenario) ? d.scenario : null,
      }),
    onSuccess: async () => {
      toast.success(t('calls.desk.saved'));
      await client.invalidateQueries({ queryKey: POLICY_KEY });
      onClose();
    },
    onError: (err) => toast.error(errorMessage(t, err)),
  });
  const submit = (e: FormEvent) => {
    e.preventDefault();
    if (!save.isPending) save.mutate();
  };
  const number = (value: string, min: number, max: number) => Math.min(max, Math.max(min, Number.parseInt(value, 10) || min));
  return (
    <Dialog open onOpenChange={(open) => { if (!open && !save.isPending) onClose(); }}>
      <DialogContent dismissible={!save.isPending}>
        <DialogHeader>
          <DialogTitle>{queue ? queue.name : t('calls.queues.newQueue')}</DialogTitle>
        </DialogHeader>
        <form className="flex flex-col gap-3" onSubmit={submit}>
          <Field label={t('calls.desk.name')} required>
            {(ids) => <Input id={ids.id} required maxLength={60} value={d.name} onChange={(e) => set({ name: e.target.value })} />}
          </Field>
          <div className="grid gap-3 sm:grid-cols-2">
            <Field label={t('calls.columns.purpose')}>
              {(ids) => (
                <select id={ids.id} className={selectClass} value={d.purpose} onChange={(e) => set({ purpose: e.target.value as CallPurpose })}>
                  {CALL_PURPOSES.map((p) => (
                    <option key={p} value={p}>{t(`calls.purposes.${p}`)}</option>
                  ))}
                </select>
              )}
            </Field>
            <Field label={t('calls.desk.scenario')}>
              {(ids) => (
                <select id={ids.id} className={selectClass} value={scenarios.some((s) => s.key === d.scenario) ? (d.scenario ?? '') : ''} onChange={(e) => set({ scenario: e.target.value || null })}>
                  <option value="">{t('calls.desk.noScenario')}</option>
                  {scenarios.map((s) => (
                    <option key={s.key} value={s.key}>{s.name}</option>
                  ))}
                </select>
              )}
            </Field>
            <Field label={t('calls.queues.line')}>
              {(ids) => (
                <select id={ids.id} className={selectClass} value={d.line ?? ''} onChange={(e) => set({ line: e.target.value || null })}>
                  <option value="">{t('calls.queues.anyLine')}</option>
                  {(lines.data ?? []).map((c) => (
                    <option key={c.id} value={c.id}>{c.name}</option>
                  ))}
                </select>
              )}
            </Field>
            <Field label={t('calls.queues.skill')}>
              {(ids) => <Input id={ids.id} maxLength={40} value={d.skill ?? ''} onChange={(e) => set({ skill: e.target.value })} />}
            </Field>
            <Field label={t('calls.queues.priority')}>
              {(ids) => <Input id={ids.id} type="number" min={0} max={9} value={d.priority} onChange={(e) => set({ priority: number(e.target.value, 0, 9) })} />}
            </Field>
            <Field label={t('calls.queues.maxAttempts')}>
              {(ids) => <Input id={ids.id} type="number" min={1} max={20} value={d.max_attempts} onChange={(e) => set({ max_attempts: number(e.target.value, 1, 20) })} />}
            </Field>
            <Field label={t('calls.queues.retryMinutes')}>
              {(ids) => <Input id={ids.id} type="number" min={1} max={43200} value={d.retry_minutes} onChange={(e) => set({ retry_minutes: number(e.target.value, 1, 43200) })} />}
            </Field>
          </div>
          <label className="flex items-center gap-3 text-sm">
            <Switch checked={d.active} onCheckedChange={(on) => set({ active: on })} />
            {t('calls.queues.active')}
          </label>
          <DialogFooter>
            <Button type="button" variant="outline" disabled={save.isPending} onClick={onClose}>{t('common.cancel')}</Button>
            <Button type="submit" loading={save.isPending} disabled={!d.name.trim()}>{t('common.save')}</Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}

/** People onto a queue: found by name, ticked, with an optional time and note. */
function AddPeopleDialog({ queue, onClose }: { queue: CallQueue; onClose: () => void }) {
  const { t } = useTranslation();
  const client = useQueryClient();
  const [q, setQ] = useState('');
  const [picked, setPicked] = useState<Record<string, string>>({});
  const [dueAt, setDueAt] = useState('');
  const [note, setNote] = useState('');
  const found = useQuery({ queryKey: ['calls', 'queue-people', q], queryFn: () => searchPeople(q.trim(), 20) });
  const ids = Object.keys(picked);
  const add = useMutation({
    mutationFn: () =>
      addToCallQueue({
        queue: queue.key,
        person_ids: ids,
        ...(dueAt ? { due_at: new Date(dueAt).toISOString() } : {}),
        ...(note.trim() ? { note: note.trim() } : {}),
      }),
    onSuccess: async (out) => {
      toast.success(t('calls.queues.added', { added: out.added.length, skipped: out.skipped.length }));
      await client.invalidateQueries({ queryKey: QUEUE_ITEMS_KEY });
      onClose();
    },
    onError: (err) => toast.error(errorMessage(t, err)),
  });
  const submit = (e: FormEvent) => {
    e.preventDefault();
    if (!add.isPending && ids.length > 0) add.mutate();
  };
  return (
    <Dialog open onOpenChange={(open) => { if (!open && !add.isPending) onClose(); }}>
      <DialogContent dismissible={!add.isPending}>
        <DialogHeader>
          <DialogTitle>{t('calls.queues.addPeopleTo', { queue: queue.name })}</DialogTitle>
        </DialogHeader>
        <form className="flex flex-col gap-3" onSubmit={submit}>
          <Input aria-label={t('calls.queues.searchPeople')} placeholder={t('calls.queues.searchPeople')} value={q} onChange={(e) => setQ(e.target.value)} />
          {ids.length > 0 && (
            <div className="flex flex-wrap gap-1">
              {ids.map((id) => (
                <Tag key={id} size="sm" label={picked[id]} onRemove={() => setPicked(Object.fromEntries(Object.entries(picked).filter(([k]) => k !== id)))} />
              ))}
            </div>
          )}
          <ul className="max-h-56 overflow-y-auto rounded-md border border-border" aria-label={t('calls.queues.people')}>
            {(found.data ?? []).filter((p) => !p.erased_at && !p.merged_into).map((p) => (
              <li key={p.id}>
                <label className="flex cursor-pointer items-center gap-3 px-3 py-2 text-sm hover:bg-surface-muted">
                  <Checkbox
                    checked={p.id in picked}
                    onCheckedChange={(on) =>
                      setPicked(on === true ? { ...picked, [p.id]: p.display_name } : Object.fromEntries(Object.entries(picked).filter(([k]) => k !== p.id)))
                    }
                  />
                  <span className="min-w-0 flex-1 truncate">{p.display_name}</span>
                  <span className="truncate text-muted-foreground">{p.company}</span>
                </label>
              </li>
            ))}
          </ul>
          <div className="grid gap-3 sm:grid-cols-2">
            <Field label={t('calls.queues.dueAt')}>
              {(f) => <Input id={f.id} type="datetime-local" value={dueAt} onChange={(e) => setDueAt(e.target.value)} />}
            </Field>
            <Field label={t('calls.queues.note')}>
              {(f) => <Input id={f.id} maxLength={300} value={note} onChange={(e) => setNote(e.target.value)} />}
            </Field>
          </div>
          <DialogFooter>
            <Button type="button" variant="outline" disabled={add.isPending} onClick={onClose}>{t('common.cancel')}</Button>
            <Button type="submit" loading={add.isPending} disabled={ids.length === 0}>{t('calls.queues.addCount', { count: ids.length })}</Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}

/** The item a worker took: who to call, what to say, how the last calls went, and the call itself. */
function TakenItem({ taken, extension, onDone }: { taken: NextItem; extension: string; onDone: () => void }) {
  const { t, i18n } = useTranslation();
  const client = useQueryClient();
  const navigate = useNavigate();
  const [ext, setExt] = useState(extension);
  const item = taken.item;
  const refresh = () => client.invalidateQueries({ queryKey: QUEUE_ITEMS_KEY });
  const call = useMutation({
    mutationFn: () => placeCall({ queue_item: item?.id, purpose: taken.queue?.purpose ?? 'service', mode: 'human', rep_extension: repLine(ext) }),
    onSuccess: async (out) => {
      await refresh();
      const failure = callFailure(t, out.call);
      if (failure) {
        // The call never left and the item went back to its queue.
        toast.error(t('calls.place.failed', { reason: failure }));
        onDone();
        return;
      }
      navigate(`/calls/${encodeURIComponent(out.call.id)}`);
    },
    onError: async (err) => {
      toast.error(refusalText(t, err));
      await refresh();
      // A refused call put the item back or closed it: it is no longer this worker's.
      if (isApiError(err) && err.code === 'CONFLICT') onDone();
    },
  });
  const release = useMutation({
    mutationFn: (action: 'requeue' | 'drop') => releaseCallItem(item?.id ?? '', { action }),
    onSuccess: async () => {
      await refresh();
      onDone();
    },
    onError: (err) => toast.error(refusalText(t, err)),
  });
  if (!item || !taken.person) return null;
  const busy = call.isPending || release.isPending;
  return (
    <section className="flex flex-col gap-4 border-b border-border bg-surface px-5 py-5" aria-label={t('calls.queues.taken')}>
      <div className="flex flex-wrap items-start gap-x-6 gap-y-3">
        <div className="min-w-0 flex-1">
          <p className="truncate text-lg font-medium">{taken.person.name}</p>
          <p className="flex flex-wrap items-center gap-2 text-sm text-muted-foreground">
            {taken.person.company && <span>{taken.person.company}</span>}
            <span className="tabular-nums">{taken.person.phone ?? '—'}</span>
            {taken.queue && <Badge size="sm" tone="primary">{taken.queue.name}</Badge>}
            {taken.queue && <Badge size="sm" tone="neutral">{t('calls.queues.attempt', { n: item.attempts + 1, max: taken.queue.max_attempts })}</Badge>}
          </p>
          {item.note && <p className="mt-2 text-sm">{item.note}</p>}
        </div>
        <form
          className="flex flex-wrap items-center gap-2"
          onSubmit={(e) => {
            e.preventDefault();
            if (!busy && repLine(ext)) call.mutate();
          }}
        >
          <Input className="h-9 w-40" aria-label={t('calls.place.extension')} placeholder={t('calls.place.extension')} inputMode="numeric" value={ext} onChange={(e) => setExt(e.target.value)} />
          <Button type="submit" loading={call.isPending} disabled={busy || !repLine(ext)}>
            <Phone className="h-4 w-4" aria-hidden="true" />
            {t(call.isPending ? 'calls.place.ringing' : 'calls.queues.call')}
          </Button>
          <Button type="button" variant="outline" disabled={busy} onClick={() => release.mutate('requeue')}>
            <Clock className="h-4 w-4" aria-hidden="true" />
            {t('calls.queues.later')}
          </Button>
          <IconButton variant="ghost" aria-label={t('calls.queues.drop')} disabled={busy} onClick={() => release.mutate('drop')}>
            <X className="h-4 w-4" aria-hidden="true" />
          </IconButton>
        </form>
      </div>
      {taken.scenario && (
        <div className="rounded-md border border-border px-4 py-3">
          <p className="font-medium">{taken.scenario.goal}</p>
          {taken.scenario.guide.length > 0 && (
            <ol className="mt-2 list-decimal pl-5 text-sm">
              {taken.scenario.guide.map((g) => (
                <li key={g}>{g}</li>
              ))}
            </ol>
          )}
          <div className="mt-2 flex flex-wrap gap-1">
            {taken.scenario.fields.map((f) => (
              <Tag key={f.key} size="sm" label={f.required ? `${f.label} *` : f.label} />
            ))}
          </div>
        </div>
      )}
      {taken.coaching?.[0] && (
        <div className="border-l-2 border-primary pl-3 text-sm" role="note" aria-label={t('calls.review.note')}>
          <span className="mr-2 font-medium tabular-nums">{taken.coaching[0].score}</span>
          {taken.coaching[0].note}
        </div>
      )}
      {taken.history.length > 0 && (
        <ul className="flex flex-col gap-1 text-sm" aria-label={t('calls.queues.history')}>
          {taken.history.map((h) => (
            <li key={h.id} className="flex flex-wrap items-center gap-2">
              <span className="tabular-nums text-muted-foreground">{formatDateTime(h.started_at, i18n.language)}</span>
              {h.outcome && <Badge size="sm" tone="neutral">{t(`calls.outcomes.${h.outcome}`)}</Badge>}
              {h.topic && <Tag size="sm" label={h.topic} />}
              {h.summary && <span className="min-w-0 flex-1 truncate">{h.summary}</span>}
            </li>
          ))}
        </ul>
      )}
    </section>
  );
}

function Counts({ count }: { count: QueueCount | undefined }) {
  const { t } = useTranslation();
  return (
    <span className="flex flex-wrap gap-1">
      <Badge size="sm" tone={count?.due ? 'primary' : 'neutral'}>{t('calls.queues.due', { n: count?.due ?? 0 })}</Badge>
      <Badge size="sm" tone="neutral">{t('calls.queues.laterCount', { n: count?.later ?? 0 })}</Badge>
      <Badge size="sm" tone="neutral">{t('calls.queues.takenCount', { n: count?.taken ?? 0 })}</Badge>
      <Badge size="sm" tone="neutral">{t('calls.queues.doneCount', { n: count?.done ?? 0 })}</Badge>
    </span>
  );
}

/** A worker's shift: on duty only in these hours, always when there are none. */
function ShiftDialog({ worker, onClose }: { worker: CallWorker; onClose: () => void }) {
  const { t } = useTranslation();
  const client = useQueryClient();
  const [week, setWeek] = useState<Week>(() => weekOf(worker.hours ?? []));
  const save = useMutation({
    mutationFn: () => setCallWorker({ worker: worker.key, hours: hoursOf(week) }),
    onSuccess: async () => {
      await client.invalidateQueries({ queryKey: WORKERS_KEY });
      onClose();
    },
    onError: (err) => toast.error(errorMessage(t, err)),
  });
  return (
    <Dialog open onOpenChange={(open) => { if (!open && !save.isPending) onClose(); }}>
      <DialogContent dismissible={!save.isPending}>
        <DialogHeader>
          <DialogTitle>{t('calls.queues.shiftOf', { name: worker.name ?? worker.key })}</DialogTitle>
        </DialogHeader>
        <form className="flex flex-col gap-3" onSubmit={(e) => { e.preventDefault(); if (!save.isPending) save.mutate(); }}>
          <WeekHours week={week} onChange={setWeek} />
          <DialogFooter>
            <Button type="button" variant="outline" disabled={save.isPending} onClick={onClose}>{t('common.cancel')}</Button>
            <Button type="submit" loading={save.isPending}>{t('common.save')}</Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}

/** A worker's row; a manager writes the skills that decide which queues the worker is handed. */
function WorkerRow({ worker, canManage }: { worker: CallWorker; canManage: boolean }) {
  const { t } = useTranslation();
  const client = useQueryClient();
  const [skills, setSkills] = useState(worker.skills.join(', '));
  const [shift, setShift] = useState(false);
  const save = useMutation({
    mutationFn: (list: string[]) => setCallWorker({ worker: worker.key, skills: list }),
    onSuccess: () => client.invalidateQueries({ queryKey: WORKERS_KEY }),
    onError: (err) => toast.error(errorMessage(t, err)),
  });
  const commit = () => {
    const list = [...new Set(skills.split(',').map((s) => s.trim()).filter(Boolean))];
    if (list.join('|') !== worker.skills.join('|')) save.mutate(list);
  };
  return (
    <li className="flex flex-wrap items-center gap-3 py-2 text-sm">
      <Badge size="sm" tone={STATE_TONE[worker.state]}>{t(`calls.queues.states.${worker.state}`)}</Badge>
      <span className="min-w-0 flex-1 truncate font-medium">{worker.name ?? worker.key}</span>
      <Badge size="sm" tone="neutral">{t(`calls.queues.kinds.${worker.kind}`)}</Badge>
      {canManage ? (
        <>
          <Input className="h-8 w-56" aria-label={t('calls.queues.skillsOf', { name: worker.name ?? worker.key })} placeholder={t('calls.queues.skills')} value={skills} onChange={(e) => setSkills(e.target.value)} onBlur={commit} />
          <IconButton variant="ghost" aria-label={t('calls.queues.shiftOf', { name: worker.name ?? worker.key })} aria-pressed={!!worker.hours?.length} onClick={() => setShift(true)}>
            <CalendarClock className={`h-4 w-4 ${worker.hours?.length ? 'text-primary' : 'text-muted-foreground'}`} aria-hidden="true" />
          </IconButton>
          {shift && <ShiftDialog worker={worker} onClose={() => setShift(false)} />}
        </>
      ) : (
        <span className="flex flex-wrap gap-1">
          {worker.skills.map((s) => (
            <Tag key={s} size="sm" label={s} />
          ))}
        </span>
      )}
    </li>
  );
}

/** The call queues: the worker's own state, the next item, the queues with their counts, the waiting items and the workers. */
export function CallsQueues({ canManage }: { canManage: boolean }) {
  const { t, i18n } = useTranslation();
  const client = useQueryClient();
  const policy = useQuery({ queryKey: POLICY_KEY, queryFn: getCallPolicy });
  const items = useQuery({ queryKey: QUEUE_ITEMS_KEY, queryFn: () => listCallQueueItems({ limit: 100 }), refetchInterval: 30_000 });
  const workers = useQuery({ queryKey: WORKERS_KEY, queryFn: listCallWorkers, refetchInterval: 30_000 });
  const [taken, setTaken] = useState<NextItem | null>(null);
  const [editing, setEditing] = useState<CallQueue | 'new' | null>(null);
  const [adding, setAdding] = useState<CallQueue | null>(null);
  const desk = policy.data?.desk;
  const queues = desk?.queues ?? [];
  const own = workers.data?.find((w) => w.own);
  const state: WorkerState = own?.state ?? 'available';
  const refresh = async () => {
    await client.invalidateQueries({ queryKey: QUEUE_ITEMS_KEY });
    await client.invalidateQueries({ queryKey: WORKERS_KEY });
  };
  const setState = useMutation({
    mutationFn: (next: 'available' | 'break' | 'offline') => setCallWorker({ state: next }),
    onSuccess: () => client.invalidateQueries({ queryKey: WORKERS_KEY }),
    onError: (err) => toast.error(errorMessage(t, err)),
  });
  const next = useMutation({
    mutationFn: () => nextCallItem(),
    onSuccess: async (out) => {
      if (out.item) setTaken(out);
      else toast.info(t('calls.queues.nothingDue'));
      await refresh();
    },
    onError: (err) => toast.error(refusalText(t, err)),
  });
  const drop = useMutation({
    mutationFn: (id: string) => releaseCallItem(id, { action: 'drop' }),
    onSuccess: refresh,
    onError: (err) => toast.error(refusalText(t, err)),
  });
  const assign = useMutation({
    mutationFn: ({ id, worker }: { id: string; worker: string }) => releaseCallItem(id, worker ? { action: 'assign', worker } : { action: 'requeue' }),
    onSuccess: refresh,
    onError: (err) => toast.error(refusalText(t, err)),
  });
  const open = (items.data?.items ?? []).filter((i: QueueItem) => i.state === 'waiting' || i.state === 'taken');
  const dueTotal = (items.data?.counts ?? []).reduce((n, c) => n + c.due, 0);
  const nameOf = (key: string) => queues.find((q) => q.key === key)?.name ?? key;
  return (
    <QueryState query={policy}>
      {desk && (
        <>
          <section className="flex flex-wrap items-center gap-3 border-b border-border bg-surface px-5 py-4" aria-label={t('calls.queues.mine')}>
            <SegmentedControl
              aria-label={t('calls.queues.myState')}
              value={state === 'on_call' ? 'available' : state}
              onChange={(value) => setState.mutate(value)}
              options={(['available', 'break', 'offline'] as const).map((value) => ({ value, label: t(`calls.queues.states.${value}`) }))}
            />
            {state === 'on_call' && <Badge tone="primary">{t('calls.queues.states.on_call')}</Badge>}
            <span className="flex-1" />
            <Button loading={next.isPending} disabled={state === 'break' || state === 'offline' || taken !== null} onClick={() => next.mutate()}>
              <PhoneForwarded className="h-4 w-4" aria-hidden="true" />
              {t('calls.queues.next')}
              <span className="tabular-nums opacity-80">{dueTotal}</span>
            </Button>
          </section>
          {taken && <TakenItem key={taken.item?.id} taken={taken} extension={own?.extension ?? ''} onDone={() => setTaken(null)} />}
          <section className="flex flex-col gap-3 border-b border-border bg-surface px-5 py-5" aria-label={t('calls.queues.queues')}>
            <div className="flex items-center justify-between gap-3">
              <h2 className="text-sm font-medium">{t('calls.queues.queues')}</h2>
              {canManage && (
                <Button size="sm" onClick={() => setEditing('new')}>
                  <Plus className="h-4 w-4" aria-hidden="true" />
                  {t('calls.queues.newQueue')}
                </Button>
              )}
            </div>
            <ul className="grid gap-3 sm:grid-cols-2 xl:grid-cols-3">
              {queues.map((q) => (
                <li key={q.key} className={`flex flex-col gap-2 rounded-md border border-border px-4 py-3 ${q.active ? '' : 'opacity-60'}`}>
                  <span className="flex items-center gap-2">
                    {canManage ? (
                      <button type="button" className="min-w-0 flex-1 truncate rounded-sm text-left font-medium hover:underline focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring" onClick={() => setEditing(q)}>
                        {q.name}
                      </button>
                    ) : (
                      <span className="min-w-0 flex-1 truncate font-medium">{q.name}</span>
                    )}
                    {!q.active && <Badge size="sm" tone="warning">{t('calls.queues.paused')}</Badge>}
                    <IconButton variant="ghost" aria-label={t('calls.queues.addPeopleTo', { queue: q.name })} onClick={() => setAdding(q)}>
                      <UserPlus className="h-4 w-4" aria-hidden="true" />
                    </IconButton>
                  </span>
                  <span className="flex flex-wrap items-center gap-1">
                    <Tag size="sm" label={t(`calls.purposes.${q.purpose}`)} />
                    {q.skill && <Tag size="sm" label={q.skill} />}
                  </span>
                  <Counts count={items.data?.counts.find((c) => c.queue === q.key)} />
                </li>
              ))}
            </ul>
          </section>
          {open.length > 0 && (
            <section className="border-b border-border bg-surface px-5 py-5" aria-label={t('calls.queues.waiting')}>
              <h2 className="mb-2 text-sm font-medium">{t('calls.queues.waiting')}</h2>
              <ul className="divide-y divide-border">
                {open.map((i) => (
                  <li key={i.id} className="flex flex-wrap items-center gap-3 py-2 text-sm">
                    <span className="min-w-[9rem] flex-1 truncate font-medium">{i.person_name ?? "—"}</span>
                    <Tag size="sm" label={nameOf(i.queue)} />
                    {i.state === 'taken' && <Badge size="sm" tone="primary">{t('calls.queues.takenBadge')}</Badge>}
                    {i.attempts > 0 && <Badge size="sm" tone="neutral">{t('calls.queues.attempts', { n: i.attempts })}</Badge>}
                    <span className="tabular-nums text-muted-foreground">{formatDateTime(i.due_at, i18n.language)}</span>
                    {i.note && <span className="max-w-xs truncate text-muted-foreground">{i.note}</span>}
                    {canManage && (
                      <select
                        className="h-8 w-28 shrink-0 sm:w-36 truncate rounded-lg border border-border bg-surface px-2 text-sm"
                        aria-label={t('calls.queues.assignOf', { name: i.person_name ?? '' })}
                        disabled={assign.isPending}
                        value={i.assigned_to ?? ''}
                        onChange={(e) => assign.mutate({ id: i.id, worker: e.target.value })}
                      >
                        <option value="">{t('calls.queues.anyone')}</option>
                        {(workers.data ?? []).map((w) => (
                          <option key={w.key} value={w.key}>{w.name ?? w.key}</option>
                        ))}
                      </select>
                    )}
                    {canManage && (
                      <IconButton variant="ghost" aria-label={t('calls.queues.dropOf', { name: i.person_name ?? '' })} disabled={drop.isPending} onClick={() => drop.mutate(i.id)}>
                        <X className="h-4 w-4" aria-hidden="true" />
                      </IconButton>
                    )}
                  </li>
                ))}
              </ul>
            </section>
          )}
          {(workers.data?.length ?? 0) > 0 && (
            <section className="border-b border-border bg-surface px-5 py-5" aria-label={t('calls.queues.workers')}>
              <h2 className="mb-2 text-sm font-medium">{t('calls.queues.workers')}</h2>
              <ul className="divide-y divide-border">
                {workers.data?.map((w) => (
                  <WorkerRow key={`${w.key}:${w.skills.join('|')}`} worker={w} canManage={canManage} />
                ))}
              </ul>
            </section>
          )}
          {editing && <QueueDialog desk={desk} queue={editing === 'new' ? null : editing} onClose={() => setEditing(null)} />}
          {adding && <AddPeopleDialog queue={adding} onClose={() => setAdding(null)} />}
        </>
      )}
    </QueryState>
  );
}
