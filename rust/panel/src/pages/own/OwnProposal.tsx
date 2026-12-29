import { useState } from 'react';
import { useMutation, useQueryClient } from '@tanstack/react-query';
import { ArrowRight, Blocks, Check, CheckCircle2, Eye, XCircle, Zap } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { decideProposal, type OwnProposal, type Reach } from '@/api/ownCode';
import { Badge, Button, Callout, Card, Dialog, DialogContent, DialogDescription, DialogHeader, DialogTitle, Textarea, lineTab, toast } from '@/components/ui';
import { MODULE_ICONS } from '@/layout/place';
import { formatRelative } from '@/lib/format';
import { useModules } from '@/lib/modules';
import { useKindWords } from '@/lib/flow';
import { ownCodeError, plainly } from '@/lib/ownCode';
import { fill } from '@/pages/guide/words';
import { OwnScreen } from './OwnScreen';
import { useOwnWords } from './words';

/** The names of Jeeta's modules by id. */
export function useNames() {
  const modules = useModules().data?.modules ?? [];
  return (id: string | null) => modules.find((m) => m.blueprint.id === id)?.blueprint.name ?? id ?? '';
}

/** An answer may change modules, tabs and records, so everything is read again. */
export function useAnswer<V, R>(act: (value: V) => Promise<R>, done: (result: R, value: V) => void) {
  const client = useQueryClient();
  const { t } = useTranslation();
  return useMutation({
    mutationFn: act,
    onSuccess: async (result: R, value: V) => { done(result, value); await client.invalidateQueries(); },
    onError: (error) => { toast.error(ownCodeError(t, error)); },
  });
}

const REACH: Reach[] = ['read', 'write', 'contact'];
const TONE = { read: 'neutral', write: 'warning', contact: 'danger' } as const;

/** What it uses, once per module of Jeeta, by the most it may do there. */
export function Touches({ touches }: { touches: OwnProposal['touches'] }) {
  const copy = useOwnWords();
  const nameOf = useNames();
  const most = new Map<string, Reach>();
  for (const { module, reach } of touches) {
    if (!module || !reach) continue;
    const seen = most.get(module);
    if (!seen || REACH.indexOf(reach) > REACH.indexOf(seen)) most.set(module, reach);
  }
  if (!most.size) return null;
  return <ul className="flex flex-wrap gap-2">{[...most].map(([id, reach]) => {
    const Icon = MODULE_ICONS[id] ?? Eye;
    return <li key={id}><Badge tone={TONE[reach]}><Icon className="h-3.5 w-3.5" aria-hidden="true" />{nameOf(id)}: {copy.reach[reach]}</Badge></li>;
  })}</ul>;
}

/** Its screens as they would be, over the proposal's own copy of the records. */
function Preview({ proposal, onOpenChange }: { proposal: OwnProposal; onOpenChange: (open: boolean) => void }) {
  const copy = useOwnWords();
  const nameOf = useNames();
  const { screens } = proposal.report;
  const [at, setAt] = useState(screens[0].name);
  const toolModule = (tool: string) => nameOf(proposal.touches.find((touch) => touch.tool === tool)?.module ?? null);
  return (
    <Dialog open onOpenChange={onOpenChange}>
      <DialogContent className="max-w-4xl">
        <DialogHeader>
          <DialogTitle>{proposal.title}</DialogTitle>
          <DialogDescription>{copy.trying}</DialogDescription>
        </DialogHeader>
        {screens.length > 1 && <div role="group" aria-label={copy.views} className="flex gap-5 overflow-x-auto border-b border-border">{screens.map((s) => (
          <button key={s.name} type="button" aria-pressed={at === s.name} onClick={() => setAt(s.name)} className={lineTab(at === s.name)}>{s.title}</button>
        ))}</div>}
        <OwnScreen key={at} module={proposal.module} name={at} preview={proposal.id} toolModule={toolModule} />
      </DialogContent>
    </Dialog>
  );
}

