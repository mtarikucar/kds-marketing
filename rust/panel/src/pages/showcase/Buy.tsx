import { useState } from 'react';
import { useTranslation } from 'react-i18next';
import { CreditCard, FlaskConical } from 'lucide-react';
import { useNavigate } from 'react-router-dom';
import { buyOffer, tryOffer, type Payer, type ShowcaseDetail } from '@/api/showcase';
import { Button, Field, Input } from '@/components/ui';
import { formatMoney } from '@/lib/format';
import { modulePage, useDeal, useShowcase } from './shared';

const PAYER = [['name', 60, 'name', 'text'], ['email', 100, 'email', 'email'], ['phone', 20, 'tel', 'tel'], ['address', 400, 'street-address', 'text']] as const;

/** A module with a fixed price: tried first, or paid for on the page the order opens. */
export function Buy({ offer }: { offer: ShowcaseDetail }) {
  const { t, i18n } = useTranslation();
  const navigate = useNavigate();
  const waiting = useShowcase().data?.orders.find((o) => o.offer_id === offer.offer_id && !o.selling && o.pay_url);
  const [open, setOpen] = useState(false);
  const [payer, setPayer] = useState<Payer>({ name: '', email: '', phone: '', address: '' });
  const price = offer.pricing.kind === 'price' ? offer.pricing.price_minor : 0;
  const attempt = useDeal(() => tryOffer(offer.offer_id), () => t('showcase.trying'), (r) => navigate(modulePage(r.module_id)));
  const buy = useDeal((body: Payer) => buyOffer(offer.offer_id, { ...body, price_minor: price }), () => t('showcase.ordered'), (o) => { if (o.pay_url) window.location.assign(o.pay_url); });
  const ready = PAYER.every(([key]) => payer[key].trim());
  if (waiting) return <Button asChild><a href={waiting.pay_url!}><CreditCard className="h-4 w-4" aria-hidden="true" />{t('showcase.goPay')}</a></Button>;
  if (!open) {
    return (
      <div className="flex flex-wrap gap-2">
        <Button onClick={() => setOpen(true)}><CreditCard className="h-4 w-4" aria-hidden="true" />{t('showcase.buy', { price: formatMoney(price, 'TRY', i18n.language) })}</Button>
        {offer.can_try && <Button variant="outline" loading={attempt.isPending} onClick={() => attempt.mutate(undefined)}><FlaskConical className="h-4 w-4" aria-hidden="true" />{t('showcase.try')}</Button>}
      </div>
    );
  }
  return (
    <form className="space-y-4 rounded-lg border border-border p-4" onSubmit={(e) => { e.preventDefault(); if (ready) buy.mutate(payer); }}>
      <h3 className="text-sm font-medium">{t('showcase.invoiceTo')}</h3>
      {PAYER.map(([key, max, auto, type]) => (
        <Field key={key} label={t(`showcase.payer.${key}`)}>{({ id }) => <Input id={id} type={type} autoComplete={auto} maxLength={max} value={payer[key]} onChange={(e) => setPayer({ ...payer, [key]: e.target.value })} />}</Field>
      ))}
      <div className="flex flex-wrap gap-2">
        <Button type="submit" loading={buy.isPending} disabled={!ready}>{t('showcase.toPayment')}</Button>
        <Button type="button" variant="ghost" onClick={() => setOpen(false)}>{t('common.cancel')}</Button>
      </div>
    </form>
  );
}
