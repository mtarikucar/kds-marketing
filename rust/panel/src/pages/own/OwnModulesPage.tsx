import { useState, type ReactNode } from 'react';
import { useMutation } from '@tanstack/react-query';
import { useTranslation } from 'react-i18next';
import { AlertTriangle, ArrowRight, CheckCircle2, CircleOff, Database, Download, Undo2 } from 'lucide-react';
import { Link } from 'react-router-dom';
import { allRecords, undoVersion, type OwnCodeState, type OwnProposal } from '@/api/ownCode';
import { QueryState } from '@/components/QueryState';
import { Badge, Button, ConfirmDialog, PageHeader, cn, toast } from '@/components/ui';
import { formatDateTime, formatRelative } from '@/lib/format';
import { useModules } from '@/lib/modules';
import { saveFile } from '@/lib/save';
import { ownCodeError, ownPath, plainly, useOwnCodeState } from '@/lib/ownCode';
import { fill } from '@/pages/guide/words';
import { ProposalCard, useAnswer, useNames } from './OwnProposal';
import { useOwnWords } from './words';

function Section({ title, children }: { title: string; children: ReactNode }) {
  return <section className="flex flex-col gap-3"><h2 className="text-base font-semibold">{title}</h2>{children}</section>;
}
const LIST = 'divide-y divide-border rounded-lg border border-border bg-surface';
const ROW = 'flex items-start gap-3 px-4 py-3';

const FIRST = 5;
/** A list that shows its first rows, and the rest when asked. */
function Rows<T>({ of, row }: { of: T[]; row: (item: T) => ReactNode }) {
  const copy = useOwnWords();
  const [all, setAll] = useState(false);
  return <>
    <ul className={LIST}>{(all ? of : of.slice(0, FIRST)).map(row)}</ul>
    {!all && of.length > FIRST && <Button variant="ghost" size="sm" className="self-start" onClick={() => setAll(true)}>{fill(copy.more, { n: of.length })}</Button>}
  </>;
}

function Running({ state }: { state: OwnCodeState }) {
  const copy = useOwnWords();
  const nameOf = useNames();
  const modules = useModules().data;
  return (
    <Section title={copy.running}>
      <ul className={LIST}>{state.modules.filter((m) => !state.removed.includes(m.key) && !state.stopped[m.key]).map((m) => {
        const path = ownPath(m, modules);
        const body = <>
          <CheckCircle2 className="mt-0.5 h-4 w-4 shrink-0 text-success" aria-hidden="true" />
          <span className="min-w-0 flex-1"><span className="block text-sm font-medium">{m.title}</span><span className="block text-xs text-muted-foreground">{m.place ? `${nameOf(m.place)} · ` : ''}{m.about}</span></span>
          {path && <ArrowRight className="mt-0.5 h-4 w-4 shrink-0 text-muted-foreground" aria-hidden="true" />}
        </>;
        return <li key={m.key}>{path ? <Link to={path} className={cn(ROW, 'hover:bg-surface-muted')}>{body}</Link> : <div className={ROW}>{body}</div>}</li>;
      })}</ul>
    </Section>
  );
}

/** Modules that do not run because they, or the module they join, were removed from Jeeta's list. */
function Removed({ state }: { state: OwnCodeState }) {
  const copy = useOwnWords();
  return (
    <Section title={copy.removed}>
      <ul className={LIST}>{state.modules.filter((m) => state.removed.includes(m.key)).map((m) => (
        <li key={m.key} className={ROW}>
          <CircleOff className="mt-0.5 h-4 w-4 shrink-0 text-muted-foreground" aria-hidden="true" />
          <span className="min-w-0 flex-1"><span className="block text-sm font-medium">{m.title}</span><span className="block text-xs text-muted-foreground">{m.about}</span></span>
        </li>
      ))}</ul>
    </Section>
  );
}

/** Modules from the store that Jeeta stopped in every business, with why. */
function Stopped({ state }: { state: OwnCodeState }) {
  const copy = useOwnWords();
  return (
    <Section title={copy.stopped}>
      <ul className={LIST}>{state.modules.filter((m) => state.stopped[m.key]).map((m) => (
        <li key={m.key} className={ROW}>
          <AlertTriangle className="mt-0.5 h-4 w-4 shrink-0 text-warning" aria-hidden="true" />
          <span className="min-w-0 flex-1"><span className="block text-sm font-medium">{m.title}</span><span className="block text-xs text-muted-foreground">{state.stopped[m.key]}</span></span>
        </li>
      ))}</ul>
    </Section>
  );
}

/** What modules from the store keep here: to take along, and when it ends for one that is gone. */
function Records({ state }: { state: OwnCodeState }) {
  const copy = useOwnWords();
  const { t } = useTranslation();
  const save = useMutation({ onError: (error) => { toast.error(ownCodeError(t, error)); }, mutationFn: async (r: OwnCodeState['records'][number]) => {
    const name = r.title.replace(/[^\p{L}\p{N}]+/gu, '-').replace(/^-|-$/g, '') || 'records';
    saveFile(`${name}.json`, 'application/json', JSON.stringify(await allRecords(r.offer_id), null, 2));
  } });
  return (
    <Section title={copy.records}>
      <ul className={LIST}>{state.records.map((r) => (
        <li key={r.offer_id} className={cn(ROW, 'items-center')}>
          <Database className="h-4 w-4 shrink-0 text-muted-foreground" aria-hidden="true" />
          <span className="min-w-0 flex-1"><span className="block text-sm font-medium">{r.title}</span>{r.deleted_at && <span className="block text-xs text-warning">{fill(copy.deletedAt, { when: formatDateTime(r.deleted_at) })}</span>}</span>
          <Button variant="outline" size="sm" aria-label={`${copy.download}: ${r.title}`} disabled={save.isPending} onClick={() => save.mutate(r)}><Download className="h-4 w-4" aria-hidden="true" />{copy.download}</Button>
        </li>
      ))}</ul>
    </Section>
  );
}

