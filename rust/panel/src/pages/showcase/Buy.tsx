import { useState } from 'react';
import { useTranslation } from 'react-i18next';
import { CreditCard, FlaskConical } from 'lucide-react';
import { useNavigate } from 'react-router-dom';
import { buyOffer, tryOffer, type Payer, type ShowcaseDetail } from '@/api/showcase';
import { Button, Field, Input } from '@/components/ui';
import { useSession } from '@/auth/useSession';
import { formatMoney } from '@/lib/format';
import { isOwner } from '@/lib/roles';
import { putPage, useDeal, useShowcase } from './shared';

const PAYER = [['name', 60, 'name', 'text'], ['email', 100, 'email', 'email'], ['phone', 20, 'tel', 'tel'], ['address', 400, 'street-address', 'text']] as const;

/** Putting the module here for a few days before deciding on it; once per module. */
export function Try({ offer }: { offer: ShowcaseDetail }) {
  const { t } = useTranslation();
  const navigate = useNavigate();
  const attempt = useDeal(() => tryOffer(offer.offer_id), (r) => t(r.proposal ? 'showcase.waitsOwner' : 'showcase.trying'), (r) => navigate(putPage(r)));
  if (!offer.can_try) return null;
  return <Button variant="outline" loading={attempt.isPending} onClick={() => attempt.mutate(undefined)}><FlaskConical className="h-4 w-4" aria-hidden="true" />{t('showcase.try')}</Button>;
}

/** A module with a fixed price: tried first, or paid for on the page the order opens. */
export function Buy({ offer }: { offer: ShowcaseDetail }) {
  const { t, i18n } = useTranslation();
  const [open, setOpen] = useState(false);
  const [payer, setPayer] = useState<Payer>({ name: '', email: '', phone: '', address: '' });
  const price = offer.pricing.kind === 'price' ? offer.pricing.price_minor : 0;
  // An order at an earlier price cannot be paid any more.
  const waiting = useShowcase().data?.orders.find((o) => o.offer_id === offer.offer_id && !o.selling && o.pay_url && o.amount_minor === price);
  const buy = useDeal((body: Payer) => buyOffer(offer.offer_id, { ...body, price_minor: price }), () => t('showcase.ordered'), (o) => { if (o.pay_url) window.location.assign(o.pay_url); });
  // Paying puts its code to work, so only the owner pays for one.
  const owner = isOwner(useSession().data);
  const ready = PAYER.every(([key]) => payer[key].trim());
  if (offer.runs_code && !owner) return <div className="space-y-3"><p className="text-sm text-muted-foreground">{t('showcase.ownerBuys')}</p><Try offer={offer} /></div>;
  if (!open) {
    return (
      <div className="flex flex-wrap gap-2">
        {waiting && <Button asChild><a href={waiting.pay_url!}><CreditCard className="h-4 w-4" aria-hidden="true" />{t('showcase.goPay')}</a></Button>}
        {waiting
          ? <Button variant="ghost" onClick={() => { setPayer(waiting.payer); setOpen(true); }}>{t('showcase.fixPayer')}</Button>
          : <Button onClick={() => setOpen(true)}><CreditCard className="h-4 w-4" aria-hidden="true" />{t('showcase.buy', { price: formatMoney(price, 'TRY', i18n.language) })}</Button>}
        <Try offer={offer} />
      </div>
    );
  }
  return (
    <form className="space-y-4 rounded-lg border border-border p-4" onSubmit={(e) => { e.preventDefault(); if (ready) buy.mutate(payer); }}>
      <div>
        <h3 className="text-sm font-medium">{t('showcase.invoiceTo')}</h3>
        <p className="text-sm text-muted-foreground">{t('showcase.payerSeen')}</p>
      </div>
      {PAYER.map(([key, max, auto, type]) => (
        <Field key={key} label={t(`showcase.payer.${key}`)}>{({ id }) => <Input id={id} type={type} autoComplete={auto} maxLength={max} value={payer[key]} onChange={(e) => setPayer({ ...payer, [key]: e.target.value })} />}</Field>
      ))}
      {offer.runs_code && <p className="text-sm">{t('showcase.payingIsYes')}</p>}
      <div className="flex flex-wrap gap-2">
        <Button type="submit" loading={buy.isPending} disabled={!ready}>{t('showcase.toPayment')}</Button>
        <Button type="button" variant="ghost" onClick={() => setOpen(false)}>{t('common.cancel')}</Button>
      </div>
    </form>
  );
}
