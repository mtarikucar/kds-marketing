import { useState, type ReactNode } from 'react';
import { useTranslation } from 'react-i18next';
import { Link } from 'react-router-dom';
import { ArrowRight, Bot, Check, Layers, MoreHorizontal, PencilLine, Plus, Send, Store, Undo2 } from 'lucide-react';
import { installModule } from '@/api/modules';
import { withdrawOffer, type OwnOffer, type Showcase } from '@/api/showcase';
import { useMcpUrl } from '@/auth/useMcpUrl';
import { CopyField } from '@/components/CopyField';
import { QueryState } from '@/components/QueryState';
import {
  Badge, Button, ConfirmDialog, Dialog, DialogContent, DialogDescription, DialogHeader, DialogTitle, Disclosure, DropdownMenu, DropdownMenuContent, DropdownMenuItem,
  DropdownMenuTrigger, EmptyState, Sheet, SheetContent, SheetDescription, SheetHeader, SheetTitle, cn, toast,
} from '@/components/ui';
import { modulePath, useModules } from '@/lib/modules';
import { ownPath, useOwnCode, useOwnCodeState } from '@/lib/ownCode';
import { useKindWords } from '@/lib/flow';
import { NewModule } from '@/pages/flow/NewModule';
import { InspectionList } from './Inspection';
import { OfferForm } from './OfferForm';
import { PayoutForm } from './PayoutForm';
import { Share } from './ModulePage';
import { PriceBadge, useCanDeal, useDeal, useNumbers, waitsHere } from './shared';

/** One module this business made, and how far it has come. */
interface Made {
  id: string;
  name: string;
  text: string;
  /** Its page, while it runs. */
  to?: string;
  inFlow: boolean;
  /** In Jeeta's list but taken out of the flow: it can be put back. */
  idle: boolean;
  /** It has a page of its own, so another business can have it too. */
  canOffer: boolean;
  offer?: OwnOffer;
  /** A change its agent sent waits for the owner's answer. */
  proposed: boolean;
  /** Whether it is more than a proposal. */
  made: boolean;
}

/** What this business made, by the module's id: in Jeeta's list, joined to a page of Jeeta, only proposed or only offered. */
function useMade(data: Showcase): Made[] {
  const modules = useModules().data;
  const closed = useOwnCode().data?.closed ?? [];
  const code = useOwnCodeState().data;
  const waiting = (code?.waiting ?? []).filter((p) => !p.from && !data.taken_modules.includes(p.module));
  const proposed = (id: string) => waiting.some((p) => p.module === id);
  const offerOf = (id: string) => data.own.find((o) => o.module_id === id);
  const made = new Map<string, Made>();
  const add = (row: Omit<Made, 'offer' | 'proposed' | 'made'>, isMade = true) => {
    if (!made.has(row.id)) made.set(row.id, { ...row, offer: offerOf(row.id), proposed: proposed(row.id), made: isMade });
  };
  for (const m of modules?.modules ?? []) {
    const { id, name, description, builtin } = m.blueprint;
    if (builtin || data.taken_modules.includes(id) || closed.includes(id)) continue;
    // One that joined a page of Jeeta leaves an entry behind; it is read from the code below.
    if (code?.modules.some((c) => c.key === id && c.place)) continue;
    add({ id, name, text: description, to: m.installed ? modulePath(m) : undefined, inFlow: m.installed, idle: !m.installed, canOffer: m.installed });
  }
  for (const m of code?.modules ?? []) {
    if (data.taken_modules.includes(m.key)) continue;
    const runs = !code?.removed.includes(m.key) && !code?.stopped[m.key];
    add({ id: m.key, name: m.title, text: m.about, to: runs ? ownPath(m, modules) : undefined, inFlow: runs, idle: false, canOffer: false });
  }
  for (const p of waiting) if (!p.closes) add({ id: p.module, name: p.report.title || p.title, text: p.reason, inFlow: false, idle: false, canOffer: false }, false);
  for (const o of data.own) add({ id: o.module_id, name: o.title, text: o.summary, inFlow: false, idle: false, canOffer: false });
  return [...made.values()];
}

const LOOK = {
  done: ['bg-primary text-primary-foreground', 'font-medium'],
  waits: ['border-2 border-warning', 'font-medium text-warning'],
  refused: ['border-2 border-danger', 'font-medium text-danger'],
  ahead: ['border border-border-strong', 'text-muted-foreground'],
} as const;
type Look = keyof typeof LOOK;

