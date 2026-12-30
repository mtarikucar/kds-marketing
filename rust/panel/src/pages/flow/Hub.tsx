import { useState, type ReactNode } from 'react';
import { useQuery } from '@tanstack/react-query';
import { ArrowRight, Armchair, Bot, Check, ChevronLeft, Clock, Info, Package, Plug, Plus, Scissors, Sparkles, X, type LucideIcon } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { Link } from 'react-router-dom';
import { getFlowRecords, type FlowNode, type FlowSource, type FlowWant, type FlowWorker } from '@/api/flow';
import { useSession } from '@/auth/useSession';
import { Button, DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuTrigger, Popover, PopoverTrigger, cn } from '@/components/ui';
import { formatRelative } from '@/lib/format';
import { useKindWords } from '@/lib/flow';
import { moduleSettingsPath } from '@/lib/modules';
import { elsewhereWords, waitingWords } from '@/layout/place';
import { KindMark } from '@/pages/connect/brands';
import { useFlowCopy } from './copy';
import { recordsKey } from './ModuleRecords';
import { NextCard, type NextModule, type NextWay } from './Next';

/** A module, an agent or a tool at the other end of the module's lines. */
export interface HubEnd { id: string; name: string; Icon: LucideIcon; kinds: string[]; moved: number | null; waiting: number | null; cuttable: boolean; open: () => void; cut: () => void }
/** Who could be seated. */
export interface HubOffer { id: string; name: string; Icon: LucideIcon; run: () => void }
/** Who sits in the module's place. */
export interface HubSitter { id: string; name: string; leave: () => void }

/** Under this long since its last call for the module, whoever works it is working now. */
const NOW_MS = 3 * 60_000;
/** How many of those who work in it stand on the card before the rest is asked for. */
const FEW = 3;
const dashed = 'border border-dashed border-border-strong text-muted-foreground hover:border-primary hover:text-primary focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring';

/**
 * One module and only what touches it (owner request 2026-12-29): what comes in on the left, its
 * job, what happens in it now and its sources in the middle, what goes out on the right.
 */
