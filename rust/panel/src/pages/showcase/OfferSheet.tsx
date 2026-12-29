import { useState } from 'react';
import { useQuery } from '@tanstack/react-query';
import { useTranslation } from 'react-i18next';
import { useNavigate } from 'react-router-dom';
import { ArrowDownToLine, ArrowRight, ArrowUpFromLine, Check, Clock, Lock, Plus, RefreshCw } from 'lucide-react';
import { askQuote, decideQuote, getOffer, takeOffer, type ShowcaseDetail, type ShowcaseQuote } from '@/api/showcase';
import { QueryState } from '@/components/QueryState';
import { Button, Callout, Field, Sheet, SheetContent, SheetDescription, SheetHeader, SheetTitle, Textarea } from '@/components/ui';
import { formatMoney } from '@/lib/format';
import { useKindWords } from '@/lib/flow';
import { requirementLabel, requirementTerms } from '@/lib/requirements';
import { PriceBadge, Steps, useCanDeal, useDeal } from './shared';

const modulePage = (id: string) => `/modules/${encodeURIComponent(id)}`;

/** The price the seller named, and the buyer's yes or no to it. */
export function PriceAnswer({ quote }: { quote: ShowcaseQuote }) {
  const { t, i18n } = useTranslation();
  const decide = useDeal(
    (accept: boolean) => decideQuote(quote.quote_id, accept ? { accept, price_minor: quote.price_minor } : { accept }),
    (q) => t(q.state === 'closed' ? 'showcase.closed' : 'showcase.accepted'),
  );
  return (
    <div className="space-y-3 rounded-lg border border-border p-4">
      <p className="text-h3 font-semibold tabular-nums">{quote.price_minor === 0 ? t('showcase.free') : formatMoney(quote.price_minor ?? 0, quote.currency, i18n.language)}</p>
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

/** The one step this business can take on the offer now. */
function NextStep({ offer }: { offer: ShowcaseDetail }) {
  const { t } = useTranslation();
  const navigate = useNavigate();
  const deal = useCanDeal();
  const take = useDeal(
    () => takeOffer(offer.offer_id),
    () => t(offer.taken ? 'showcase.updated' : 'showcase.added'),
    (r) => navigate(modulePage(r.module_id)),
  );
  const { taken, quote } = offer;
  if (taken && !taken.newer) {
    return <Button variant="outline" onClick={() => navigate(modulePage(taken.module_id))}>{t('showcase.openModule')}<ArrowRight className="h-4 w-4" aria-hidden="true" /></Button>;
  }
  if (!deal) return <Callout tone="info">{t('showcase.readOnly')}</Callout>;
  if (offer.can_take) {
    return (
      <Button loading={take.isPending} onClick={() => take.mutate(undefined)}>
        {taken ? <RefreshCw className="h-4 w-4" aria-hidden="true" /> : <Plus className="h-4 w-4" aria-hidden="true" />}
        {t(taken ? 'showcase.update' : 'showcase.add')}
      </Button>
    );
  }
  if (!quote) return <Ask offer={offer} />;
  if (quote.state === 'answered') return <PriceAnswer quote={quote} />;
  return <Callout tone="info"><span className="inline-flex items-start gap-2"><Clock className="mt-0.5 h-4 w-4 shrink-0" aria-hidden="true" />{t(quote.state === 'accepted' ? 'showcase.payOutside' : 'showcase.waitingPrice')}</span></Callout>;
}

function Detail({ offer }: { offer: ShowcaseDetail }) {
  const { t, i18n } = useTranslation();
  const words = useKindWords();
  const or = i18n.language.startsWith('tr') ? 'veya' : 'or';
  const kinds = [[t('showcase.takes'), offer.consumes, ArrowDownToLine], [t('showcase.gives'), offer.produces, ArrowUpFromLine]] as const;
  return (
    <div className="flex min-w-0 flex-col gap-6">
      <NextStep offer={offer} />
      {offer.description && offer.description !== offer.summary && <p className="whitespace-pre-wrap break-words text-sm leading-6">{offer.description}</p>}
      {offer.note && <section><h3 className="mb-1 text-sm font-medium">{t('showcase.whatsNew')}</h3><p className="break-words text-sm text-muted-foreground">{offer.note}</p></section>}
      {offer.steps.length > 0 && <section><h3 className="mb-1 text-sm font-medium">{t('showcase.steps')}</h3><Steps steps={offer.steps} /></section>}
      {kinds.some(([, list]) => list.length > 0) && (
        <dl className="grid gap-4 sm:grid-cols-2">
          {kinds.filter(([, list]) => list.length > 0).map(([label, list, Icon]) => (
            <div key={label}>
              <dt className="mb-1.5 flex items-center gap-1.5 text-sm font-medium"><Icon className="h-4 w-4 text-muted-foreground" aria-hidden="true" />{label}</dt>
              <dd className="flex flex-wrap gap-1.5">{list.map((k) => <span key={k} className="rounded bg-surface-muted px-2 py-0.5 text-xs">{words.name(k)}</span>)}</dd>
            </div>
          ))}
        </dl>
      )}
      {offer.requirements.length > 0 && (
        <section>
          <h3 className="mb-2 text-sm font-medium">{t('showcase.needs')}</h3>
          <ul className="space-y-2">
            {offer.requirements.map((r) => {
              const unmet = offer.missing.includes(r.split('|').map((x) => x.trim()).join('|'));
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
      )}
    </div>
  );
}

/** An offer of another business, opened from the showcase. */
export function OfferSheet({ id, onClose }: { id: string | null; onClose: () => void }) {
  const { t } = useTranslation();
  const offer = useQuery({ queryKey: ['showcase', 'offer', id], queryFn: () => getOffer(id!), enabled: !!id, refetchInterval: 20_000 });
  return (
    <Sheet open={!!id} onOpenChange={(open) => { if (!open) onClose(); }}>
      <SheetContent side="right" className="w-full sm:max-w-lg">
        <SheetHeader>
          <SheetTitle>{offer.data?.title ?? t('showcase.title')}</SheetTitle>
          <SheetDescription>{offer.data?.summary ?? ''}</SheetDescription>
          {offer.data && <p className="flex flex-wrap items-center gap-2 pt-1 text-caption text-muted-foreground"><span>{offer.data.seller}</span><PriceBadge pricing={offer.data.pricing} /><span>{t('showcase.version', { n: offer.data.version })}</span></p>}
        </SheetHeader>
        <QueryState query={offer}>{offer.data && <Detail offer={offer.data} />}</QueryState>
      </SheetContent>
    </Sheet>
  );
}
