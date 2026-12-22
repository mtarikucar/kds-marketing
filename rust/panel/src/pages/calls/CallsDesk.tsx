import { useState, type FormEvent, type KeyboardEvent } from 'react';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { useTranslation } from 'react-i18next';
import { Plus, Trash2 } from 'lucide-react';
import {
  CALL_OUTCOMES,
  CALL_PURPOSES,
  FIELD_KINDS,
  getCallPolicy,
  setCallOutcomes,
  setCallScenario,
  setCallScorecard,
  type Criterion,
  type CallOutcome,
  type CallPurpose,
  type Desk,
  type FieldDef,
  type FieldKind,
  type OutcomeDef,
  type Scenario,
} from '@/api/calls';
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
  Switch,
  Tag,
  Textarea,
  toast,
} from '@/components/ui';
import { errorMessage } from '@/lib/errors';
import { selectClass } from '../InboxShared';

export const POLICY_KEY = ['calls', 'policy'] as const;

const LETTERS: Record<string, string> = { ç: 'c', ğ: 'g', ı: 'i', ö: 'o', ş: 's', ü: 'u', â: 'a', î: 'i', û: 'u', é: 'e', ñ: 'n', ß: 'ss' };

/** A key the server accepts, made from a label and unlike every key in `taken`. */
export function keyFrom(label: string, taken: readonly string[]): string {
  const plain = [...label.toLocaleLowerCase('tr')].map((c) => LETTERS[c] ?? c).join('');
  let base = plain.replace(/[^a-z0-9]+/g, '_').replace(/^[0-9_]+|_+$/g, '').slice(0, 32).replace(/_+$/, '');
  if (!base) base = 'k';
  let key = base;
  for (let n = 2; taken.includes(key); n += 1) key = `${base}_${n}`;
  return key;
}

type OutcomeRow = OutcomeDef & { fresh?: boolean };

