import { useState, type ReactNode } from 'react';
import { ArrowDown, ArrowRight, ArrowUp, Armchair, Bot, ChevronLeft, Clock, Info, Plug, Plus, Scissors, Sparkles, X, type LucideIcon } from 'lucide-react';
import { LiveLink } from './LiveLink';
import { useTranslation } from 'react-i18next';
import { Link } from 'react-router-dom';
import type { FlowNode, FlowSource, FlowWant, FlowWorker } from '@/api/flow';
import { Button, DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuTrigger, Popover, PopoverTrigger, cn } from '@/components/ui';
import { formatRelative } from '@/lib/format';
import { useKindWords } from '@/lib/flow';
import { moduleSettingsPath } from '@/lib/modules';
import { waitingWords, waitsOf } from '@/layout/place';
import { KindMark } from '@/pages/connect/brands';
import { AddPort } from './AddPort';
import { useFlowCopy } from './copy';
import { NextCard, type NextModule, type NextWay } from './Next';

/** A module, an agent or a source standing on one of the module's topics. */
export interface HubEnd { id: string; name: string; mark: ReactNode; open: () => void; /** Takes it off; absent where it may not be. */ cut?: () => void }
/** One topic the module takes or gives, with whoever stands on it. */
export interface HubTopic { kind: string; /** How many went along it in the last 7 days; null: not counted. */ moved: number | null; ends: HubEnd[]; /** What of the workspace could stand there. */ offers: NextModule[]; addSource: () => void }
/** Who could be seated. */
export interface HubOffer { id: string; name: string; Icon: LucideIcon; run: () => void }
/** Who sits in the module's place. */
export interface HubSitter { id: string; name: string; /** Absent for a tool that runs its records: that is set on the tool. */ leave?: () => void }

/** Under this long since its last call for the module, whoever works it is working now. */
const NOW_MS = 3 * 60_000;
/** How many of those who work in it stand on the card before the rest is asked for. */
const FEW = 3;
const caption = 'mb-1.5 text-caption text-muted-foreground';
const chip = 'inline-flex h-9 max-w-full items-center gap-2 rounded-md border border-border bg-surface px-2 text-sm hover:border-primary focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring';
const plus = 'flex h-9 w-9 items-center justify-center rounded-md';
const tip = 'h-4 w-4 shrink-0 text-primary xl:absolute xl:-start-[8.5px]';
const dashed = 'border border-dashed border-border-strong text-muted-foreground hover:border-primary hover:text-primary focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring';

/**
 * One module and only what touches it (owner request 2026-12-29, 2026-12-30): what comes in on the
 * left and what goes out on the right, topic by topic, each with whoever stands on it; the accounts
 * it acts through above it, joined by what they bring and what they carry; in the middle who works
 * it now and what waits. Everything stands in one place only.
 */
