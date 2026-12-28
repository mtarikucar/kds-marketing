import { useEffect, useRef, useState } from 'react';
import { useMutation, useQueryClient } from '@tanstack/react-query';
import { AlertTriangle, ArrowRight, BellRing, Check, CheckCircle2, CircleDashed, CircleDot, XCircle, Eye, EyeOff, Lightbulb, Loader2, PencilLine, Send, Undo2, Zap } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { Link } from 'react-router-dom';
import { answerProposal, seenDirector, takeBack, tellDirector, type Decision, type DirectorPageOut, type MapStep, type OwnModule, type Proposal } from '@/api/director';
import { Badge, Button, Callout, Card, ConfirmDialog, Dialog, DialogContent, DialogDescription, DialogHeader, DialogTitle, PageHeader, Textarea, cn, lineTab, toast } from '@/components/ui';
import { QueryState } from '@/components/QueryState';
import { MODULE_ICONS } from '@/layout/place';
import { directorError, useDirector } from '@/lib/director';
import { formatRelative } from '@/lib/format';
import { modulePath, useModules } from '@/lib/modules';
import { fill } from '@/pages/guide/words';
import { OwnScreen } from './OwnScreen';
import { useDirectorWords } from './words';

/** Every answer may change modules, tabs and records, so everything is read again. */
function useAnswer<V, R>(act: (value: V) => Promise<R>, done?: (result: R, value: V) => void) {
  const client = useQueryClient();
  const { t } = useTranslation();
  return useMutation({
    mutationFn: act,
    onSuccess: async (result: R, value: V) => { done?.(result, value); await client.invalidateQueries(); },
    onError: (error) => { toast.error(directorError(t, error)); },
  });
}

/** The names of Jeeta's modules by id. */
function useNames() {
  const modules = useModules().data?.modules ?? [];
  return (id: string | null) => modules.find((m) => m.blueprint.id === id)?.blueprint.name ?? id ?? '';
}

function Heading({ children }: { children: string }) {
  return <h2 className="text-base font-semibold">{children}</h2>;
}

/** What it uses, once per module or other system: looks only, or also changes. */
function Touches({ touches }: { touches: Proposal['touches'] }) {
  const copy = useDirectorWords();
  const nameOf = useNames();
  const byModule = new Map<string, boolean>();
  for (const { module, system, write } of touches) {
    const at = module ?? system;
    if (at) byModule.set(at, (byModule.get(at) ?? false) || write);
  }
  if (!byModule.size) return null;
  return <ul className="flex flex-wrap gap-2">{[...byModule].map(([id, write]) => {
    const Icon = MODULE_ICONS[id] ?? Eye;
    return <li key={id}><Badge tone={write ? 'warning' : 'neutral'}><Icon className="h-3.5 w-3.5" aria-hidden="true" />{nameOf(id)}: {id === 'Claude' ? copy.thinks : write ? copy.writes : copy.reads}</Badge></li>;
  })}</ul>;
}

function Preview({ proposal, open, onOpenChange }: { proposal: Proposal; open: boolean; onOpenChange: (open: boolean) => void }) {
  const copy = useDirectorWords();
  const nameOf = useNames();
  const screens = proposal.report?.screens ?? [];
  const [at, setAt] = useState(screens[0]?.[0]);
  const toolModule = (tool: string) => nameOf(proposal.touches.find((touch) => touch.tool === tool)?.module ?? null);
  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent className="max-w-4xl">
        <DialogHeader>
          <DialogTitle>{proposal.title}</DialogTitle>
          <DialogDescription>{copy.trying}</DialogDescription>
        </DialogHeader>
        {screens.length > 1 && <div role="group" aria-label={copy.views} className="flex gap-5 overflow-x-auto border-b border-border">{screens.map(([name, title]) => (
          <button key={name} type="button" aria-pressed={at === name} onClick={() => setAt(name)} className={lineTab(at === name)}>{title}</button>
        ))}</div>}
        {proposal.module && at && <OwnScreen key={at} module={proposal.module} name={at} preview={proposal.id} toolModule={toolModule} />}
      </DialogContent>
    </Dialog>
  );
}

