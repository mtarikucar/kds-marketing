import { useState } from 'react';
import { useMutation, useQuery } from '@tanstack/react-query';
import { useTranslation } from 'react-i18next';
import { Wallet } from 'lucide-react';
import { listOrders, payOrder } from '@/api/sales';
import { QueryState } from '@/components/QueryState';
import { Button } from '@/components/ui';
import { formatMoney, minorDigits, parseMinor } from '@/lib/format';
import { OrderCard, OrderForm, ordersKey, Templates, useRefusal } from '../SalesPage';
import { formClass, Line, type StepProps } from './parts';
import { useGuideWords } from './words';

function useOrders() {
  return useQuery({ queryKey: ordersKey(false), queryFn: () => listOrders(false) });
}

export function SalesStep({ step, done }: StepProps) {
  const orders = useOrders();
  return (
    <QueryState query={orders}>
      {orders.data && step === 'stages' && <Templates stages={orders.data.stages} onChosen={done} />}
      {step === 'order' && <div className={formClass}><OrderForm onOpened={done} /></div>}
      {step === 'pay' && <Pay done={done} />}
    </QueryState>
  );
}

function Pay({ done }: { done: () => Promise<unknown> }) {
  const { i18n } = useTranslation();
  const copy = useGuideWords().sales;
  const refused = useRefusal();
  const item = useOrders().data?.items.find((i) => !i.order.closed_at);
  const [amount, setAmount] = useState('');
  const pay = useMutation({ mutationFn: (minor: number) => payOrder(item!.order.id, minor), onSuccess: done, onError: refused });
  if (!item) return null;
  const { order } = item;
  const left = order.amount_minor - order.paid_minor;
  const typed = parseMinor(amount, minorDigits(order.currency), i18n.language);
  const money = (minor: number) => formatMoney(minor, order.currency, i18n.language);
  return (
    <div className={formClass}>
      <div>
        <p className="text-h3 [overflow-wrap:anywhere]">{order.product}</p>
        <p className="mt-1 text-sm tabular-nums text-muted-foreground">{money(order.amount_minor)}</p>
      </div>
      <div className="grid gap-3 sm:grid-cols-2">
        <Button size="lg" variant="outline" disabled={pay.isPending} onClick={() => pay.mutate(left)}>{copy.all} · {money(left)}</Button>
        <Button size="lg" variant="outline" disabled={pay.isPending || left < 2} onClick={() => pay.mutate(Math.round(left / 2))}>{copy.half} · {money(Math.round(left / 2))}</Button>
      </div>
      <form className="flex items-end gap-2" onSubmit={(e) => { e.preventDefault(); if (typed && typed > 0 && !pay.isPending) pay.mutate(typed); }}>
        <div className="flex-1"><Line label={copy.amount} inputMode="decimal" value={amount} onChange={(e) => setAmount(e.target.value)} /></div>
        <Button type="submit" size="lg" className="h-11" disabled={!typed || typed <= 0} loading={pay.isPending}><Wallet aria-hidden="true" className="h-4 w-4" />{copy.save}</Button>
      </form>
    </div>
  );
}

/** The order where it stands now, moving on from here as on the board. */
export function SalesResult({ onOpen }: { onOpen: () => void }) {
  const orders = useOrders();
  const item = orders.data?.items[0];
  const stages = orders.data?.stages.stages ?? [];
  const at = stages.findIndex((s) => s.key === item?.order.stage);
  return (
    <QueryState query={orders}>
      {item && (
        <div className="flex flex-col gap-4">
          <ol className="flex flex-wrap items-center gap-2 text-sm">
            {stages.map((s, i) => (i >= at || !s.inbox) && (
              <li key={s.key} aria-current={i === at ? 'step' : undefined} className={i === at ? 'rounded-full bg-primary px-3 py-1 font-medium text-primary-foreground' : 'rounded-full bg-surface-muted px-3 py-1 text-muted-foreground'}>{s.label}</li>
            ))}
          </ol>
          <ul className="max-w-sm"><OrderCard item={item} stages={stages} onOpen={onOpen} /></ul>
        </div>
      )}
    </QueryState>
  );
}
