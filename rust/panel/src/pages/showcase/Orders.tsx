import { useState } from 'react';
import { useTranslation } from 'react-i18next';
import { CreditCard } from 'lucide-react';
import { refundOrder, type ShowcaseOrder } from '@/api/showcase';
import { Badge, Button, ConfirmDialog, EmptyState } from '@/components/ui';
import { formatMoney, formatWhen } from '@/lib/format';
import { useDeal } from './shared';

const TONES = { waiting: 'warning', paid: 'success', refunding: 'warning', refunded: 'neutral' } as const;

/** A paid module; `refunds`: whoever looks may give the money back. */
function OrderRow({ order: o, refunds }: { order: ShowcaseOrder; refunds: boolean }) {
  const { t, i18n } = useTranslation();
  const [asking, setAsking] = useState(false);
  const refund = useDeal(() => refundOrder(o.order_id), (r) => t(r.state === 'refunded' ? 'showcase.refunded' : 'showcase.refundStarted'), () => setAsking(false));
  const money = (minor: number) => formatMoney(minor, o.currency, i18n.language);
  const other = refunds ? o.payer : null;
  const share = o.state === 'paid' && refunds;
  return (
    <li className="space-y-3 rounded-lg border border-border bg-surface p-4">
      <div className="flex flex-wrap items-center gap-2">
        <span className="min-w-0 break-words font-medium">{refunds ? `${o.payer.name} · ${o.title}` : o.title}</span>
        <Badge tone={TONES[o.state]}>{t(`showcase.orderState.${o.state}`)}</Badge>
        <span className="ms-auto font-semibold tabular-nums">{money(o.amount_minor)}</span>
      </div>
      <p className="break-words text-sm text-muted-foreground">
        {other ? [other.email, other.phone, other.address].join(' · ') : [o.seller.name, o.seller.contact].join(' · ')}
      </p>
      {share && (
        <p className="text-sm">
          {t(`showcase.transfer.${o.transfer}`, { amount: money(o.seller_minor), when: formatWhen(o.transfer_from, i18n.language) })}
          {o.transfer_reason && <span className="text-danger"> {o.transfer_reason}</span>}
        </p>
      )}
      {(o.pay_url || (refunds && o.can_refund)) && (
        <div className="flex flex-wrap gap-2">
          {o.pay_url && <Button asChild size="sm"><a href={o.pay_url}>{t('showcase.goPay')}</a></Button>}
          {refunds && o.can_refund && <Button size="sm" variant="ghost" onClick={() => setAsking(true)}>{t('showcase.refund')}</Button>}
        </div>
      )}
      <ConfirmDialog open={asking} onOpenChange={setAsking} title={t('showcase.refundTitle', { amount: money(o.amount_minor) })} description={t('showcase.refundBody')} confirmLabel={t('showcase.refund')} loading={refund.isPending} onConfirm={() => refund.mutate(undefined)} />
    </li>
  );
}

function Side({ label, orders, refunds }: { label: string; orders: ShowcaseOrder[]; refunds: boolean }) {
  if (orders.length === 0) return null;
  return (
    <section aria-label={label} className="space-y-3">
      <h2 className="text-base font-medium">{label}</h2>
      <ul className="space-y-3">{orders.map((o) => <OrderRow key={o.order_id} order={o} refunds={refunds} />)}</ul>
    </section>
  );
}

/** The paid modules, those sold from here first. */
export function Orders({ orders }: { orders: ShowcaseOrder[] }) {
  const { t } = useTranslation();
  if (orders.length === 0) return <EmptyState icon={<CreditCard className="h-8 w-8" />} title={t('showcase.emptyOrders')} />;
  return (
    <div className="space-y-6">
      <Side label={t('showcase.sold')} orders={orders.filter((o) => o.selling)} refunds />
      <Side label={t('showcase.bought')} orders={orders.filter((o) => !o.selling)} refunds={false} />
    </div>
  );
}

/** Every business's paid modules, for the reviewer. */
export function AllSales({ orders }: { orders: ShowcaseOrder[] }) {
  const { t } = useTranslation();
  return <Side label={t('showcase.allSales')} orders={orders} refunds />;
}