export function Hub({ node, Icon, manage, ins, outs, from, to, ways, onAdded, workers, sources, wants, sitters, seats, openTo, problem, backTo, onBack, onSource, onWant, onAddSource, onDetails }: {
  node: FlowNode; Icon: LucideIcon; manage: boolean; ins: HubEnd[]; outs: HubEnd[];
  /** The installed modules that could feed it, and those it could feed. */ from: NextModule[]; to: NextModule[]; ways: NextWay[]; onAdded: (id: string) => void;
  workers: FlowWorker[]; sources: FlowSource[]; wants: FlowWant[]; sitters: HubSitter[]; seats: HubOffer[];
  openTo: string; /** Why the last change here was not made. */ problem: ReactNode; /** Where back leads, by name. */ backTo: string; onBack: () => void; onSource: (s: FlowSource) => void; onWant: (w: FlowWant) => void; onAddSource: () => void; onDetails: () => void;
}) {
  const copy = useFlowCopy();
  const { t } = useTranslation();
  const workspaceId = useSession().data?.current_workspace;
  const last = useQuery({ queryKey: [...recordsKey(workspaceId, node.id, 'produced'), 'last'], queryFn: () => getFlowRecords(node.id, 'produced', 1), enabled: !!workspaceId && node.produces.length > 0, refetchInterval: 30_000 }).data?.records[0];
  const lastIn = (w: FlowWorker) => w.worked?.find(x => x.module === node.id)?.at ?? null;
  const here = workers.filter(w => w.feeds.includes(node.id)).map(w => ({ w, at: lastIn(w) })).sort((a, b) => (b.at ?? '').localeCompare(a.at ?? ''));
  const [everyone, setEveryone] = useState(false);
  const waits = (node.waits ?? []).filter(w => w.count > 0 && (w.who ?? 'person') === 'person').map(w => waitingWords(t, [{ ...node, waits: [w] }]));
  const elsewhere = elsewhereWords(t, [node]);
  const caption = 'mb-1.5 text-caption text-muted-foreground';

  return <div className="absolute inset-x-0 bottom-0 top-16 z-[5] overflow-y-auto bg-background">
    <Button size="sm" variant="outline" className="sticky top-3 z-10 m-3 md:m-4" onClick={onBack}><ChevronLeft className="h-4 w-4" aria-hidden="true" />{backTo}</Button>
    <div className="mx-auto grid min-h-[calc(100%-5rem)] max-w-[1180px] content-center gap-5 px-3 pb-24 xl:grid-cols-[19rem_minmax(20rem,24rem)_19rem] xl:justify-center xl:gap-0 xl:px-0">
      <Side title={copy('comesIn')} side="in" node={node} ends={ins} manage={manage} installed={from} ways={ways} onAdded={onAdded} />
      <section data-tour="flow-side" aria-label={node.name} className="row-start-1 flex min-w-0 flex-col gap-4 self-center rounded-lg border-2 border-primary bg-surface p-5 xl:row-start-auto">
        <div className="flex items-start gap-3">
          <span aria-hidden="true" className="flex h-11 w-11 shrink-0 items-center justify-center rounded-md bg-primary text-primary-foreground"><Icon className="h-6 w-6" /></span>
          <div className="min-w-0 flex-1"><h2 className="text-lg font-semibold leading-6">{node.name}</h2>{node.description && <p className="text-sm text-muted-foreground">{node.description}</p>}</div>
          <Button size="sm" variant="ghost" className="h-9 w-9 shrink-0 px-0" aria-label={copy('details')} title={copy('details')} onClick={onDetails}><Info className="h-4 w-4" aria-hidden="true" /></Button>
        </div>
        <div>
          <h3 className={caption}>{copy('rightNow')}</h3>
          <ul aria-label={copy('rightNow')} className="flex flex-col gap-1.5 text-sm">
            {(everyone ? here : here.slice(0, FEW)).map(({ w, at }) => {
              const W = w.kind === 'model' ? Sparkles : w.every_minutes ? Clock : Bot;
              const now = !!at && Date.now() - new Date(at).getTime() < NOW_MS;
              return <li key={w.id} className="flex items-center gap-2"><W className="h-4 w-4 shrink-0 text-muted-foreground" aria-hidden="true" /><span className="min-w-0 flex-1 truncate">{w.name}</span>
                <span className={cn('shrink-0 text-xs', now ? 'font-medium text-primary' : 'text-muted-foreground')}>{now ? copy('working') : at ? formatRelative(at) : w.kind === 'model' ? copy('ready') : copy('notYet')}</span></li>;
            })}
            {!everyone && here.length > FEW && <li><button type="button" onClick={() => setEveryone(true)} className="text-xs text-primary hover:underline focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring">{copy('moreWork', here.length - FEW)}</button></li>}
            {last && <li className="flex items-center gap-2"><Package className="h-4 w-4 shrink-0 text-muted-foreground" aria-hidden="true" /><span className="min-w-0 flex-1 truncate" title={last.title}>{last.title}</span><span className="shrink-0 text-xs text-muted-foreground">{formatRelative(last.created_at)}</span></li>}
            {waits.length > 0
              ? <li className="mt-1 flex flex-wrap gap-1.5">{waits.map(w => <span key={w} className="rounded-md bg-warning-subtle px-2 py-1 text-xs font-medium text-warning">{t('place.waits', { what: w })}</span>)}</li>
              : <li className="flex items-center gap-2 text-muted-foreground"><Check className="h-4 w-4" aria-hidden="true" />{copy('nothingWaits')}</li>}
            {elsewhere.map(w => <li key={w} className="text-xs text-muted-foreground">{w}</li>)}
          </ul>
        </div>
        {(manage || sources.length > 0) && <div>
          <h3 className={caption}>{copy('hubSources')}</h3>
          <div className="flex flex-wrap items-center gap-2">
            {sources.map(s => <button key={s.capability_id} type="button" aria-label={s.name} title={s.name} onClick={() => onSource(s)} className={cn('rounded-md border p-1 hover:border-primary focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring', s.status === 'verified' ? 'border-border' : 'border-warning')}><KindMark kind={s.kind_key} size="sm" /></button>)}
            {wants.map(w => <button key={w.requirement} type="button" onClick={() => onWant(w)} className="inline-flex h-9 items-center gap-1.5 rounded-md border border-danger px-2.5 text-sm text-danger"><Plug className="h-4 w-4" aria-hidden="true" />{copy('needsConnection')}</button>)}
            {manage && <button type="button" onClick={onAddSource} className={cn('inline-flex h-9 items-center gap-1.5 rounded-md px-2.5 text-sm', dashed)}><Plus className="h-4 w-4" aria-hidden="true" />{copy('oneSource')}</button>}
          </div>
        </div>}
        {sitters.length > 0 && <ul aria-label={copy('seatLabel')} className="flex flex-wrap gap-2">{sitters.map(s => <li key={s.id} className="inline-flex items-center gap-1.5 rounded-md border border-primary bg-primary/5 px-2 py-1 text-sm">
          <Armchair className="h-3.5 w-3.5 text-primary" aria-hidden="true" />{s.name}
          {manage && <button type="button" aria-label={copy('standUp', s.name)} title={copy('standUp', s.name)} onClick={s.leave} className="text-muted-foreground hover:text-danger"><X className="h-3.5 w-3.5" aria-hidden="true" /></button>}
        </li>)}</ul>}
        {problem}
        <div className="flex flex-wrap gap-2 border-t border-border pt-4">
          <Button size="sm" asChild><Link to={openTo}>{copy('open')}<ArrowRight className="h-4 w-4" aria-hidden="true" /></Link></Button>
          {manage && <Offer offers={seats} empty={{ label: t('onboarding.createKey'), to: '/agents?connect=1' }}><Button size="sm" variant="outline">{copy('seatAgent')}</Button></Offer>}
          <Button size="sm" variant="ghost" asChild><Link to={moduleSettingsPath(node.id)}>{copy('settings')}</Link></Button>
        </div>
      </section>
      <Side title={copy('goesOut')} side="out" node={node} ends={outs} manage={manage} installed={to} ways={ways} onAdded={onAdded} />
    </div>
  </div>;
}