/** One change to the business's own modules, with everything needed to say yes or no. */
export function ProposalCard({ proposal, mayDecide }: { proposal: OwnProposal; mayDecide: boolean }) {
  const { i18n } = useTranslation();
  const copy = useOwnWords();
  const nameOf = useNames();
  const kinds = useKindWords();
  const [refusing, setRefusing] = useState(false);
  const [why, setWhy] = useState('');
  const [trying, setTrying] = useState(false);
  const answer = useAnswer((v: { yes: boolean; why: string }) => decideProposal(proposal.id, v.yes, v.why), (out, v) => {
    if (v.yes) (out.status === 'live' ? toast.success : toast.error)(copy.status[out.status]);
  });
  const { report, closes, from } = proposal;
  const Icon = closes ? XCircle : Blocks;
  return (
    <Card className="flex flex-col gap-4 p-5" data-testid={`proposal-${proposal.id}`}>
      <div className="flex items-start gap-3">
        <span className="flex h-9 w-9 shrink-0 items-center justify-center rounded-md bg-primary/10 text-primary"><Icon className="h-5 w-5" aria-hidden="true" /></span>
        <div className="min-w-0 flex-1">
          <h3 className="text-base font-semibold">{proposal.title}</h3>
          <p className="text-xs text-muted-foreground">{from ? fill(copy.offeredBy, { seller: from.seller }) : proposal.by} · {formatRelative(proposal.at, i18n.language)}</p>
        </div>
      </div>
      <p className="max-w-3xl whitespace-pre-line text-sm leading-6">{proposal.reason}</p>
      {!closes && report.screens.length > 0 && <p className="flex items-center gap-2 text-sm font-medium"><ArrowRight className="h-4 w-4 shrink-0 text-primary" aria-hidden="true" />{report.place ? fill(copy.opensIn, { module: nameOf(report.place) }) : copy.opensAlone}</p>}
      {report.does.length > 0 && <div className="flex gap-2 text-sm"><Zap className="mt-1 h-4 w-4 shrink-0 text-primary" aria-hidden="true" /><div className="min-w-0"><p className="font-medium leading-6">{copy.itself}</p><ul className="max-w-3xl leading-6">{report.does.map((d) => <li key={d}>{d}</li>)}</ul></div></div>}
      <Touches touches={proposal.touches} />
      {report.warnings.map((w) => <Callout key={w} tone="warning">{w}</Callout>)}
      {report.steps.length > 0 && <details className="text-sm">
        <summary className="inline-flex cursor-pointer list-none items-center gap-1.5 rounded-sm text-success focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring [&::-webkit-details-marker]:hidden"><CheckCircle2 className="h-4 w-4 shrink-0" aria-hidden="true" /><span className="underline underline-offset-4">{fill(copy.passed, { n: report.steps.length })}</span></summary>
        <div className="mt-3 flex flex-col gap-3 border-s-2 border-border ps-3">
          <ul className="space-y-1.5">{report.steps.map((s) => <li key={s.step}><span className="font-medium">{s.step}</span> <span className="text-muted-foreground">{plainly(s.detail)}</span></li>)}</ul>
          {report.changes.length > 0 && <div><p className="text-xs font-medium text-muted-foreground">{copy.changes}</p><ul className="mt-1 space-y-1">{report.changes.map((c) => <li key={c}>{c.replace(/(kayıt türü: )(\w+)$/, (_, said: string, kind: string) => said + kinds.name(kind))}</li>)}</ul></div>}
        </div>
      </details>}
      {refusing ? (
        <form className="flex flex-col gap-3" onSubmit={(e) => { e.preventDefault(); answer.mutate({ yes: false, why: why.trim() }); }}>
          <Textarea autoFocus aria-label={copy.why} placeholder={copy.why} value={why} maxLength={1000} rows={2} onChange={(e) => setWhy(e.target.value)} />
          <div className="flex gap-2"><Button type="submit" variant="outline" loading={answer.isPending}>{copy.sendNo}</Button><Button type="button" variant="ghost" onClick={() => setRefusing(false)}>{copy.back}</Button></div>
        </form>
      ) : (mayDecide || report.screens.length > 0) && (
        <div className="flex flex-wrap items-center gap-2">
          {mayDecide && <><Button loading={answer.isPending} onClick={() => answer.mutate({ yes: true, why: '' })}><Check className="h-4 w-4" aria-hidden="true" />{copy.yes}</Button>
            <Button variant="outline" disabled={answer.isPending} onClick={() => setRefusing(true)}>{copy.no}</Button></>}
          {report.screens.length > 0 && <Button variant="ghost" onClick={() => setTrying(true)}><Eye className="h-4 w-4" aria-hidden="true" />{copy.try}</Button>}
        </div>
      )}
      {trying && <Preview proposal={proposal} onOpenChange={setTrying} />}
    </Card>
  );
}