/** Made, in the flow, on the showcase: how far a module has come. */
function Path({ row }: { row: Made }) {
  const { t } = useTranslation();
  const { offer } = row;
  const shown: { look: Look; label: string } = !offer ? { look: 'ahead', label: t('showcase.state.listed') }
    : offer.withdrawn ? { look: 'ahead', label: t('showcase.state.withdrawn') }
    : { look: offer.state === 'listed' ? 'done' : offer.state === 'pending' ? 'waits' : 'refused', label: t(`showcase.state.${offer.state}`) };
  const steps: { look: Look; label: string }[] = [{ look: row.made ? 'done' : 'waits', label: t('showcase.made') }, { look: row.inFlow ? 'done' : 'ahead', label: t('showcase.inFlow') }, shown];
  return (
    <ol aria-label={t('showcase.path')} className="flex flex-wrap items-center gap-2 text-caption lg:w-80 lg:flex-nowrap">
      {steps.map(({ look, label }, i) => (
        <li key={i} data-step={look} className="flex items-center gap-2">
          {i > 0 && <span aria-hidden="true" className={cn('h-0.5 w-4 rounded', look === 'ahead' ? 'bg-border' : 'bg-primary')} />}
          <span aria-hidden="true" className={cn('flex h-5 w-5 shrink-0 items-center justify-center rounded-full', LOOK[look][0])}>{look === 'done' && <Check className="h-3 w-3" />}</span>
          <span className={LOOK[look][1]}>{label}</span>
          {look !== 'refused' && <span className="sr-only">{t(`showcase.step.${look}`)}</span>}
        </li>
      ))}
    </ol>
  );
}

/** How many businesses had it at the end of each of the last weeks; none yet draws nothing. */
function Growth({ offer }: { offer: string }) {
  const { t } = useTranslation();
  const counted = useNumbers().data?.modules.find((m) => m.offer_id === offer);
  const weeks = counted?.weeks ?? [];
  const most = Math.max(0, ...weeks);
  if (!counted || most === 0) return null;
  return (
    <div className="flex shrink-0 items-end gap-3">
      <div role="img" aria-label={t('showcase.growth', { weeks: weeks.join(', ') })} className="flex h-9 items-end gap-1">
        {weeks.map((n, i) => <span key={i} title={String(n)} style={{ height: `${Math.max(6, (n / most) * 100)}%` }} className={cn('w-2 rounded-sm', i === weeks.length - 1 ? 'bg-primary' : 'bg-primary/25')} />)}
      </div>
      {!!counted.lately && <p className="text-caption font-medium text-primary">{t('showcase.moreLately', { count: counted.lately })}</p>}
    </div>
  );
}

