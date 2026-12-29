import { useState } from 'react';
import { useTranslation } from 'react-i18next';
import { Tag } from 'lucide-react';
import { answerQuote, openQuote, type ShowcaseQuote } from '@/api/showcase';
import { Badge, Button, ConfirmDialog, EmptyState, Field, Input } from '@/components/ui';
import { minorDigits, parseMinor } from '@/lib/format';
import { PriceAnswer } from './OfferSheet';
import { useCanDeal, useDeal, usePrice } from './shared';

const TONES = { asked: 'warning', answered: 'info', accepted: 'warning', open: 'success', closed: 'neutral' } as const;

/** The seller's side: a price or a no, then the module opened once the money is there. */
function Selling({ quote }: { quote: ShowcaseQuote }) {
  const { t, i18n } = useTranslation();
  const [price, setPrice] = useState('');
  const [note, setNote] = useState(quote.answer ?? '');
  const [opening, setOpening] = useState(false);
  const [ending, setEnding] = useState(false);
  const answer = useDeal(
    (price_minor: number | null) => answerQuote(quote.quote_id, { ...(price_minor === null ? { turn_down: true as const } : { price_minor }), ...(note.trim() ? { answer: note.trim() } : {}) }),
    (q) => t(q.state === 'closed' ? 'showcase.closed' : 'showcase.priceSent'), () => setPrice(''),
  );
  const open = useDeal(() => openQuote(quote.quote_id), () => t('showcase.opened'), () => setOpening(false));
  const minor = parseMinor(price, minorDigits(quote.currency), i18n.language);
  const ok = minor !== null && minor >= 0;
  if (quote.state === 'accepted') {
    return <>
      <div className="flex flex-wrap gap-2">
        <Button size="sm" onClick={() => setOpening(true)}>{t('showcase.openIt')}</Button>
        <Button size="sm" variant="ghost" onClick={() => setEnding(true)}>{t('showcase.neverPaid')}</Button>
      </div>
      <ConfirmDialog open={ending} onOpenChange={setEnding} title={t('showcase.neverPaidTitle', { buyer: quote.buyer })} description={t('showcase.neverPaidBody')} confirmLabel={t('showcase.neverPaid')} loading={answer.isPending} onConfirm={() => answer.mutate(null)} />
      <ConfirmDialog open={opening} onOpenChange={setOpening} title={t('showcase.openTitle', { buyer: quote.buyer })} description={t('showcase.openBody')} confirmLabel={t('showcase.openIt')} loading={open.isPending} onConfirm={() => open.mutate(undefined)} />
    </>;
  }
  if (quote.state !== 'asked' && quote.state !== 'answered') return null;
  return (
    <form className="grid items-start gap-3 sm:grid-cols-[10rem_minmax(0,1fr)]" onSubmit={(e) => { e.preventDefault(); if (ok) answer.mutate(minor); }}>
      <Field label={t('showcase.price')} hint={t('showcase.priceHint')}>{({ id, describedBy }) => <Input id={id} aria-describedby={describedBy} inputMode="decimal" value={price} onChange={(e) => setPrice(e.target.value)} />}</Field>
      <Field label={t('showcase.answerLabel')}>{({ id }) => <Input id={id} maxLength={1000} value={note} onChange={(e) => setNote(e.target.value)} />}</Field>
      <div className="flex flex-wrap gap-2 sm:col-span-2">
        <Button type="submit" size="sm" disabled={!ok || answer.isPending}>{t('showcase.sendPrice')}</Button>
        <Button type="button" size="sm" variant="ghost" disabled={answer.isPending} onClick={() => answer.mutate(null)}>{t('showcase.turnDown')}</Button>
      </div>
    </form>
  );
}

function QuoteRow({ quote, onOffer }: { quote: ShowcaseQuote; onOffer: (id: string) => void }) {
  const { t } = useTranslation();
  const price = usePrice();
  const deal = useCanDeal();
  // An answered price to say yes to stands in its own box below.
  const answering = deal && !quote.selling && quote.state === 'answered';
  const priced = quote.price_minor !== null && quote.state !== 'closed' && !answering;
  return (
    <li className="space-y-3 rounded-lg border border-border bg-surface p-4">
      <div className="flex flex-wrap items-center gap-2">
        <span className="min-w-0 break-words font-medium">{quote.selling ? `${quote.buyer} · ${quote.title}` : quote.title}</span>
        <Badge tone={TONES[quote.state]}>{t(`showcase.quoteState.${quote.state}`)}</Badge>
        {priced && <span className="ms-auto font-semibold tabular-nums">{price(quote.price_minor!, quote.currency)}</span>}
      </div>
      <p className="whitespace-pre-wrap break-words text-sm text-muted-foreground">{quote.message}</p>
      {deal && quote.selling && <Selling key={quote.state} quote={quote} />}
      {answering && <PriceAnswer quote={quote} />}
      {!quote.selling && quote.state === 'closed' && quote.answer && <p className="break-words border-s-2 border-border ps-3 text-sm">{quote.answer}</p>}
      {!quote.selling && quote.state === 'accepted' && <p className="text-sm">{t('showcase.payOutside')}</p>}
      {!quote.selling && quote.state === 'open' && <Button size="sm" variant="outline" onClick={() => onOffer(quote.offer_id)}>{t('showcase.seeOffer')}</Button>}
    </li>
  );
}

/** The requests for a price, those asked of this workspace first. */
export function Quotes({ quotes, onOffer }: { quotes: ShowcaseQuote[]; onOffer: (id: string) => void }) {
  const { t } = useTranslation();
  if (quotes.length === 0) return <EmptyState icon={<Tag className="h-8 w-8" />} title={t('showcase.emptyQuotes')} />;
  const sides = [['showcase.selling', quotes.filter((q) => q.selling)], ['showcase.buying', quotes.filter((q) => !q.selling)]] as const;
  return (
    <div className="space-y-6">
      {sides.filter(([, list]) => list.length > 0).map(([label, list]) => (
        <section key={label} aria-label={t(label)} className="space-y-3">
          <h2 className="text-base font-medium">{t(label)}</h2>
          <ul className="space-y-3">{list.map((q) => <QuoteRow key={q.quote_id} quote={q} onOffer={onOffer} />)}</ul>
        </section>
      ))}
    </div>
  );
}
