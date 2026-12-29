import { useState } from 'react';
import { useTranslation } from 'react-i18next';
import { Link } from 'react-router-dom';
import { LockKeyhole, Plus, Send, Store } from 'lucide-react';
import { sendOffer, withdrawOffer, type OfferInput, type OwnOffer, type Pricing, type Showcase } from '@/api/showcase';
import { QueryState } from '@/components/QueryState';
import {
  Badge, Button, Checkbox, ConfirmDialog, Disclosure, EmptyState, Field, Input, SegmentedControl, Select, SelectContent, SelectItem, SelectTrigger, SelectValue,
  Sheet, SheetContent, SheetDescription, SheetHeader, SheetTitle, Textarea,
} from '@/components/ui';
import { minorDigits, minorToInput, parseMinor } from '@/lib/format';
import { useModules } from '@/lib/modules';
import { PayoutForm } from './PayoutForm';
import { PriceBadge, useCanDeal, useDeal } from './shared';

const TONES = { pending: 'warning', listed: 'success', refused: 'danger', withdrawn: 'neutral' } as const;

function OwnRow({ offer, onNext }: { offer: OwnOffer; onNext: () => void }) {
  const { t } = useTranslation();
  const deal = useCanDeal();
  const [leaving, setLeaving] = useState(false);
  const withdraw = useDeal(() => withdrawOffer(offer.offer_id), () => t('showcase.withdrawn'), () => setLeaving(false));
  const state = offer.withdrawn ? 'withdrawn' : offer.state;
  return (
    <li className="flex flex-col gap-3 rounded-lg border border-border bg-surface p-4 sm:flex-row sm:items-start">
      <div className="min-w-0 flex-1 space-y-1.5">
        <p className="flex flex-wrap items-center gap-2"><span className="min-w-0 break-words font-medium">{offer.title}</span><Badge tone={TONES[state]}>{t(`showcase.state.${state}`)}</Badge><PriceBadge pricing={offer.pricing} /></p>
        <p className="text-caption text-muted-foreground">{t('showcase.version', { n: offer.latest_version })} · {t('showcase.takers', { count: offer.takers })}</p>
        {state === 'refused' && offer.reason && <p className="break-words border-s-2 border-danger ps-3 text-sm">{offer.reason}</p>}
        {!offer.withdrawn && offer.state !== 'listed' && offer.listed_version && <p className="text-caption text-muted-foreground">{t('showcase.listedStill', { n: offer.listed_version })}</p>}
      </div>
      {deal && (
        <div className="flex shrink-0 flex-wrap gap-2">
          <Button size="sm" variant="outline" onClick={onNext}>{t('showcase.newVersion')}</Button>
          {!offer.withdrawn && <Button size="sm" variant="ghost" onClick={() => setLeaving(true)}>{t('showcase.withdraw')}</Button>}
        </div>
      )}
      <ConfirmDialog open={leaving} onOpenChange={setLeaving} title={t('showcase.withdraw')} description={t('showcase.withdrawBody')} confirmLabel={t('showcase.withdraw')} loading={withdraw.isPending} onConfirm={() => withdraw.mutate(undefined)} />
    </li>
  );
}