function Row({ row, quotes, mayDecide, canRenew, onOffer, onQuotes }: { row: Made; quotes: number; mayDecide: boolean; canRenew: boolean; onOffer: () => void; onQuotes: () => void }) {
  const { t } = useTranslation();
  const deal = useCanDeal();
  const { offer } = row;
  const has = useNumbers().data?.modules.find((m) => m.offer_id === offer?.offer_id && !!offer)?.businesses;
  const [leaving, setLeaving] = useState(false);
  const putBack = useDeal(() => installModule(row.id), () => t('showcase.added'));
  const withdraw = useDeal((id: string) => withdrawOffer(id), () => t('showcase.withdrawn'), () => setLeaving(false));
  const offered = offer && !offer.withdrawn;
  return (
    <li aria-label={row.name} className="flex min-w-0 flex-col gap-4 rounded-lg border border-border bg-surface p-4 lg:flex-row lg:items-center">
      <div className="flex min-w-0 flex-1 items-start gap-3">
        <span className="flex h-10 w-10 shrink-0 items-center justify-center rounded-md bg-primary/10 text-primary"><Layers className="h-5 w-5" aria-hidden="true" /></span>
        <div className="min-w-0 space-y-1">
          <p className="flex flex-wrap items-center gap-2"><span className="min-w-0 break-words font-medium">{row.name}</span>{offer && <PriceBadge pricing={offer.pricing} />}</p>
          {offer
            ? <p className="text-caption text-muted-foreground">{t('showcase.version', { n: offer.latest_version })} · {t('showcase.takers', { count: has ?? offer.takers })}{offered && offer.state !== 'listed' && offer.listed_version ? ` · ${t('showcase.listedStill', { n: offer.listed_version })}` : ''}</p>
            : row.text && <p className="line-clamp-2 text-caption text-muted-foreground">{row.text}</p>}
          {offer?.stopped.map((s) => <p key={s.version} className="break-words border-s-2 border-danger ps-3 text-sm">{t('showcase.stoppedOwn', { n: s.version, why: s.why })}</p>)}
          {offered && !offer.stopped.some((s) => s.version === offer.latest_version) && offer.state === 'refused' && offer.reason && <p className="break-words border-s-2 border-danger ps-3 text-sm">{offer.reason}</p>}
          {offered && offer.inspection && (offer.inspection.passed ? offer.state === 'pending' && <Disclosure title={t('showcase.inspection')}><InspectionList of={offer.inspection} /></Disclosure> : <InspectionList of={offer.inspection} />)}
        </div>
      </div>
      {offer && <Growth offer={offer.offer_id} />}
      <Path row={row} />
      <div className="flex shrink-0 flex-wrap items-center gap-2 lg:w-72 lg:justify-end">
        {row.to && <Button asChild size="sm" variant="ghost"><Link to={row.to}>{t('showcase.open')}</Link></Button>}
        {row.proposed && (mayDecide ? <Button asChild size="sm"><Link to="/own-modules">{t('showcase.answerProposal')}</Link></Button> : <Badge tone="warning">{t('showcase.waitsOwner')}</Badge>)}
        {deal && row.idle && <Button size="sm" loading={putBack.isPending} onClick={() => putBack.mutate(undefined)}><Plus className="h-4 w-4" aria-hidden="true" />{t('showcase.add')}</Button>}
        {quotes > 0 && <Button size="sm" onClick={onQuotes}>{t('showcase.quotesWaiting', { count: quotes })}</Button>}
        {deal && row.canOffer && !offered && <Button size="sm" variant={row.proposed ? 'outline' : 'primary'} onClick={onOffer}><Store className="h-4 w-4" aria-hidden="true" />{t('showcase.sellThis')}</Button>}
        {offered && offer.listed_version && <Share small id={offer.offer_id} name={row.name} />}
        {deal && offered && (
          <DropdownMenu>
            <DropdownMenuTrigger asChild><Button size="sm" variant="outline" aria-label={`${t('showcase.more')}: ${row.name}`}><MoreHorizontal className="h-4 w-4" aria-hidden="true" /></Button></DropdownMenuTrigger>
            <DropdownMenuContent align="end">
              {canRenew && <DropdownMenuItem onSelect={onOffer}><Send className="h-4 w-4" aria-hidden="true" />{t('showcase.newVersion')}</DropdownMenuItem>}
              <DropdownMenuItem onSelect={() => setLeaving(true)}><Undo2 className="h-4 w-4" aria-hidden="true" />{t('showcase.withdraw')}</DropdownMenuItem>
            </DropdownMenuContent>
          </DropdownMenu>
        )}
      </div>
      {offer && <ConfirmDialog open={leaving} onOpenChange={setLeaving} title={t('showcase.withdraw')} description={t('showcase.withdrawBody')} confirmLabel={t('showcase.withdraw')} loading={withdraw.isPending} onConfirm={() => withdraw.mutate(offer.offer_id)} />}
    </li>
  );
}

function StartCard({ icon, title, hint, onClick }: { icon: ReactNode; title: string; hint: string; onClick: () => void }) {
  return (
    <button type="button" onClick={onClick} className="flex min-w-0 items-center gap-3 rounded-lg border border-border bg-surface p-4 text-start transition hover:border-border-strong hover:shadow-sm focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring">
      <span className="flex h-10 w-10 shrink-0 items-center justify-center rounded-md bg-primary/10 text-primary">{icon}</span>
      <span className="min-w-0 flex-1"><span className="block font-medium">{title}</span><span className="block text-caption text-muted-foreground">{hint}</span></span>
      <ArrowRight className="h-4 w-4 shrink-0 text-muted-foreground" aria-hidden="true" />
    </button>
  );
}