/** What a button offers to pick from; with nothing to pick, where to get one. */
function Offer({ offers, empty, children }: { offers: HubOffer[]; empty: { label: string; to: string }; children: ReactNode }) {
  return <DropdownMenu>
    <DropdownMenuTrigger asChild>{children}</DropdownMenuTrigger>
    <DropdownMenuContent className="max-h-80 min-w-[15rem] overflow-y-auto p-1.5">
      {offers.map(o => <DropdownMenuItem key={o.id} onSelect={o.run} className="gap-3 py-2"><o.Icon className="h-4 w-4 shrink-0 text-primary" aria-hidden="true" /><span className="min-w-0 flex-1 truncate">{o.name}</span></DropdownMenuItem>)}
      {offers.length === 0 && <DropdownMenuItem asChild className="gap-3 py-2"><Link to={empty.to}><Plus className="h-4 w-4 shrink-0 text-primary" aria-hidden="true" />{empty.label}</Link></DropdownMenuItem>}
    </DropdownMenuContent>
  </DropdownMenu>;
}

function Side({ title, side, node, ends, manage, installed, ways, onAdded }: { title: string; side: 'in' | 'out'; node: FlowNode; ends: HubEnd[]; manage: boolean; installed: NextModule[]; ways: NextWay[]; onAdded: (id: string) => void }) {
  const copy = useFlowCopy();
  const { t } = useTranslation();
  const words = useKindWords();
  const out = side === 'out';
  const [adding, setAdding] = useState(false);
  return <section aria-label={title} className="flex min-w-0 flex-col justify-center">
    <h3 className={cn('mb-2 text-caption text-muted-foreground', out && 'xl:pl-32')}>{title}</h3>
    <ul className="flex flex-col gap-2">
      {ends.map(e => {
        const label = e.kinds.map(words.name).join(', ');
        const wire = <span className="relative hidden h-14 w-32 shrink-0 xl:block" title={label}>
          <span aria-hidden="true" className={cn('absolute inset-x-1 top-1/2 border-t-[1.5px]', e.moved ? 'border-primary' : 'border-dashed border-border-strong')} />
          <ArrowRight aria-hidden="true" className={cn('absolute -right-0.5 top-1/2 h-4 w-4 -translate-y-1/2', e.moved ? 'text-primary' : 'text-muted-foreground')} />
          <span className="absolute inset-x-0 top-1.5 truncate px-2 text-center text-xs text-muted-foreground">{label}</span>
          {e.moved !== null && <span className={cn('absolute inset-x-0 bottom-1.5 text-center text-xs', e.moved ? 'font-semibold text-primary' : 'text-muted-foreground')} title={copy('movedN', e.moved)}>{e.moved}</span>}
        </span>;
        const cut = manage && e.cuttable && <button type="button" aria-label={copy('unlinkFrom', e.name)} title={copy('cut')} onClick={e.cut}
          className="flex h-9 w-9 shrink-0 items-center justify-center rounded-md text-muted-foreground hover:text-danger focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring xl:absolute xl:right-0.5 xl:top-1/2 xl:h-7 xl:w-7 xl:-translate-y-1/2 xl:bg-surface xl:opacity-0 [@media(hover:none)]:opacity-100 xl:focus-visible:opacity-100 xl:group-hover:opacity-100"><Scissors className="h-3.5 w-3.5" aria-hidden="true" /></button>;
        return <li key={e.id} className="flex items-center">
          {out && wire}
          <div className="group relative flex min-w-0 flex-1 items-center rounded-lg border border-border-strong bg-surface hover:border-primary xl:h-12 xl:w-44 xl:flex-none">
            <button type="button" onClick={e.open} className="flex min-h-12 min-w-0 flex-1 items-center gap-2.5 rounded-lg px-3 text-left text-sm font-medium focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring">
              <e.Icon className="h-[18px] w-[18px] shrink-0 text-primary" aria-hidden="true" />
              <span className="min-w-0 flex-1 truncate">{e.name}</span>
              <span className="min-w-0 truncate text-xs font-normal text-muted-foreground xl:hidden">{label}{e.moved !== null && <span className={cn('ms-1.5', e.moved && 'font-semibold text-primary')}>{e.moved}</span>}</span>
              {!!e.waiting && <span aria-label={copy('waitingN', e.waiting)} title={copy('waitingN', e.waiting)} className="shrink-0 rounded-full bg-muted px-1.5 text-xs font-medium text-muted-foreground">{e.waiting}</span>}
            </button>
            {cut}
          </div>
          {!out && wire}
        </li>;
      })}
      {ends.length === 0 && !manage && <li className="text-sm text-muted-foreground">{copy('none')}</li>}
      {manage && <li className={cn(out && 'xl:pl-32')}>
        <Popover open={adding} onOpenChange={setAdding}>
          <PopoverTrigger asChild><button type="button" aria-label={copy(out ? 'connectOut' : 'connectIn')} className={cn('flex h-12 w-full items-center gap-2.5 rounded-lg px-3 text-sm xl:w-44', dashed)}><Plus className="h-[18px] w-[18px]" aria-hidden="true" />{t('showcase.add')}</button></PopoverTrigger>
          {adding && <NextCard node={node} side={side} kinds={out ? node.produces : node.consumes} installed={installed} ways={ways} onAdded={onAdded} onClose={() => setAdding(false)} />}
        </Popover>
      </li>}
    </ul>
  </section>;
}
