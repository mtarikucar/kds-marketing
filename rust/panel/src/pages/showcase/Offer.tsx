import { useState } from 'react';
import { useTranslation } from 'react-i18next';
import { useNavigate } from 'react-router-dom';
import { ArrowRight, Check, Clock, HeartPulse, Lock, Plus, RefreshCw, Zap } from 'lucide-react';
import { askQuote, decideQuote, keepVersion, takeOffer, type ShowcaseDetail, type ShowcaseQuote } from '@/api/showcase';
import { Badge, Button, Callout, Field, Switch, Textarea } from '@/components/ui';
import { formatWhen } from '@/lib/format';
import { requirementLabel, requirementTerms } from '@/lib/requirements';
import { Touches } from '@/pages/own/OwnProposal';
import { useOwnWords } from '@/pages/own/words';
import { Buy, Try } from './Buy';
import { modulePage, putPage, useCanDeal, useDeal, usePrice } from './shared';

/** The price the seller named, and the buyer's yes or no to it. */
export function PriceAnswer({ quote }: { quote: ShowcaseQuote }) {
  const { t } = useTranslation();
  const price = usePrice();
  const decide = useDeal(
    (accept: boolean) => decideQuote(quote.quote_id, accept ? { accept, price_minor: quote.price_minor } : { accept }),
    (q) => t(q.state === 'closed' ? 'showcase.closed' : 'showcase.accepted'),
  );
  return (
    <div className="space-y-3 rounded-lg border border-border p-4">
      <p className="text-h3 font-semibold tabular-nums">{price(quote.price_minor ?? 0, quote.currency)}</p>
      {quote.answer && <p className="whitespace-pre-wrap break-words text-sm text-muted-foreground">{quote.answer}</p>}
      <div className="flex flex-wrap gap-2">
        <Button disabled={decide.isPending} onClick={() => decide.mutate(true)}><Check className="h-4 w-4" aria-hidden="true" />{t('showcase.accept')}</Button>
        <Button variant="ghost" disabled={decide.isPending} onClick={() => decide.mutate(false)}>{t('showcase.decline')}</Button>
      </div>
    </div>
  );
}

/** Asking the seller for a price. */
function Ask({ offer }: { offer: ShowcaseDetail }) {
  const { t } = useTranslation();
  const [message, setMessage] = useState('');
  const ask = useDeal((m: string) => askQuote(offer.offer_id, m), () => t('showcase.asked'));
  return (
    <form className="space-y-3" onSubmit={(e) => { e.preventDefault(); if (message.trim()) ask.mutate(message.trim()); }}>
      <Field label={t('showcase.askLabel')} hint={t('showcase.askSees')}>
        {({ id, describedBy }) => <Textarea id={id} aria-describedby={describedBy} rows={3} maxLength={1000} value={message} onChange={(e) => setMessage(e.target.value)} />}
      </Field>
      <Button type="submit" loading={ask.isPending} disabled={!message.trim()}>{t('showcase.askSend')}</Button>
    </form>
  );
}

/** What brings the module here for good: adding it, buying it, or a price asked and agreed. */
function Terms({ offer }: { offer: ShowcaseDetail }) {
  const { t } = useTranslation();
  const navigate = useNavigate();
  const { taken, quote } = offer;
  const update = !!taken && taken.runs && !taken.trial_until;
  const take = useDeal(
    () => takeOffer(offer.offer_id),
    (r) => t(r.proposal ? 'showcase.waitsOwner' : update ? 'showcase.updated' : 'showcase.added'),
    (r) => navigate(putPage(r)),
  );
  if (offer.can_take) {
    return (
      <Button loading={take.isPending} onClick={() => take.mutate(undefined)}>
        {update ? <RefreshCw className="h-4 w-4" aria-hidden="true" /> : <Plus className="h-4 w-4" aria-hidden="true" />}
        {t(update ? 'showcase.update' : 'showcase.add')}
      </Button>
    );
  }
  if (offer.pricing.kind === 'price') return <Buy offer={offer} />;
  return (
    <div className="space-y-4">
      {!quote ? <Ask offer={offer} />
        : quote.state === 'answered' ? <PriceAnswer quote={quote} />
          : <Callout tone="info"><span className="inline-flex items-start gap-2"><Clock className="mt-0.5 h-4 w-4 shrink-0" aria-hidden="true" />{t(quote.state === 'accepted' ? 'showcase.payOutside' : 'showcase.waitingPrice')}</span></Callout>}
      <Try offer={offer} />
    </div>
  );
}

/** Whether the next step is one button, which stands beside the module's name, or needs room of its own. */
export function oneButton(offer: ShowcaseDetail, deal: boolean): boolean {
  const { taken } = offer;
  if (taken?.trial_until) return false;
  if (taken && (taken.waits || (taken.runs && !taken.newer))) return true;
  return deal && !offer.clashes_with && offer.can_take;
}