/** The workspace's own outcomes and topics: one save for both lists. */
function Outcomes({ desk }: { desk: Desk }) {
  const { t } = useTranslation();
  const client = useQueryClient();
  const [rows, setRows] = useState<OutcomeRow[]>(desk.outcomes);
  const [topics, setTopics] = useState<string[]>(desk.topics);
  const [topic, setTopic] = useState('');
  const save = useMutation({
    mutationFn: () => {
      const taken: string[] = rows.filter((r) => !r.fresh).map((r) => r.key);
      const outcomes = rows
        .filter((r) => r.label.trim())
        .map(({ fresh, ...r }) => {
          const key = fresh ? keyFrom(r.label, taken) : r.key;
          if (fresh) taken.push(key);
          return { ...r, key, label: r.label.trim() };
        });
      return setCallOutcomes({ outcomes, topics });
    },
    onSuccess: async (stored) => {
      setRows(stored.outcomes);
      setTopics(stored.topics);
      toast.success(t('calls.desk.saved'));
      await client.invalidateQueries({ queryKey: POLICY_KEY });
    },
    onError: (err) => toast.error(errorMessage(t, err)),
  });
  const edit = (i: number, patch: Partial<OutcomeRow>) => setRows(rows.map((r, at) => (at === i ? { ...r, ...patch } : r)));
  const addTopic = () => {
    const value = topic.trim();
    if (value && !topics.includes(value)) setTopics([...topics, value]);
    setTopic('');
  };
  const onTopicKey = (e: KeyboardEvent<HTMLInputElement>) => {
    if (e.key === 'Enter') {
      e.preventDefault();
      addTopic();
    }
  };
  return (
    <section className="flex flex-col gap-4 border-b border-border bg-surface px-5 py-5" aria-label={t('calls.desk.outcomes')}>
      <h2 className="text-sm font-medium">{t('calls.desk.outcomes')}</h2>
      <ul className="flex flex-col gap-2">
        {rows.map((row, i) => (
          <li key={row.fresh ? `new-${i}` : row.key} className="grid items-center gap-2 sm:grid-cols-[minmax(0,1.4fr)_minmax(0,1fr)_auto_auto_auto]">
            <Input aria-label={t('calls.desk.label')} value={row.label} maxLength={60} onChange={(e) => edit(i, { label: e.target.value })} />
            <select className={selectClass} aria-label={t('calls.desk.base')} value={row.base} onChange={(e) => edit(i, { base: e.target.value as CallOutcome })}>
              {CALL_OUTCOMES.map((o) => (
                <option key={o} value={o}>{t(`calls.outcomes.${o}`)}</option>
              ))}
            </select>
            <label className="flex items-center gap-2 text-sm">
              <Checkbox checked={row.note_required} onCheckedChange={(on) => edit(i, { note_required: on === true })} />
              {t('calls.desk.noteRequired')}
            </label>
            <label className="flex items-center gap-2 text-sm">
              <Checkbox checked={row.follow_up_required} onCheckedChange={(on) => edit(i, { follow_up_required: on === true })} />
              {t('calls.desk.followUpRequired')}
            </label>
            <IconButton variant="ghost" aria-label={t('calls.desk.remove')} onClick={() => setRows(rows.filter((_, at) => at !== i))}>
              <Trash2 className="h-4 w-4" aria-hidden="true" />
            </IconButton>
          </li>
        ))}
      </ul>
      <div>
        <Button type="button" variant="outline" size="sm" onClick={() => setRows([...rows, { key: '', label: '', base: 'connected', note_required: false, follow_up_required: false, fresh: true }])}>
          <Plus className="h-4 w-4" aria-hidden="true" />
          {t('calls.desk.addOutcome')}
        </Button>
      </div>
      <h2 className="mt-2 text-sm font-medium">{t('calls.desk.topics')}</h2>
      <div className="flex flex-wrap items-center gap-2">
        {topics.map((value) => (
          <Tag key={value} label={value} onRemove={() => setTopics(topics.filter((x) => x !== value))} />
        ))}
        <Input className="h-9 w-48" aria-label={t('calls.desk.addTopic')} placeholder={t('calls.desk.addTopic')} value={topic} maxLength={60} onChange={(e) => setTopic(e.target.value)} onKeyDown={onTopicKey} onBlur={addTopic} />
      </div>
      <div className="flex justify-end">
        <Button type="button" loading={save.isPending} onClick={() => save.mutate()}>
          {t('common.save')}
        </Button>
      </div>
    </section>
  );
}

type CriterionRow = Criterion & { fresh?: boolean };

/** The quality card: the points a call is judged by, how much each counts, and which fail it. */
function Scorecard({ card }: { card: Criterion[] }) {
  const { t } = useTranslation();
  const client = useQueryClient();
  const [rows, setRows] = useState<CriterionRow[]>(card);
  const save = useMutation({
    mutationFn: () => {
      const taken = rows.filter((r) => !r.fresh).map((r) => r.key);
      return setCallScorecard(
        rows
          .filter((r) => r.label.trim())
          .map(({ fresh, ...r }) => {
            const key = fresh ? keyFrom(r.label, taken) : r.key;
            if (fresh) taken.push(key);
            return { ...r, key, label: r.label.trim() };
          }),
      );
    },
    onSuccess: async () => {
      toast.success(t('calls.desk.saved'));
      await client.invalidateQueries({ queryKey: POLICY_KEY });
    },
    onError: (err) => toast.error(errorMessage(t, err)),
  });
  const edit = (i: number, patch: Partial<CriterionRow>) => setRows(rows.map((r, at) => (at === i ? { ...r, ...patch } : r)));
  const total = rows.reduce((sum, r) => sum + r.weight, 0);
  return (
    <section className="flex flex-col gap-4 border-b border-border bg-surface px-5 py-5" aria-label={t('calls.review.card')}>
      <h2 className="text-sm font-medium">{t('calls.review.card')}</h2>
      <ul className="flex flex-col gap-2">
        {rows.map((row, i) => (
          <li key={row.fresh ? `new-${i}` : row.key} className="grid grid-cols-[minmax(0,1fr)_5rem_3rem] items-center gap-2 sm:grid-cols-[minmax(0,1fr)_5rem_3rem_auto_auto]">
            <Input aria-label={t('calls.review.point')} value={row.label} maxLength={120} onChange={(e) => edit(i, { label: e.target.value })} />
            <Input
              type="number"
              min={1}
              max={100}
              aria-label={t('calls.review.weight')}
              title={t('calls.review.weight')}
              value={row.weight}
              onChange={(e) => edit(i, { weight: Math.min(100, Math.max(1, Number.parseInt(e.target.value, 10) || 1)) })}
            />
            <span className="text-caption tabular-nums text-muted-foreground">%{Math.round((row.weight * 100) / total)}</span>
            <label className="flex items-center gap-2 text-sm">
              <Checkbox checked={row.critical} onCheckedChange={(on) => edit(i, { critical: on === true })} />
              {t('calls.review.critical')}
            </label>
            <IconButton variant="ghost" aria-label={t('calls.desk.remove')} onClick={() => setRows(rows.filter((_, at) => at !== i))}>
              <Trash2 className="h-4 w-4" aria-hidden="true" />
            </IconButton>
          </li>
        ))}
      </ul>
      <div className="flex justify-between gap-3">
        <Button type="button" variant="outline" size="sm" disabled={rows.length >= 20} onClick={() => setRows([...rows, { key: '', label: '', weight: 1, critical: false, fresh: true }])}>
          <Plus className="h-4 w-4" aria-hidden="true" />
          {t('calls.review.addPoint')}
        </Button>
        <Button type="button" loading={save.isPending} onClick={() => save.mutate()}>
          {t('common.save')}
        </Button>
      </div>
    </section>
  );
}