/** The two ways a module of one's own begins: an agent writes it, or a person defines it here. */
function Start({ build, onBuildDone }: { build: string | null; onBuildDone: () => void }) {
  const { t } = useTranslation();
  const words = useKindWords();
  const address = useMcpUrl();
  const [how, setHow] = useState<'agent' | 'hand' | null>(build ? 'hand' : null);
  const done = () => { setHow(null); onBuildDone(); };
  const shut = (open: boolean) => { if (!open) done(); };
  const ask = build ? t('showcase.agentAskFor', { kind: words.name(build), key: build }) : t('showcase.agentAskText');
  return (
    <section aria-label={t('showcase.startNew')} className="grid gap-3 sm:grid-cols-2">
      <StartCard icon={<Bot className="h-5 w-5" aria-hidden="true" />} title={t('showcase.byAgent')} hint={t('showcase.byAgentHint')} onClick={() => setHow('agent')} />
      <StartCard icon={<PencilLine className="h-5 w-5" aria-hidden="true" />} title={t('showcase.byHand')} hint={t('showcase.byHandHint')} onClick={() => setHow('hand')} />
      <Dialog open={how === 'agent'} onOpenChange={shut}>
        <DialogContent>
          <DialogHeader><DialogTitle>{t('showcase.byAgent')}</DialogTitle><DialogDescription className="sr-only">{t('showcase.byAgentHint')}</DialogDescription></DialogHeader>
          <div className="space-y-1.5"><p className="text-sm font-medium">{t('showcase.agentAddress')}</p><CopyField label={t('showcase.agentAddress')} value={address} /></div>
          <div className="space-y-1.5"><p className="text-sm font-medium">{t('showcase.agentAsk')}</p><CopyField label={t('showcase.agentAsk')} value={ask} /></div>
        </DialogContent>
      </Dialog>
      <Sheet open={how === 'hand'} onOpenChange={shut}>
        <SheetContent side="right" className="w-full sm:max-w-lg">
          <SheetHeader><SheetTitle>{t('showcase.byHand')}</SheetTitle><SheetDescription className="sr-only">{t('showcase.byHandHint')}</SheetDescription></SheetHeader>
          {build && <Button size="sm" variant="outline" className="self-start" onClick={() => setHow('agent')}><Bot className="h-4 w-4" aria-hidden="true" />{t('showcase.byAgent')}</Button>}
          <NewModule gives={build ?? undefined} onCreated={() => { done(); toast.success(t('showcase.added')); }} />
        </SheetContent>
      </Sheet>
    </section>
  );
}

/** The modules this business made. `module` (from a module's own page) opens the offer form on it, `build` a new one that gives that kind. */
export function Mine({ data, module, onModuleDone, build, onBuildDone, onQuotes }: { data: Showcase; module: string | null; onModuleDone: () => void; build: string | null; onBuildDone: () => void; onQuotes: () => void }) {
  const { t } = useTranslation();
  const deal = useCanDeal();
  const modules = useModules();
  const code = useOwnCodeState().data;
  const rows = useMade(data);
  const [picked, setPicked] = useState<string | null>(null);
  // An offer goes on under another module when its own is gone: one that is not offered yet, never one with code.
  const successors = rows.filter((r) => r.canOffer && !r.offer && !data.code_modules.includes(r.id));
  const canRenew = (r: Made) => !!r.offer && (r.canOffer || successors.length > 0);
  const offering = deal ? rows.find((r) => (r.canOffer || canRenew(r)) && r.id === (picked ?? module)) : undefined;
  const close = () => { setPicked(null); onModuleDone(); };
  const quotesOf = (row: Made) => data.quotes.filter((q) => q.selling && q.offer_id === row.offer?.offer_id && waitsHere(q)).length;
  return (
    <div className="flex min-w-0 flex-col gap-6">
      {deal && <Start build={build} onBuildDone={onBuildDone} />}
      <QueryState query={{ ...modules, data: modules.data ?? (rows.length > 0 || undefined) }} keepOnError>
        {rows.length === 0
          ? <EmptyState icon={<Layers className="h-8 w-8" />} title={t('showcase.noOwnModule')} />
          : <ul className="flex flex-col gap-3">{rows.map((r) => <Row key={r.id} row={r} quotes={quotesOf(r)} mayDecide={!!code?.may_decide} canRenew={canRenew(r)} onOffer={() => setPicked(r.id)} onQuotes={onQuotes} />)}</ul>}
      </QueryState>
      {!!code && (code.waiting.length > 0 || code.versions.length > 0 || code.decided.length > 0) && (
        <Link to="/own-modules" className="inline-flex items-center gap-1.5 self-start text-sm font-medium text-primary hover:underline">
          {t('showcase.history')}{code.waiting.length > 0 && <Badge tone="warning" size="sm">{code.waiting.length}</Badge>}<ArrowRight className="h-4 w-4" aria-hidden="true" />
        </Link>
      )}
      {deal && data.payout && <Disclosure title={t('showcase.payoutTitle')}><PayoutForm key={data.payout.iban} payout={data.payout} /></Disclosure>}
      <Sheet open={!!offering} onOpenChange={(open) => { if (!open) close(); }}>
        <SheetContent side="right" className="w-full sm:max-w-lg">
          <SheetHeader>
            <SheetTitle>{t(offering?.offer && !offering.offer.withdrawn ? 'showcase.newVersion' : 'showcase.sellThis')}</SheetTitle>
            <SheetDescription>{offering?.name}</SheetDescription>
          </SheetHeader>
          {offering && data.prices_open && !data.payout && <Disclosure title={t('showcase.payoutTitle')}><PayoutForm payout={null} /></Disclosure>}
          {offering && <OfferForm key={offering.id} data={data} choices={offering.canOffer ? [offering] : successors} before={offering.offer} onDone={close} />}
        </SheetContent>
      </Sheet>
    </div>
  );
}