/** What this business can do about the offer now. */
export function NextStep({ offer }: { offer: ShowcaseDetail }) {
  const { t } = useTranslation();
  const navigate = useNavigate();
  const deal = useCanDeal();
  const { taken } = offer;
  // With its own code it stands here only once the owner said yes; until then, or after a no, it can be asked for again.
  const waits = !!taken?.waits;
  const here = !!taken && (taken.runs || waits);
  if (taken && (taken.trial_until || waits || (here && !taken.newer))) {
    const go = here && <Button variant="outline" onClick={() => navigate(waits ? '/own-modules' : modulePage(taken.module_id))}>{t(waits ? 'showcase.waitsOwner' : 'showcase.openModule')}<ArrowRight className="h-4 w-4" aria-hidden="true" /></Button>;
    if (!taken.trial_until) return go;
    return (
      <div className="space-y-3">
        <p className="text-sm text-muted-foreground">{t('showcase.trialUntil', { when: formatWhen(taken.trial_until) })}</p>
        {deal && <Terms offer={offer} />}
        {go}
      </div>
    );
  }
  if (!deal) return <Callout tone="info">{t('showcase.readOnly')}</Callout>;
  if (offer.clashes_with) return <Callout tone="warning">{t('showcase.clash', { name: offer.clashes_with })}</Callout>;
  return <Terms offer={offer} />;
}

/** Whether newer versions of a taken module arrive here by themselves. */
export function Arrives({ offer }: { offer: ShowcaseDetail }) {
  const { t } = useTranslation();
  const deal = useCanDeal();
  const { taken } = offer;
  const keep = useDeal((on: boolean) => keepVersion(offer.offer_id, on), () => t(taken?.keeps_version ? 'showcase.comesAgain' : 'showcase.stays'));
  if (!offer.runs_code || !taken?.runs || taken.trial_until) return null;
  return (
    <section>
      <label htmlFor="arrives" className="flex items-center justify-between gap-4 text-sm font-medium">
        {t('showcase.comesItself')}
        <Switch id="arrives" aria-describedby="arrives-hint" checked={!taken.keeps_version} disabled={!deal || keep.isPending} onCheckedChange={(on) => keep.mutate(!on)} />
      </label>
      <p id="arrives-hint" className="mt-1 text-sm text-muted-foreground">{t('showcase.comesItselfHint')}</p>
    </section>
  );
}

/** What the seller adds to the steps: what is new in it, and what its own code does and may touch. */
export function OfferMore({ offer }: { offer: ShowcaseDetail }) {
  const { t } = useTranslation();
  const own = useOwnWords();
  return (
    <>
      <Arrives offer={offer} />
      {offer.name !== offer.title && <p className="text-sm text-muted-foreground">{t('showcase.nameHere', { name: offer.name })}</p>}
      {offer.support && <p className="break-words text-sm"><span className="font-medium">{t('showcase.support')}</span> · {offer.support}</p>}
      {offer.description && offer.description !== offer.summary && <p className="whitespace-pre-wrap break-words text-sm leading-6">{offer.description}</p>}
      {offer.note && <section><h2 className="mb-1 text-base font-semibold">{t('showcase.whatsNew')}</h2><p className="break-words text-sm text-muted-foreground">{offer.note}</p></section>}
      {offer.code?.health_records && <p><Badge tone="warning"><HeartPulse className="h-3.5 w-3.5" aria-hidden="true" />{t('showcase.health')}</Badge></p>}
      {offer.code && offer.code.touches.length > 0 && <section><h2 className="mb-2 text-base font-semibold">{t('showcase.mayDo')}</h2><Touches touches={offer.code.touches} /></section>}
      {offer.code && offer.code.does.length > 0 && <section><h2 className="mb-1 flex items-center gap-1.5 text-base font-semibold"><Zap className="h-4 w-4 text-primary" aria-hidden="true" />{own.itself}</h2><ul className="text-sm leading-6">{offer.code.does.map((d) => <li key={d} className="break-words">{d}</li>)}</ul></section>}
    </>
  );
}

/** What has to be connected before a module can work, and what is already. */
export function Needs({ requirements, missing }: { requirements: string[]; missing: string[] }) {
  const { t, i18n } = useTranslation();
  const or = i18n.language.startsWith('tr') ? 'veya' : 'or';
  if (requirements.length === 0) return null;
  return (
    <section>
      <h2 className="mb-2 text-base font-semibold">{t('showcase.needs')}</h2>
      <ul className="space-y-2">
        {requirements.map((r) => {
          const unmet = missing.includes(r.split('|').map((x) => x.trim()).join('|'));
          return (
            <li key={r} className="flex items-start gap-2 text-sm">
              {requirementTerms(r) && (unmet
                ? <Lock className="mt-0.5 h-4 w-4 shrink-0 text-warning" aria-label={t('showcase.notConnected')} />
                : <Check className="mt-0.5 h-4 w-4 shrink-0 text-success" aria-label={t('showcase.connected')} />)}
              <span className="min-w-0 break-words">{requirementLabel(t, r, or)}</span>
            </li>
          );
        })}
      </ul>
    </section>
  );
}