function Faults({ state }: { state: OwnCodeState }) {
  const copy = useOwnWords();
  const nameOf = useNames();
  // What failed is named as the module tells it, never by its name in the code.
  const said = (f: OwnCodeState['faults'][number]) => {
    const module = state.modules.find((m) => m.key === f.module);
    const part = module && [...module.functions, ...module.does].find((p) => p.name === f.what);
    return [module?.title, part?.about].filter(Boolean).join(': ') || nameOf(f.module);
  };
  return (
    <Section title={copy.faults}>
      <Rows of={state.faults} row={(f) => (
        <li key={`${f.module}.${f.what}.${f.error}`} className={ROW}>
          <AlertTriangle className="mt-0.5 h-4 w-4 shrink-0 text-warning" aria-hidden="true" />
          <span className="min-w-0 flex-1"><span className="block text-sm font-medium">{said(f)}</span><span className="block whitespace-pre-line text-xs text-muted-foreground">{plainly(f.error)}</span></span>
          <span className="shrink-0 text-end text-xs text-muted-foreground">{formatRelative(f.at)}{f.times > 1 && <span className="block">{fill(copy.times, { n: f.times })}</span>}</span>
        </li>
      )} />
    </Section>
  );
}

function History({ state }: { state: OwnCodeState }) {
  const copy = useOwnWords();
  const [asking, setAsking] = useState(false);
  const now = state.versions.find((v) => v.n === state.version);
  const undo = useAnswer(undoVersion, () => { setAsking(false); toast.success(copy.undone); });
  return (
    <Section title={copy.history}>
      <Rows of={state.versions} row={(v) => (
        <li key={v.n} className={ROW}>
          <span className="min-w-0 flex-1">
            <span className="flex flex-wrap items-center gap-x-2 gap-y-1 text-sm font-medium">{v.title}{v === now && <Badge tone="success" size="sm">{copy.now}</Badge>}</span>
            {v.reason && <span className="line-clamp-2 text-xs text-muted-foreground">{v.reason}</span>}
            <span className="block text-xs text-muted-foreground">{v.by} · {formatRelative(v.at)}</span>
          </span>
          {state.may_decide && v === now && <Button variant="outline" size="sm" className="shrink-0" onClick={() => setAsking(true)}><Undo2 className="h-4 w-4" aria-hidden="true" />{copy.undo}</Button>}
        </li>
      )} />
      {now && <ConfirmDialog open={asking} onOpenChange={setAsking} title={copy.undoTitle} description={fill(copy.undoBody, { title: now.title })} confirmLabel={copy.undo} loading={undo.isPending} onConfirm={() => undo.mutate(now.n)} />}
    </Section>
  );
}

function Others({ decided }: { decided: OwnProposal[] }) {
  const copy = useOwnWords();
  return (
    <Section title={copy.others}>
      <Rows of={decided} row={(p) => {
        // A trial that failed says where; the rest say why.
        const why = p.status === 'failed' ? plainly(p.report.steps.find((s) => !s.ok)?.detail ?? '') : p.note;
        return <li key={p.id} className={ROW}>
          <span className="min-w-0 flex-1">
            <span className="block text-sm font-medium">{p.title}</span>
            <span className="line-clamp-3 text-xs text-muted-foreground">{copy.status[p.status]}{why ? `: ${why}` : ''}</span>
          </span>
          <span className="shrink-0 text-end text-xs text-muted-foreground">{formatRelative(p.decided_at ?? p.at)}{p.decided_by && <span className="block">{p.decided_by}</span>}</span>
        </li>;
      }} />
    </Section>
  );
}

/** What the business had made for itself: what waits for its owner, what runs, and what ran before. */
export function OwnModulesPage() {
  const copy = useOwnWords();
  const query = useOwnCodeState();
  const state = query.data;
  const stopped = Object.keys(state?.stopped ?? {}).length;
  const others = state?.decided.filter((p) => p.status !== 'live') ?? [];
  return (
    <div className="flex min-w-0 flex-col gap-6 [overflow-wrap:anywhere]">
      <PageHeader title={copy.title} />
      <QueryState query={query} keepOnError>
        {state && <div className="flex min-w-0 max-w-5xl flex-col gap-8">
          {state.waiting.length ? <Section title={state.may_decide ? copy.waiting : copy.waitingOwner}>{state.waiting.map((p) => <ProposalCard key={p.id} proposal={p} mayDecide={state.may_decide} />)}</Section>
            : <p className="text-sm text-muted-foreground">{copy.nothing}</p>}
          {state.modules.length > state.removed.length + stopped && <Running state={state} />}
          {stopped > 0 && <Stopped state={state} />}
          {state.removed.length > 0 && <Removed state={state} />}
          {state.records.length > 0 && <Records state={state} />}
          {state.faults.length > 0 && <Faults state={state} />}
          {state.versions.length > 0 && <History state={state} />}
          {others.length > 0 && <Others decided={others} />}
        </div>}
      </QueryState>
    </div>
  );
}