/** What the one that did not write the proposal found when trying it. */
function SecondLook({ faults }: { faults: Proposal['faults'] }) {
  const copy = useDirectorWords();
  if (faults) return (
    <details className="text-sm">
      <summary className="inline-flex cursor-pointer list-none items-center gap-1.5 rounded-sm text-warning focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring [&::-webkit-details-marker]:hidden"><AlertTriangle className="h-4 w-4" aria-hidden="true" /><span className="underline underline-offset-4">{copy.faults}</span></summary>
      <p className="mt-3 max-w-3xl whitespace-pre-line border-s-2 border-border ps-3 leading-6">{faults}</p>
    </details>
  );
  const seen = faults === '';
  const Icon = seen ? CheckCircle2 : Eye;
  return <p className={cn('flex items-center gap-1.5 text-sm', seen ? 'text-success' : 'text-muted-foreground')}><Icon className="h-4 w-4 shrink-0" aria-hidden="true" />{seen ? copy.fine : copy.unseen}</p>;
}

function ProposalCard({ proposal, place, mayDecide }: { proposal: Proposal; place: string | null | undefined; mayDecide: boolean }) {
  const { t, i18n } = useTranslation();
  const copy = useDirectorWords();
  const nameOf = useNames();
  const [refusing, setRefusing] = useState(false);
  const [why, setWhy] = useState('');
  const [trying, setTrying] = useState(false);
  const answer = useAnswer((v: { yes: boolean; why: string }) => answerProposal(proposal.id, v.yes, v.why), (out, v) => {
    const say = out.status === 'stale' || out.status === 'failed' ? toast.error : toast.success;
    if (v.yes) say(copy.status[out.status]);
  });
  const { report, payload } = proposal;
  const idea = proposal.kind === 'idea';
  const Icon = idea ? Lightbulb : PencilLine;
  return (
    <Card id={`oneri-${proposal.id}`} className="flex scroll-mt-24 flex-col gap-4 p-5" data-testid={`proposal-${proposal.id}`}>
      <div className="flex items-start gap-3">
        <span className="flex h-9 w-9 shrink-0 items-center justify-center rounded-md bg-primary/10 text-primary" title={idea ? copy.idea : copy.change}><Icon className="h-5 w-5" aria-label={idea ? copy.idea : copy.change} /></span>
        <div className="min-w-0 flex-1">
          <h3 className="text-base font-semibold">{proposal.title}</h3>
          <p className="text-xs text-muted-foreground">{formatRelative(proposal.at, i18n.language)}</p>
        </div>
      </div>
      {!idea && <p className="max-w-3xl whitespace-pre-line text-sm leading-6">{proposal.reason}</p>}
      {idea && payload && <dl className="flex max-w-3xl flex-col gap-3">{([[copy.evidence, payload.evidence], [copy.firstStep, payload.first_step], [copy.measure, payload.measure]] as const).map(([label, text]) => text && (
        <div key={label} className="grid gap-x-4 sm:grid-cols-[7rem_1fr]"><dt className="text-xs font-medium leading-6 text-muted-foreground">{label}</dt><dd className="whitespace-pre-line text-sm leading-6">{text}</dd></div>
      ))}</dl>}
      {report && <>
        {place !== undefined && <p className="flex items-center gap-2 text-sm font-medium"><ArrowRight className="h-4 w-4 text-primary" aria-hidden="true" />{place ? fill(copy.opensIn, { module: nameOf(place) }) : copy.opensAlone}</p>}
        {!!report.does?.length && <div className="flex gap-2 text-sm"><Zap className="mt-1 h-4 w-4 shrink-0 text-primary" aria-hidden="true" /><div><p className="font-medium leading-6">{copy.itself}</p><ul className="max-w-3xl leading-6">{report.does.map((d) => <li key={d}>{d}</li>)}</ul></div></div>}
        <Touches touches={proposal.touches} />
        {report.warnings.map((w) => <Callout key={w} tone="warning">{w}</Callout>)}
        <details className="text-sm">
          <summary className="inline-flex cursor-pointer list-none items-center gap-1.5 rounded-sm text-success focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring [&::-webkit-details-marker]:hidden"><CheckCircle2 className="h-4 w-4" aria-hidden="true" /><span className="underline-offset-4 hover:underline">{fill(copy.passed, { n: report.steps.length })}</span></summary>
          <ul className="mt-3 space-y-1.5 border-s-2 border-border ps-3">{report.steps.map((s) => <li key={s.step}><span className="font-medium">{s.step}</span> <span className="text-muted-foreground">{s.detail}</span></li>)}</ul>
        </details>
      </>}
      <SecondLook faults={proposal.faults} />
      {mayDecide && (refusing ? (
        <form className="flex flex-col gap-3" onSubmit={(e) => { e.preventDefault(); answer.mutate({ yes: false, why }); }}>
          <Textarea autoFocus aria-label={copy.why} placeholder={copy.why} value={why} maxLength={500} rows={2} onChange={(e) => setWhy(e.target.value)} />
          <div className="flex gap-2"><Button type="submit" variant="outline" loading={answer.isPending}>{copy.sendNo}</Button><Button type="button" variant="ghost" onClick={() => setRefusing(false)}>{copy.back}</Button></div>
        </form>
      ) : (
        <div className="flex flex-wrap items-center gap-2">
          <Button loading={answer.isPending} onClick={() => answer.mutate({ yes: true, why: '' })}><Check className="h-4 w-4" aria-hidden="true" />{copy.yes}</Button>
          <Button variant="outline" disabled={answer.isPending} onClick={() => setRefusing(true)}>{copy.no}</Button>
          {!!report?.screens.length && <Button variant="ghost" onClick={() => setTrying(true)}><Eye className="h-4 w-4" aria-hidden="true" />{copy.try}</Button>}
        </div>
      ))}
      {trying && <Preview proposal={proposal} open onOpenChange={setTrying} />}
      <span className="sr-only" role="status">{answer.isError ? directorError(t, answer.error) : ''}</span>
    </Card>
  );
}