export function Hub({ node, Icon, manage, ins, outs, ways, onAdded, workers, accounts, wants, sitters, seats, openTo, problem, backTo, onBack, onAccount, onWant, onAddAccount, onDetails }: {
  node: FlowNode; Icon: LucideIcon; manage: boolean; ins: HubTopic[]; outs: HubTopic[]; ways: NextWay[]; onAdded: (id: string) => void;
  workers: FlowWorker[]; /** The accounts it acts through. */ accounts: FlowSource[]; wants: FlowWant[]; sitters: HubSitter[]; seats: HubOffer[];
  openTo: string; /** Why the last change here was not made. */ problem: ReactNode; /** Where back leads, by name. */ backTo: string; onBack: () => void; onAccount: (s: FlowSource) => void; onWant: (w: FlowWant) => void; onAddAccount: () => void; onDetails: () => void;
}) {
  const copy = useFlowCopy();
  const { t } = useTranslation();
  const words = useKindWords();
  const lastIn = (w: FlowWorker) => w.worked?.find(x => x.module === node.id)?.at ?? null;
  // Whoever sits there stands first, worked or not; then who worked it, the last one first.
  const seatOf = (id: string) => sitters.find(s => s.id === `wk:${id}`);
  const here = [
    ...workers.filter(w => w.feeds.includes(node.id) || seatOf(w.id)).map(w => ({ id: w.id, name: w.name, Icon: w.kind === 'model' ? Sparkles : w.every_minutes ? Clock : Bot, at: lastIn(w), ready: w.kind === 'model', seat: seatOf(w.id) })),
    ...sitters.filter(s => !workers.some(w => s.id === `wk:${w.id}`)).map(s => ({ id: s.id, name: s.name, Icon: Plug, at: null, ready: true, seat: s })),
  ].sort((a, b) => Number(!!b.seat) - Number(!!a.seat) || (b.at ?? '').localeCompare(a.at ?? ''));
  const [everyone, setEveryone] = useState(false);
  const waits = (['person', 'agent', 'list'] as const).map(who => ({ who, count: waitsOf(node, who).reduce((n, w) => n + w.count, 0), what: waitingWords(t, [node], who) })).filter(w => w.who === 'person' || w.count > 0);
  const line = node.connection ?? { brings: [], carries: [] };
  const top = accounts.length > 0 || wants.length > 0 || (node.accepts?.length ?? 0) > 0;

  return <div className="absolute inset-x-0 bottom-0 top-16 z-[5] overflow-y-auto bg-background">
    <Button size="sm" variant="outline" className="sticky top-3 z-10 m-3 md:m-4" onClick={onBack}><ChevronLeft className="h-4 w-4" aria-hidden="true" />{backTo}</Button>
    <div className="mx-auto grid min-h-[calc(100%-5rem)] max-w-[1240px] content-center gap-5 px-3 pb-24 xl:grid-cols-[minmax(0,1fr)_minmax(20rem,24rem)_minmax(0,1fr)] xl:gap-0 xl:px-6">
      {top && <section aria-label={copy('connections')} className="row-start-2 flex flex-col items-center xl:col-span-3 xl:row-start-1">
        <div className="w-full rounded-lg border border-border-strong bg-surface p-3 xl:w-auto xl:min-w-[24rem] xl:max-w-[44rem]">
          <h3 className={caption}>{copy('connections')}</h3>
          <ul className="flex flex-wrap gap-2">
            {accounts.map(s => <li key={s.capability_id}><button type="button" onClick={() => onAccount(s)} className={cn(chip, s.status !== 'verified' && 'border-warning')}><KindMark kind={s.kind_key} size="sm" /><span className="truncate">{s.name}</span></button></li>)}
            {wants.map(w => <li key={w.requirement}><button type="button" onClick={() => onWant(w)} className={cn(chip, 'border-danger text-danger')}><Plug className="h-4 w-4" aria-hidden="true" />{copy('needsConnection')}</button></li>)}
            {manage && <li><button type="button" aria-label={copy('addConnection')} title={copy('addConnection')} onClick={onAddAccount} className={cn(dashed, plus)}><Plus className="h-4 w-4" aria-hidden="true" /></button></li>}
          </ul>
        </div>
        <div className="mt-2 flex w-full gap-4 px-3 xl:mt-0 xl:h-20 xl:w-[20rem] xl:justify-between xl:gap-0 xl:px-0">
          {([['down', copy('brings'), line.brings], ['up', copy('carries'), line.carries]] as const).map(([way, label, list]) => list.length > 0 && <div key={way} role="group" aria-label={label} className="relative flex items-center gap-2 xl:h-full xl:ps-3">
            <span aria-hidden="true" className={cn('absolute inset-y-0 start-0 hidden border-s-[1.5px] xl:block', accounts.length ? 'border-primary' : 'border-dashed border-border-strong')} />
            {way === 'down' ? <ArrowDown aria-hidden="true" className={cn(tip, 'xl:-bottom-0.5')} /> : <ArrowUp aria-hidden="true" className={cn(tip, 'xl:-top-0.5')} />}
            <ul className="text-sm">{list.map(c => <li key={c.kind} className="flex gap-1.5 whitespace-nowrap" title={c.moved === null ? copy('notCounted') : copy('movedN', c.moved)}><span className="font-medium">{words.name(c.kind)}</span>{c.moved !== null && <span className={c.moved ? 'font-semibold text-primary' : 'text-muted-foreground'}>{c.moved}</span>}</li>)}</ul>
          </div>)}
        </div>
      </section>}
      <Side side="in" node={node} topics={ins} manage={manage} ways={ways} onAdded={onAdded} className="xl:row-start-2" />
      <section data-tour="flow-side" aria-label={node.name} className="row-start-1 flex min-w-0 flex-col gap-4 self-center rounded-lg border-2 border-primary bg-surface p-5 xl:row-start-2">
        <div className="flex items-start gap-3">
          <span aria-hidden="true" className="flex h-11 w-11 shrink-0 items-center justify-center rounded-md bg-primary text-primary-foreground"><Icon className="h-6 w-6" /></span>
          <div className="min-w-0 flex-1"><h2 className="text-lg font-semibold leading-6">{node.name}</h2>{node.description && <p className="text-sm text-muted-foreground">{node.description}</p>}</div>
          <Button size="sm" variant="ghost" className="h-9 w-9 shrink-0 px-0" aria-label={copy('details')} title={copy('details')} onClick={onDetails}><Info className="h-4 w-4" aria-hidden="true" /></Button>
        </div>
        <div>
          <div className="flex items-baseline justify-between gap-2"><h3 className={caption}>{copy('rightNow')}</h3><LiveLink module={node.id} /></div>
          <ul aria-label={copy('rightNow')} className="flex flex-col gap-1.5 text-sm">
            {(everyone ? here : here.slice(0, FEW)).map(({ id, name, Icon: W, at, ready, seat }) => {
              const now = !!at && Date.now() - new Date(at).getTime() < NOW_MS;
              return <li key={id} className="flex min-h-6 items-center gap-2"><W className="h-4 w-4 shrink-0 text-muted-foreground" aria-hidden="true" /><span className="min-w-0 truncate">{name}</span>
                {seat && <Armchair className="h-3.5 w-3.5 shrink-0 text-primary" aria-label={copy('seatLabel')} />}
                <span className={cn('ms-auto shrink-0 text-xs', now ? 'font-medium text-primary' : 'text-muted-foreground')}>{now ? copy('working') : at ? formatRelative(at) : ready ? copy('ready') : copy('notYet')}</span>
                {seat?.leave && manage && <button type="button" aria-label={copy('standUp', name)} title={copy('standUp', name)} onClick={seat.leave} className="tap rounded text-muted-foreground hover:text-danger focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"><X className="h-3.5 w-3.5" aria-hidden="true" /></button>}
              </li>;
            })}
            {here.length === 0 && <li className="text-muted-foreground">{copy('nobodyHere')}</li>}
            {!everyone && here.length > FEW && <li><button type="button" onClick={() => setEveryone(true)} className="tap text-xs text-primary hover:underline focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring">{copy('moreWork', here.length - FEW)}</button></li>}
          </ul>
        </div>
        <ul aria-label={copy('whatWaits')} className="flex gap-2">
          {waits.map(({ who, count, what }) => <li key={who} title={what || undefined} className={cn('min-w-0 flex-1 rounded-md px-3 py-2', who === 'person' && count > 0 ? 'bg-warning-subtle text-warning' : 'bg-surface-muted')}>
            <span className="block text-xl font-semibold leading-7">{count}</span><span className={cn('block text-xs', !(who === 'person' && count > 0) && 'text-muted-foreground')}>{copy(`wait_${who}`)}</span>
          </li>)}
        </ul>
        {problem}
        <div className="flex flex-wrap gap-2 border-t border-border pt-4">
          <Button size="sm" asChild><Link to={openTo}>{copy('open')}<ArrowRight className="h-4 w-4" aria-hidden="true" /></Link></Button>
          {manage && <Offer offers={seats} empty={{ label: t('onboarding.createKey'), to: '/agents?connect=1' }}><Button size="sm" variant="outline">{copy('seatAgent')}</Button></Offer>}
          <Button size="sm" variant="ghost" asChild><Link to={moduleSettingsPath(node.id)}>{copy('settings')}</Link></Button>
        </div>
      </section>
      <Side side="out" node={node} topics={outs} manage={manage} ways={ways} onAdded={onAdded} className="xl:row-start-2" />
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

/** The topics on one side of the module: each says what it is and who stands on it; one with nobody is an open need. */
function Side({ side, node, topics, manage, ways, onAdded, className }: { side: 'in' | 'out'; node: FlowNode; topics: HubTopic[]; manage: boolean; ways: NextWay[]; onAdded: (id: string) => void; className?: string }) {
  const copy = useFlowCopy();
  const words = useKindWords();
  const out = side === 'out';
  const [adding, setAdding] = useState<string | null>(null);
  const title = copy(out ? 'goesOut' : 'comesIn');
  return <section aria-label={title} className={cn('flex min-w-0 flex-col justify-center', className)}>
    <h3 className={cn('mb-2 flex items-center gap-2 text-caption text-muted-foreground', out ? 'xl:ps-14' : 'xl:pe-14')}>{title}<AddPort moduleId={node.id} side={out ? 'output' : 'input'} /></h3>
    <ul className="flex flex-col gap-3">
      {topics.map(({ kind, moved, ends, offers, addSource }) => {
        const wire = <span aria-hidden="true" className="relative hidden w-14 shrink-0 self-stretch xl:block">
          <span className={cn('absolute inset-x-0 top-1/2 border-t-[1.5px]', ends.length ? 'border-primary' : 'border-dashed border-border-strong')} />
          <ArrowRight className={cn('absolute -right-0.5 top-1/2 h-4 w-4 -translate-y-1/2', ends.length ? 'text-primary' : 'text-muted-foreground')} />
        </span>;
        return <li key={kind} className="flex items-center">
          {out && wire}
          <div role="group" aria-label={words.name(kind)} className={cn('min-w-0 flex-1 rounded-lg border p-3', ends.length ? 'border-border-strong bg-surface' : 'border-dashed border-border-strong')}>
            <p className="mb-2 flex items-baseline gap-3 text-sm"><span title={words.hint(kind) || undefined} className="min-w-0 flex-1 truncate font-medium">{words.name(kind)}</span>
              {ends.length === 0 ? <span className="shrink-0 text-xs text-muted-foreground">{copy('nobodyYet')}</span>
                : moved !== null && <span title={copy('movedN', moved)} className={cn('shrink-0', moved ? 'font-semibold text-primary' : 'text-muted-foreground')}>{moved}</span>}</p>
            <ul className="flex flex-wrap gap-2">
              {ends.map(e => <li key={e.id} className="group relative max-w-full">
                <button type="button" onClick={e.open} className={cn(chip, e.cut && manage && 'pe-7')}>{e.mark}<span className="truncate">{e.name}</span></button>
                {manage && e.cut && <button type="button" aria-label={copy('unlinkFrom', e.name)} title={copy('cut')} onClick={e.cut}
                  className="absolute inset-y-0 end-0 flex w-7 items-center justify-center rounded-md text-muted-foreground hover:text-danger focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring xl:opacity-0 xl:focus-visible:opacity-100 xl:group-hover:opacity-100 [@media(hover:none)]:opacity-100"><Scissors className="h-3.5 w-3.5" aria-hidden="true" /></button>}
              </li>)}
              {manage && <li><Popover open={adding === kind} onOpenChange={o => setAdding(o ? kind : null)}>
                <PopoverTrigger asChild><button type="button" aria-label={copy('putOn', words.name(kind))} title={copy('putOn', words.name(kind))} className={cn(dashed, plus)}><Plus className="h-4 w-4" aria-hidden="true" /></button></PopoverTrigger>
                {adding === kind && <NextCard node={node} side={side} kinds={[kind]} installed={offers} ways={[{ label: copy('newSource'), icon: Plug, run: addSource }, ...ways]} onAdded={onAdded} onClose={() => setAdding(null)} />}
              </Popover></li>}
            </ul>
          </div>
          {!out && wire}
        </li>;
      })}
      {topics.length === 0 && <li className="text-sm text-muted-foreground">{copy('none')}</li>}
    </ul>
  </section>;
}