type FieldRow = FieldDef & { fresh?: boolean; optionsText: string };
type Draft = Omit<Scenario, 'version' | 'fields' | 'guide'> & { guideText: string; fields: FieldRow[]; fresh: boolean };

function draftOf(s: Scenario | null, language: string): Draft {
  return s
    ? { ...s, guideText: s.guide.join('\n'), fields: s.fields.map((f) => ({ ...f, optionsText: (f.options ?? []).join(', ') })), fresh: false }
    : { key: '', name: '', purpose: null, language, opening: '', goal: '', guideText: '', closing: '', fields: [], outcomes: [], active: true, fresh: true };
}

/** One scenario's editor: the script, the fields a call brings back, and the outcomes it may end with. */
function ScenarioDialog({ desk, languages, scenario, onClose }: { desk: Desk; languages: string[]; scenario: Scenario | null; onClose: () => void }) {
  const { t } = useTranslation();
  const client = useQueryClient();
  const [d, setD] = useState<Draft>(() => draftOf(scenario, languages[0] ?? 'tr'));
  const set = (patch: Partial<Draft>) => setD({ ...d, ...patch });
  const editField = (i: number, patch: Partial<FieldRow>) => set({ fields: d.fields.map((f, at) => (at === i ? { ...f, ...patch } : f)) });
  const save = useMutation({
    mutationFn: () => {
      const taken: string[] = d.fields.filter((f) => !f.fresh).map((f) => f.key);
      const fields: FieldDef[] = d.fields
        .filter((f) => f.label.trim())
        .map((f) => {
          const key = f.fresh ? keyFrom(f.label, taken) : f.key;
          if (f.fresh) taken.push(key);
          const options = f.kind === 'choice' ? f.optionsText.split(',').map((o) => o.trim()).filter(Boolean) : [];
          return { key, label: f.label.trim(), kind: f.kind, required: f.required, ...(options.length > 0 ? { options } : {}) };
        });
      return setCallScenario({
        key: d.fresh ? keyFrom(d.name, desk.scenarios.map((s) => s.key)) : d.key,
        name: d.name.trim(),
        purpose: d.purpose,
        language: d.language,
        opening: d.opening.trim(),
        goal: d.goal.trim(),
        guide: d.guideText.split('\n').map((g) => g.trim()).filter(Boolean),
        closing: d.closing.trim(),
        fields,
        outcomes: d.outcomes,
        active: d.active,
      });
    },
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
  const langs = languages.includes(d.language) ? languages : [...languages, d.language];
  return (
    <Dialog open onOpenChange={(open) => { if (!open && !save.isPending) onClose(); }}>
      <DialogContent className="max-h-[90dvh] overflow-y-auto sm:max-w-2xl" dismissible={!save.isPending}>
        <DialogHeader>
          <DialogTitle>{scenario ? scenario.name : t('calls.desk.newScenario')}</DialogTitle>
        </DialogHeader>
        <form className="flex flex-col gap-4" onSubmit={submit}>
          <div className="grid gap-3 sm:grid-cols-[minmax(0,2fr)_minmax(0,1fr)_minmax(0,1fr)]">
            <Field label={t('calls.desk.name')} required>
              {(ids) => <Input id={ids.id} required maxLength={60} value={d.name} onChange={(e) => set({ name: e.target.value })} />}
            </Field>
            <Field label={t('calls.columns.purpose')}>
              {(ids) => (
                <select id={ids.id} className={selectClass} value={d.purpose ?? ''} onChange={(e) => set({ purpose: (e.target.value || null) as CallPurpose | null })}>
                  <option value="">{t('calls.desk.anyPurpose')}</option>
                  {CALL_PURPOSES.map((p) => (
                    <option key={p} value={p}>{t(`calls.purposes.${p}`)}</option>
                  ))}
                </select>
              )}
            </Field>
            <Field label={t('calls.desk.language')}>
              {(ids) => (
                <select id={ids.id} className={selectClass} value={d.language} onChange={(e) => set({ language: e.target.value })}>
                  {langs.map((l) => (
                    <option key={l} value={l}>{l}</option>
                  ))}
                </select>
              )}
            </Field>
          </div>
          <Field label={t('calls.desk.goal')} required>
            {(ids) => <Input id={ids.id} required maxLength={300} value={d.goal} onChange={(e) => set({ goal: e.target.value })} />}
          </Field>
          <Field label={t('calls.desk.opening')}>
            {(ids) => <Textarea id={ids.id} rows={2} maxLength={300} value={d.opening} onChange={(e) => set({ opening: e.target.value })} />}
          </Field>
          <Field label={t('calls.desk.guide')}>
            {(ids) => <Textarea id={ids.id} rows={4} value={d.guideText} onChange={(e) => set({ guideText: e.target.value })} />}
          </Field>
          <Field label={t('calls.desk.closing')}>
            {(ids) => <Textarea id={ids.id} rows={2} maxLength={300} value={d.closing} onChange={(e) => set({ closing: e.target.value })} />}
          </Field>
          <fieldset className="flex flex-col gap-2">
            <legend className="mb-1 text-sm font-medium">{t('calls.desk.fields')}</legend>
            {d.fields.map((f, i) => (
              <div key={f.fresh ? `new-${i}` : f.key} className="grid items-center gap-2 sm:grid-cols-[minmax(0,1.3fr)_minmax(0,0.9fr)_minmax(0,1.2fr)_auto_auto]">
                <Input aria-label={t('calls.desk.label')} maxLength={60} value={f.label} onChange={(e) => editField(i, { label: e.target.value })} />
                <select className={selectClass} aria-label={t('calls.desk.kind')} value={f.kind} onChange={(e) => editField(i, { kind: e.target.value as FieldKind })}>
                  {FIELD_KINDS.map((k) => (
                    <option key={k} value={k}>{t(`calls.desk.kinds.${k}`)}</option>
                  ))}
                </select>
                <Input aria-label={t('calls.desk.options')} placeholder={t('calls.desk.options')} disabled={f.kind !== 'choice'} value={f.kind === 'choice' ? f.optionsText : ''} onChange={(e) => editField(i, { optionsText: e.target.value })} />
                <label className="flex items-center gap-2 text-sm">
                  <Checkbox checked={f.required} onCheckedChange={(on) => editField(i, { required: on === true })} />
                  {t('calls.desk.required')}
                </label>
                <IconButton variant="ghost" aria-label={t('calls.desk.remove')} onClick={() => set({ fields: d.fields.filter((_, at) => at !== i) })}>
                  <Trash2 className="h-4 w-4" aria-hidden="true" />
                </IconButton>
              </div>
            ))}
            <div>
              <Button type="button" variant="outline" size="sm" onClick={() => set({ fields: [...d.fields, { key: '', label: '', kind: 'text', required: false, optionsText: '', fresh: true }] })}>
                <Plus className="h-4 w-4" aria-hidden="true" />
                {t('calls.desk.addField')}
              </Button>
            </div>
          </fieldset>
          {desk.outcomes.length > 0 && (
            <fieldset className="flex flex-wrap gap-3">
              <legend className="mb-1 text-sm font-medium">{t('calls.desk.allowedOutcomes')}</legend>
              {desk.outcomes.map((o) => (
                <label key={o.key} className="flex items-center gap-2 text-sm">
                  <Checkbox
                    checked={d.outcomes.includes(o.key)}
                    onCheckedChange={(on) => set({ outcomes: on === true ? [...d.outcomes, o.key] : d.outcomes.filter((k) => k !== o.key) })}
                  />
                  {o.label}
                </label>
              ))}
            </fieldset>
          )}
          <label className="flex items-center gap-3 text-sm">
            <Switch checked={d.active} onCheckedChange={(on) => set({ active: on })} />
            {t('calls.desk.active')}
          </label>
          <DialogFooter>
            <Button type="button" variant="outline" disabled={save.isPending} onClick={onClose}>
              {t('common.cancel')}
            </Button>
            <Button type="submit" loading={save.isPending} disabled={!d.name.trim() || !d.goal.trim()}>
              {t('common.save')}
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}

/** The call desk: the workspace's scenarios, and its own outcomes and topics. */
export function CallsDesk() {
  const { t } = useTranslation();
  const policy = useQuery({ queryKey: POLICY_KEY, queryFn: getCallPolicy });
  const [editing, setEditing] = useState<Scenario | 'new' | null>(null);
  const desk = policy.data?.desk;
  return (
    <QueryState query={policy}>
      {desk && policy.data && (
        <>
          <section className="flex flex-col gap-3 border-b border-border bg-surface px-5 py-5" aria-label={t('calls.desk.scenarios')}>
            <div className="flex items-center justify-between gap-3">
              <h2 className="text-sm font-medium">{t('calls.desk.scenarios')}</h2>
              <Button size="sm" onClick={() => setEditing('new')}>
                <Plus className="h-4 w-4" aria-hidden="true" />
                {t('calls.desk.newScenario')}
              </Button>
            </div>
            <ul className="grid gap-3 sm:grid-cols-2 xl:grid-cols-3">
              {desk.scenarios.map((s) => (
                <li key={s.key}>
                  <button type="button" onClick={() => setEditing(s)} className={`flex w-full flex-col gap-2 rounded-md border border-border px-4 py-3 text-left hover:bg-surface-muted focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring ${s.active ? '' : 'opacity-60'}`}>
                    <span className="flex items-center gap-2">
                      <span className="min-w-0 flex-1 truncate font-medium">{s.name}</span>
                      <Badge size="sm" tone="neutral">v{s.version}</Badge>
                      {!s.active && <Badge size="sm" tone="neutral">{t('calls.desk.retired')}</Badge>}
                    </span>
                    <span className="line-clamp-2 text-sm text-muted-foreground">{s.goal}</span>
                    <span className="flex flex-wrap gap-1">
                      {s.fields.map((f) => (
                        <Tag key={f.key} size="sm" label={f.required ? `${f.label} *` : f.label} />
                      ))}
                    </span>
                  </button>
                </li>
              ))}
            </ul>
          </section>
          <Outcomes key={JSON.stringify([desk.outcomes, desk.topics])} desk={desk} />
          <Scorecard key={JSON.stringify(desk.scorecard)} card={desk.scorecard ?? []} />
          {editing && (
            <ScenarioDialog desk={desk} languages={policy.data.languages} scenario={editing === 'new' ? null : editing} onClose={() => setEditing(null)} />
          )}
        </>
      )}
    </QueryState>
  );
}