const COVER: Record<MapStep['state'], { icon: typeof Eye; tone: string; bar: string }> = {
  covered: { icon: CheckCircle2, tone: 'text-success', bar: 'bg-success' },
  partial: { icon: CircleDot, tone: 'text-warning', bar: 'bg-warning' },
  missing: { icon: CircleDashed, tone: 'text-danger', bar: 'bg-danger' },
  unseen: { icon: EyeOff, tone: 'text-muted-foreground', bar: 'bg-muted-foreground' },
};

/** What waits for the owner: first what closes the step that hurts most, then the rest as it came. */
function inOrder({ waiting, map_first }: DirectorPageOut) {
  const place = (p: Proposal) => { const i = map_first.indexOf(p.step ?? ''); return i < 0 ? map_first.length : i; };
  return [...waiting].sort((a, b) => place(a) - place(b));
}

/** How the business really runs, from its first step to its last, and where the system lets go of it. */
function BusinessMap({ page }: { page: DirectorPageOut }) {
  const { i18n } = useTranslation();
  const copy = useDirectorWords();
  const { map } = page;
  const [at, setAt] = useState<string>();
  // What needs the owner first: a step with something prepared, else the one that hurts most.
  const prepared = (key: string) => page.waiting.find((p) => p.step === key);
  const [worst] = page.map_first;
  const next = page.map_first.find(prepared) ?? worst;
  const shown = map.find((s) => s.key === (at ?? next)) ?? map[0];
  const ready = shown && prepared(shown.key);
  return (
    <section className="flex flex-col gap-3">
      <div className="flex flex-wrap items-baseline justify-between gap-x-4 gap-y-1">
        <Heading>{copy.map}</Heading>
        {shown && <p className="text-xs text-muted-foreground">{fill(copy.carried, { n: map.length, done: map.filter((s) => s.state === 'covered').length })}{page.map_at && ` · ${formatRelative(page.map_at, i18n.language)}`}</p>}
      </div>
      {!shown ? <p className="flex items-center gap-2 rounded-lg border border-dashed border-border px-4 py-6 text-sm text-muted-foreground">{page.open && page.busy === 'looking' ? <><Loader2 className="h-4 w-4 animate-spin motion-reduce:animate-none" aria-hidden="true" />{copy.mapping}</> : copy.mapNone}</p> : (
        <div className="overflow-hidden rounded-lg border border-border bg-surface">
          <ol className="-me-px grid grid-cols-2 sm:grid-cols-3 lg:grid-cols-4 xl:grid-cols-6">{map.map((s, i) => {
            const { icon: Icon, tone, bar } = COVER[s.state];
            const on = s.key === shown.key;
            return <li key={s.key} className="flex border-b border-e border-border">
              <button type="button" aria-pressed={on} onClick={() => setAt(s.key)} className={cn('relative flex w-full flex-col gap-1.5 px-3 pb-3 pt-4 text-start hover:bg-surface-muted focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-ring', on && 'bg-surface-muted')}>
                <span className={cn('absolute inset-x-0 top-0', on ? 'h-1.5' : 'h-1', bar)} aria-hidden="true" />
                <span className="flex items-center gap-1.5 text-xs text-muted-foreground"><Icon className={cn('h-4 w-4 shrink-0', tone)} aria-hidden="true" />{i + 1}{prepared(s.key) && <Lightbulb className="ms-auto h-4 w-4 text-primary" aria-label={copy.closing} />}</span>
                <span className="text-sm font-medium leading-5">{s.title}</span>
                {s.key === worst && <span className="self-start rounded-sm bg-danger/10 px-1.5 py-0.5 text-xs font-medium text-danger">{copy.worst}</span>}
                <span className="mt-auto text-xs text-muted-foreground">{copy.cover[s.state]}{s.count !== null && ` · ${fill(copy.now, { n: s.count })}`}</span>
              </button>
            </li>;
          })}</ol>
          <div className="flex flex-col gap-3 p-4" aria-live="polite">
            <p className="text-sm leading-6"><span className="font-semibold">{shown.title}:</span> {shown.how}</p>
            {shown.gap && <dl><dt className="text-xs font-medium text-muted-foreground">{copy.gap}</dt><dd className="mt-0.5 max-w-3xl whitespace-pre-line text-sm leading-6">{shown.gap}</dd></dl>}
            {ready && <a href={`#oneri-${ready.id}`} className="inline-flex items-center gap-2 self-start text-sm font-medium text-primary underline-offset-4 hover:underline"><Lightbulb className="h-4 w-4" aria-hidden="true" />{ready.title}</a>}
          </div>
        </div>
      )}
    </section>
  );
}

