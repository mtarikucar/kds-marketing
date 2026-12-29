import { useState } from 'react';
import { useTranslation } from 'react-i18next';
import { CreditCard } from 'lucide-react';
import { refundOrder, type ShowcaseOrder } from '@/api/showcase';
import { Badge, Button, ConfirmDialog, EmptyState } from '@/components/ui';
import { formatMoney, formatWhen } from '@/lib/format';
import { useDeal } from './shared';

const TONES = { waiting: 'warning', paid: 'success', refunding: 'warning', refunded: 'neutral' } as const;

type Viewer = 'buyer' | 'seller' | 'reviewer';

/** A paid module, as one of its sides or the reviewer sees it. */
function OrderRow({ order: o, viewer }: { order: ShowcaseOrder; viewer: Viewer }) {
  const { t, i18n } = useTranslation();
  const [asking, setAsking] = useState(false);
  const refund = useDeal(() => refundOrder(o.order_id, o.amount_minor), (r) => t(r.state === 'refunded' ? 'showcase.refunded' : 'showcase.refundStarted'), () => setAsking(false));
  const money = (minor: number) => formatMoney(minor, o.currency, i18n.language);
  const buying = viewer === 'buyer';
  return (
    <li className="space-y-3 rounded-lg border border-border bg-surface p-4">
      <div className="flex flex-wrap items-center gap-2">
        <span className="min-w-0 break-words font-medium">{buying ? o.title : `${o.payer.name} · ${o.title}`}</span>
        <Badge tone={TONES[o.state]}>{t(`showcase.orderState.${o.state}`)}</Badge>
        <span className="ms-auto font-semibold tabular-nums">{money(o.amount_minor)}</span>
      </div>
      <p className="break-words text-sm text-muted-foreground">
        {(buying ? [o.seller.name, o.seller.contact] : [o.payer.email, o.payer.phone, o.payer.address]).join(' · ')}
      </p>
      {!buying && o.state === 'paid' && (
        <p className="text-sm">
          {t(`showcase.${viewer === 'seller' ? 'transfer' : 'sellerTransfer'}.${o.transfer}`, { amount: money(o.seller_minor), when: formatWhen(o.transfer_from, i18n.language) })}
          {o.transfer_refused && <span className="text-danger"> {t(`showcase.accountRefused.${viewer}`)}</span>}
        </p>
      )}
      {(o.pay_url || (!buying && o.can_refund)) && (
        <div className="flex flex-wrap gap-2">
          {o.pay_url && <Button asChild size="sm"><a href={o.pay_url}>{t('showcase.goPay')}</a></Button>}
          {!buying && o.can_refund && <Button size="sm" variant="ghost" onClick={() => setAsking(true)}>{t('showcase.refund')}</Button>}
        </div>
      )}
      <ConfirmDialog open={asking} onOpenChange={setAsking} title={t('showcase.refundTitle', { amount: money(o.amount_minor) })} description={t('showcase.refundBody')} confirmLabel={t('showcase.refund')} loading={refund.isPending} onConfirm={() => refund.mutate(undefined)} />
    </li>
  );
}

function Side({ label, orders, viewer }: { label: string; orders: ShowcaseOrder[]; viewer: Viewer }) {
  if (orders.length === 0) return null;
  return (
    <section aria-label={label} className="space-y-3">
      <h2 className="text-base font-medium">{label}</h2>
      <ul className="space-y-3">{orders.map((o) => <OrderRow key={o.order_id} order={o} viewer={viewer} />)}</ul>
    </section>
  );
}

/** The paid modules, those sold from here first. */
export function Orders({ orders }: { orders: ShowcaseOrder[] }) {
  const { t } = useTranslation();
  if (orders.length === 0) return <EmptyState icon={<CreditCard className="h-8 w-8" />} title={t('showcase.emptyOrders')} />;
  return (
    <div className="space-y-6">
      <Side label={t('showcase.sold')} orders={orders.filter((o) => o.selling)} viewer="seller" />
      <Side label={t('showcase.bought')} orders={orders.filter((o) => !o.selling)} viewer="buyer" />
    </div>
  );
}

/** Every business's paid modules, for the reviewer. */
export function AllSales({ orders }: { orders: ShowcaseOrder[] }) {
  const { t } = useTranslation();
  return <Side label={t('showcase.allSales')} orders={orders} viewer="reviewer" />;
}