/** Sending a module to the showcase: which one, how it reads there and how it is given. */
function OfferForm({ data, first, before, choices, onDone }: { data: Showcase; first: string; before?: OwnOffer; choices: { id: string; name: string; description: string }[]; onDone: () => void }) {
  const { t, i18n } = useTranslation();
  const chosen = choices.find((c) => c.id === first) ?? choices[0];
  const [moduleId, setModuleId] = useState(chosen?.id ?? '');
  const [title, setTitle] = useState(before?.title ?? chosen?.name ?? '');
  const [summary, setSummary] = useState(before?.summary ?? chosen?.description.slice(0, 600) ?? '');
  const [kind, setKind] = useState<Pricing['kind']>(before?.pricing.kind ?? 'free');
  const [price, setPrice] = useState(before?.pricing.kind === 'price' ? minorToInput(before.pricing.price_minor, minorDigits('TRY')) : '');
  const [note, setNote] = useState('');
  const send = useDeal((body: OfferInput) => sendOffer(body), (o) => t(o.state === 'listed' ? 'showcase.sentListed' : 'showcase.sent'), onDone);
  const pick = (id: string) => {
    const next = choices.find((c) => c.id === id);
    setModuleId(id);
    // The words of a version before stay; a first offer reads as the module does.
    if (next && !before) { setTitle(next.name); setSummary(next.description.slice(0, 600)); }
  };
  const minor = parseMinor(price, minorDigits('TRY'), i18n.language);
  const pricing: Pricing | null = kind !== 'price' ? { kind } : minor ? { kind, price_minor: minor } : null;
  const code = data.code_modules.includes(moduleId);
  const [read, setRead] = useState(false);
  const ready = !!moduleId && !!title.trim() && !!summary.trim() && !!pricing && (!code || read);
  return (
    <form
      className="flex flex-col gap-5"
      onSubmit={(e) => {
        e.preventDefault();
        if (ready && pricing) send.mutate({ module_id: moduleId, ...(before ? { offer_id: before.offer_id } : {}), title: title.trim(), summary: summary.trim(), pricing, note: note.trim(), ...(code ? { code_is_read: true } : {}) });
      }}
    >
      <div className="space-y-1.5">
        <span className="text-sm font-medium">{t('showcase.module')}</span>
        <Select value={moduleId} onValueChange={pick}>
          <SelectTrigger aria-label={t('showcase.module')}><SelectValue /></SelectTrigger>
          <SelectContent>{choices.map((c) => <SelectItem key={c.id} value={c.id}>{c.name}</SelectItem>)}</SelectContent>
        </Select>
      </div>
      <Field label={t('showcase.offerTitle')}>{({ id }) => <Input id={id} maxLength={120} value={title} onChange={(e) => setTitle(e.target.value)} />}</Field>
      <Field label={t('showcase.offerSummary')}>{({ id }) => <Textarea id={id} rows={3} maxLength={600} value={summary} onChange={(e) => setSummary(e.target.value)} />}</Field>
      <div className="space-y-1.5">
        <span className="block text-sm font-medium">{t('showcase.pricing')}</span>
        <SegmentedControl aria-label={t('showcase.pricing')} value={kind} onChange={setKind} options={[{ value: 'free', label: t('showcase.free') }, { value: 'quote', label: t('showcase.byQuote') }, ...(data.prices_open ? [{ value: 'price' as const, label: t('showcase.fixedPrice') }] : [])]} />
      </div>
      {kind === 'price' && <Field label={t('showcase.price')} hint={t('showcase.shareHint')}>{({ id, describedBy }) => <Input id={id} aria-describedby={describedBy} inputMode="decimal" value={price} onChange={(e) => setPrice(e.target.value)} />}</Field>}
      {before && <Field label={t('showcase.noteLabel')}>{({ id }) => <Input id={id} maxLength={500} value={note} onChange={(e) => setNote(e.target.value)} />}</Field>}
      <dl className="grid gap-3 rounded-lg bg-surface-muted p-4 text-sm sm:grid-cols-2">
        <div><dt className="flex items-center gap-1.5 font-medium"><Send className="h-4 w-4 text-muted-foreground" aria-hidden="true" />{t('showcase.goesOut')}</dt><dd className="mt-1 text-muted-foreground">{t(code ? 'showcase.goesOutCode' : 'showcase.goesOutList')}</dd></div>
        <div><dt className="flex items-center gap-1.5 font-medium"><LockKeyhole className="h-4 w-4 text-muted-foreground" aria-hidden="true" />{t('showcase.staysHere')}</dt><dd className="mt-1 text-muted-foreground">{t('showcase.staysHereList')}</dd></div>
      </dl>
      {code && <label className="flex items-start gap-2 text-sm"><Checkbox className="mt-0.5" checked={read} onCheckedChange={(v) => setRead(v === true)} /><span>{t('showcase.codeIsRead')}</span></label>}
      <Button type="submit" className="self-start" loading={send.isPending} disabled={!ready}>{t('showcase.send')}</Button>
    </form>
  );
}

/** What this workspace offers. `module` (from a module's own page) opens the form on it. */
export function OwnOffers({ data, module, onModuleDone }: { data: Showcase; module: string | null; onModuleDone: () => void }) {
  const { t } = useTranslation();
  const deal = useCanDeal();
  const modules = useModules();
  const [form, setForm] = useState<{ first: string; before?: OwnOffer } | null>(null);
  const choices = (modules.data?.modules ?? [])
    .filter((m) => m.installed && !m.blueprint.builtin && !data.taken_modules.includes(m.blueprint.id))
    .map((m) => ({ id: m.blueprint.id, name: m.blueprint.name, description: m.blueprint.description }));
  const asked = module && deal && choices.some((c) => c.id === module) ? { first: module, before: data.own.find((o) => o.module_id === module) } : null;
  const open = form ?? asked;
  const close = () => { setForm(null); onModuleDone(); };
  // A module already offered goes out again as its offer's next version.
  const free = choices.filter((c) => !data.own.some((o) => o.module_id === c.id));
  const start = deal && free.length > 0 && <Button size="sm" onClick={() => setForm({ first: free[0].id })}><Plus className="h-4 w-4" aria-hidden="true" />{t('showcase.offerOne')}</Button>;
  return (
    <div className="space-y-4">
      {data.own.length > 0 ? <>
        {start}
        <ul className="space-y-3">{data.own.map((o) => <OwnRow key={o.offer_id} offer={o} onNext={() => setForm({ first: o.module_id, before: o })} />)}</ul>
      </> : <QueryState query={modules}>{choices.length === 0
        ? <EmptyState icon={<Store className="h-8 w-8" />} title={t('showcase.noOwnModule')} description={t('showcase.noOwnModuleBody')} action={deal && <Button asChild variant="outline"><Link to="/?add=module">{t('showcase.makeModule')}</Link></Button>} />
        : <EmptyState icon={<Store className="h-8 w-8" />} title={t('showcase.emptyOwn')} action={start} />}</QueryState>}
      {deal && data.payout && <Disclosure title={t('showcase.payoutTitle')}><PayoutForm key={data.payout.iban} payout={data.payout} /></Disclosure>}
      <Sheet open={!!open} onOpenChange={(on) => { if (!on) close(); }}>
        <SheetContent side="right" className="w-full sm:max-w-lg">
          <SheetHeader>
            <SheetTitle>{t(open?.before ? 'showcase.newVersion' : 'showcase.offerOne')}</SheetTitle>
            <SheetDescription className="sr-only">{t('showcase.goesOutList')}</SheetDescription>
          </SheetHeader>
          {open && data.prices_open && !data.payout && <Disclosure title={t('showcase.payoutTitle')}><PayoutForm payout={null} /></Disclosure>}
          {open && <OfferForm data={data} key={`${open.first}:${open.before?.offer_id ?? ''}`} {...open} choices={open.before ? choices.filter((c) => c.id === open.before?.module_id || free.includes(c)) : free} onDone={close} />}
        </SheetContent>
      </Sheet>
    </div>
  );
}