/** The director's words, with what it set in bold. */
function Said({ text }: { text: string }) {
  return text.split(/\*\*(.+?)\*\*/).map((part, i) => (i % 2 ? <strong key={i} className="font-semibold">{part}</strong> : part));
}

/** The conversation with the director: written at any moment, answered here. */
function Talk({ page }: { page: DirectorPageOut }) {
  const { i18n } = useTranslation();
  const copy = useDirectorWords();
  const [text, setText] = useState('');
  const list = useRef<HTMLDivElement>(null);
  const tell = useAnswer(tellDirector, () => setText(''));
  const last = page.talk.at(-1);
  const waits = page.owes || (page.open && page.busy === 'answering');
  const [newest, answered] = [last?.id, last?.mine];
  useEffect(() => {
    const box = list.current;
    if (!box) return;
    // An answer is read from its first line, however long it is.
    const said = answered && !waits ? box.querySelector<HTMLElement>('[data-last]') : null;
    box.scrollTop = said ? said.offsetTop - box.offsetTop - 12 : box.scrollHeight;
  }, [newest, answered, waits]);
  const send = () => { if (text.trim() && !tell.isPending) tell.mutate(text.trim()); };
  return (
    <section className="flex flex-col gap-3 max-lg:order-2">
      <Heading>{copy.talk}</Heading>
      <div className="overflow-hidden rounded-lg border border-border bg-surface">
        {(page.talk.length > 0 || waits) && <div ref={list} role="log" aria-label={copy.talk} tabIndex={0} className="flex max-h-[26rem] flex-col gap-3 overflow-y-auto p-3 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-ring">
          {page.talk.map((m) => (
            <div key={m.id} data-last={m.id === newest || undefined} className={cn('flex max-w-[88%] flex-col gap-1', m.mine ? 'self-start' : 'items-end self-end')}>
              <p className={cn('whitespace-pre-line rounded-lg px-3 py-2 text-sm leading-6', m.mine ? 'bg-surface-muted' : 'bg-primary/10')}>{m.mine ? <Said text={m.text} /> : m.text}</p>
              <span className="px-1 text-xs text-muted-foreground">{!m.mine && m.by ? `${m.by} · ` : ''}{formatRelative(m.at, i18n.language)}</span>
            </div>
          ))}
          {waits && <p className="flex items-center gap-2 text-xs text-muted-foreground">{page.open ? <><Loader2 className="h-3.5 w-3.5 animate-spin motion-reduce:animate-none" aria-hidden="true" />{copy.answering}</> : copy.waits}</p>}
        </div>}
        {page.may_decide && <form onSubmit={(e) => { e.preventDefault(); send(); }} className="flex items-end gap-2 border-t border-border p-2 first:border-t-0">
          <Textarea aria-label={copy.write} placeholder={copy.write} rows={2} maxLength={4000} className="min-h-0 flex-1 resize-none" value={text} onChange={(e) => setText(e.target.value)}
            onKeyDown={(e) => { if (e.key === 'Enter' && !e.shiftKey && !e.nativeEvent.isComposing) { e.preventDefault(); send(); } }} />
          <Button type="submit" aria-label={copy.send} loading={tell.isPending} disabled={!text.trim()}><Send className="h-4 w-4" aria-hidden="true" /></Button>
        </form>}
      </div>
    </section>
  );
}

/** Where a module of the business is used: its tab on a Jeeta page, or its own page. */
function useWhere() {
  const modules = useModules().data?.modules ?? [];
  return (own: OwnModule): string => {
    const home = modules.find((m) => m.blueprint.id === (own.place ?? own.key));
    if (!home) return '/';
    return own.place && own.screens.length ? `${modulePath(home)}?gorunum=${own.key}.${own.screens[0].name}` : modulePath(home);
  };
}

const CALLED = 5;
/** What the modules the owner approved call them for, as long as it is so. */
function Alerts({ page }: { page: DirectorPageOut }) {
  const { i18n } = useTranslation();
  const copy = useDirectorWords();
  const where = useWhere();
  const [all, setAll] = useState(false);
  const alerts = page.alerts ?? [];
  if (!alerts.length) return null;
  return (
    <section className="flex flex-col gap-3">
      <Heading>{copy.alerts}</Heading>
      <ul className="divide-y divide-border rounded-lg border border-border bg-surface">{(all ? alerts : alerts.slice(0, CALLED)).map((a) => {
        const own = page.modules.find((m) => m.key === a.module);
        return <li key={`${a.module}.${a.watch}.${a.key}`}><Link to={own ? where(own) : '/director'} className="flex items-center gap-3 px-4 py-3 hover:bg-surface-muted">
          <BellRing className="h-4 w-4 shrink-0 text-warning" aria-hidden="true" />
          <span className="min-w-0 flex-1"><span className="block text-sm font-medium">{a.title}</span><span className="block text-xs text-muted-foreground">{own ? `${own.title} · ` : ''}{formatRelative(a.at, i18n.language)}</span></span>
          <ArrowRight className="h-4 w-4 shrink-0 text-muted-foreground" aria-hidden="true" />
        </Link></li>;
      })}</ul>
      {!all && alerts.length > CALLED && <Button variant="ghost" className="-ms-4 self-start" onClick={() => setAll(true)}>{fill(copy.more, { n: alerts.length })}</Button>}
    </section>
  );
}

function Done({ page }: { page: DirectorPageOut }) {
  const { i18n } = useTranslation();
  const copy = useDirectorWords();
  const where = useWhere();
  const nameOf = useNames();
  const [asking, setAsking] = useState(false);
  const last = page.versions[0];
  const undo = useAnswer(takeBack, () => { setAsking(false); toast.success(copy.undone); });
  const others = page.decided.filter((d) => d.status !== 'live');
  if (!page.modules.length && !others.length && !last) return null;
  return (
    <section className="flex flex-col gap-3 max-lg:order-3">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <Heading>{copy.done}</Heading>
        {page.may_decide && last && <Button variant="ghost" size="sm" onClick={() => setAsking(true)}><Undo2 className="h-4 w-4" aria-hidden="true" />{copy.undo}</Button>}
      </div>
      <ul className="divide-y divide-border rounded-lg border border-border bg-surface">
        {page.modules.map((m) => (
          <li key={m.key}><Link to={where(m)} className="flex items-center gap-3 px-4 py-3 hover:bg-surface-muted">
            <CheckCircle2 className="h-4 w-4 shrink-0 text-success" aria-label={copy.status.live} />
            <span className="min-w-0 flex-1"><span className="block text-sm font-medium">{m.title}</span><span className="block text-xs text-muted-foreground">{m.place ? `${nameOf(m.place)} · ` : ''}{m.about}</span></span>
            <ArrowRight className="h-4 w-4 shrink-0 text-muted-foreground" aria-hidden="true" />
          </Link></li>
        ))}
        {others.map((d) => <Decided key={d.id} decision={d} when={formatRelative(d.decided_at, i18n.language)} />)}
      </ul>
      <ConfirmDialog open={asking} onOpenChange={setAsking} title={copy.undoTitle} description={last && fill(copy.undoBody, { title: last.title })} confirmLabel={copy.undo} loading={undo.isPending} onConfirm={() => undo.mutate(last.n)} />
    </section>
  );
}

function Decided({ decision, when }: { decision: Decision; when: string }) {
  const copy = useDirectorWords();
  const good = decision.status === 'accepted';
  const Icon = good ? CheckCircle2 : XCircle;
  return (
    <li className="flex items-center gap-3 px-4 py-3">
      <Icon className={cn('h-4 w-4 shrink-0', good ? 'text-success' : 'text-muted-foreground')} aria-hidden="true" />
      <span className="min-w-0 flex-1"><span className="block text-sm font-medium">{decision.title}</span><span className="block text-xs text-muted-foreground">{copy.status[decision.status]}{decision.status === 'refused' && decision.note ? `: ${decision.note}` : ''}</span></span>
      <span className="shrink-0 text-xs text-muted-foreground">{when}</span>
    </li>
  );
}

const LEARNED = 4;
/** What it learned, a few lines each; the rest is there when asked for. */
function Learned({ learned }: { learned: DirectorPageOut['learned'] }) {
  const copy = useDirectorWords();
  const [all, setAll] = useState(false);
  return <>
    <dl className="space-y-4">{(all ? learned : learned.slice(0, LEARNED)).map((l) => <div key={l.topic}><dt className="text-sm font-medium">{l.topic}</dt><dd className={cn('mt-0.5 whitespace-pre-line text-sm leading-6 text-muted-foreground', !all && 'line-clamp-3')}>{l.text}</dd></div>)}</dl>
    {!all && (learned.length > LEARNED || learned.some((l) => l.text.length > 120)) && <Button variant="ghost" className="-ms-4 self-start" onClick={() => setAll(true)}>{fill(copy.more, { n: learned.length })}</Button>}
  </>;
}

/** What the business's operations director waits for, did and learned; the owner answers here. */
export function DirectorPage() {
  const copy = useDirectorWords();
  const query = useDirector();
  const page = query.data;
  const client = useQueryClient();
  const news = !!page?.may_decide && !!page.unread;
  useEffect(() => {
    if (news) void seenDirector().then(() => client.invalidateQueries({ queryKey: ['director'] })).catch(() => undefined);
  }, [news, client]);
  return (
    <div className="flex min-w-0 flex-col gap-6 [overflow-wrap:anywhere]">
      <PageHeader title={copy.title} summary={page && <span className="inline-flex items-center gap-2"><span className={cn('h-2 w-2 shrink-0 rounded-full', page.open ? 'bg-success' : 'bg-muted-foreground')} aria-hidden="true" />{page.open ? (page.busy ? copy[page.busy] : copy.open) : copy.closed}{page.noticed > 0 && ` · ${fill(copy.noticed, { n: page.noticed })}`}</span>} />
      <QueryState query={query}>
        {page && <div className="flex min-w-0 flex-col gap-8"><Alerts page={page} /><BusinessMap page={page} /><div className="grid min-w-0 gap-8 lg:grid-cols-[minmax(0,1fr)_360px]">
          <div className="flex min-w-0 flex-col gap-8 max-lg:contents">
            <section className="flex flex-col gap-3 max-lg:order-1">
              <Heading>{copy.waiting}</Heading>
              {page.waiting.length ? inOrder(page).map((p) => <ProposalCard key={p.id} proposal={p} mayDecide={page.may_decide} place={p.report?.place} />)
                : <p className="rounded-lg border border-dashed border-border px-4 py-6 text-sm text-muted-foreground">{copy.nothing}</p>}
            </section>
            <Done page={page} />
          </div>
          <aside className="flex min-w-0 flex-col gap-8 max-lg:contents">
            <Talk page={page} />
            <section className="flex flex-col gap-3 max-lg:order-4">
              <Heading>{copy.learned}</Heading>
              {page.learned.length ? <Learned learned={page.learned} />
                : <p className="text-sm text-muted-foreground">{copy.learnedNone}</p>}
            </section>
          </aside>
        </div></div>}
      </QueryState>
    </div>
  );
}
