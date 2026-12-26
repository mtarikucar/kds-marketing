import { useMutation, useQueryClient } from '@tanstack/react-query';
import { useTranslation } from 'react-i18next';
import { Plus } from 'lucide-react';
import { answerApproval, type ApprovalAnswer } from '@/api/sales';
import type { BudgetItemOut, BudgetKind, BudgetPeriod } from '@/api/types';
import { Button, cn, toast } from '@/components/ui';
import { formatAmount } from '@/lib/budget';
import { errorMessage } from '@/lib/errors';
import { formatMoney } from '@/lib/format';
import { percentWords } from '@/pages/results/words';

const TR = {
  title: 'Aylık bütçenin dağılımı', used: 'harcandı', set: 'Pay ayır', none: 'Ayrılmadı', waiting: 'Onayını bekleyen harcamalar', yes: 'Onayla', no: 'Reddet', approved: 'Harcama onaylandı.', refused: 'Harcama reddedildi.',
  groups: { ad_budget: 'Reklam', cash: 'Üretim', tools: 'Araçlar' } as Partial<Record<BudgetKind, string>>,
};
const EN: typeof TR = {
  title: 'How the monthly budget is split', used: 'spent', set: 'Set a share', none: 'Not set', waiting: 'Expenses waiting for your approval', yes: 'Approve', no: 'Refuse', approved: 'The expense is approved.', refused: 'The expense is refused.',
  groups: { ad_budget: 'Advertising', cash: 'Production', tools: 'Tools' },
};
const GROUPS = [
  { kind: 'ad_budget', fill: 'bg-primary' },
  { kind: 'cash', fill: 'bg-warning' },
  { kind: 'tools', fill: 'bg-success' },
] as const;
const MONTHS: Partial<Record<BudgetPeriod, number>> = { daily: 30, weekly: 30 / 7, monthly: 1 };

/** The advertising, production and tools money of one currency, each by the month. */
export function sharesOf(items: BudgetItemOut[]) {
  const live = items.filter((e) => !e.item.retired_at && e.item.unit.kind === 'currency' && MONTHS[e.item.period] && GROUPS.some((g) => g.kind === e.item.kind));
  const currencies = [...new Set(live.map((e) => (e.item.unit.kind === 'currency' ? e.item.unit.value : '')))];
  return currencies.map((currency) => {
    const groups = GROUPS.map(({ kind, fill }) => {
      const own = live.filter((e) => e.item.kind === kind && e.item.unit.kind === 'currency' && e.item.unit.value === currency);
      const cap = own.reduce((sum, e) => sum + e.item.cap * MONTHS[e.item.period]!, 0);
      // How far each item is into its own period, weighed by its size.
      const used = own.reduce((sum, e) => sum + e.spent_in_period * MONTHS[e.item.period]!, 0);
      return { kind, fill, cap: Math.round(cap), used: cap > 0 ? used / cap : 0 };
    });
    const all = groups.reduce((sum, g) => sum + g.cap, 0);
    return { currency, groups: groups.map((g) => ({ ...g, share: all > 0 ? (g.cap / all) * 100 : 0 })) };
  }).filter((c) => c.groups.some((g) => g.cap > 0));
}

export function BudgetShares({ items, onSet }: { items: BudgetItemOut[]; onSet?: (kind: BudgetKind) => void }) {
  const { i18n } = useTranslation();
  const copy = i18n.language?.startsWith('en') ? EN : TR;
  return sharesOf(items).map(({ currency, groups }) => (
    <section key={currency} aria-label={copy.title} className="min-w-0 rounded-lg border border-border bg-surface p-4">
      <h2 className="mb-3 text-sm font-semibold">{copy.title}</h2>
      <div aria-hidden="true" className="mb-4 flex h-2.5 gap-0.5 overflow-hidden rounded-full">
        {groups.filter((g) => g.cap > 0).map((g) => <span key={g.kind} className={g.fill} style={{ width: `${g.share}%` }} />)}
      </div>
      <dl className="grid gap-4 sm:grid-cols-3">
        {groups.map((g) => (
          <div key={g.kind} className="min-w-0">
            <dt className="flex items-center gap-2 text-sm"><span aria-hidden="true" className={cn('h-2.5 w-2.5 rounded-sm', g.cap > 0 ? g.fill : 'bg-border')} />{copy.groups[g.kind]}{g.cap > 0 && <span className="text-muted-foreground">{percentWords(Math.round(g.share), i18n.language)}</span>}</dt>
            {g.cap > 0 ? (
              <dd className="mt-1">
                <span className="text-lg font-semibold tabular-nums">{formatMoney(g.cap, currency, i18n.language)}</span>
                <span className={cn('block text-xs tabular-nums', g.used > 1 ? 'font-medium text-danger' : 'text-muted-foreground')}>{percentWords(Math.round(g.used * 100), i18n.language)} {copy.used}</span>
              </dd>
            ) : (
              <dd className="mt-1 text-sm text-muted-foreground">{onSet ? <Button size="sm" variant="outline" onClick={() => onSet(g.kind)}><Plus aria-hidden="true" className="h-3.5 w-3.5" />{copy.set}</Button> : copy.none}</dd>
            )}
          </div>
        ))}
      </dl>
    </section>
  ));
}

/** The expenses agents asked for: what for, how much and from which item, answered in one press. */
export function WaitingExpenses({ items, manage }: { items: BudgetItemOut[]; manage: boolean }) {
  const { t, i18n } = useTranslation();
  const copy = i18n.language?.startsWith('en') ? EN : TR;
  const client = useQueryClient();
  const answer = useMutation({
    mutationFn: ({ id, is }: { id: string; is: ApprovalAnswer }) => answerApproval(id, is),
    onSuccess: (_, { is }) => { toast.success(is === 'approved' ? copy.approved : copy.refused); },
    onError: (err) => toast.error(errorMessage(t, err)),
    onSettled: () => Promise.all([client.invalidateQueries({ queryKey: ['budget'] }), client.invalidateQueries({ queryKey: ['results-reviews'] })]),
  });
  const rows = items.flatMap((e) => (e.waiting ?? []).map((a) => ({ a, item: e.item })));
  if (rows.length === 0) return null;
  return (
    <section aria-labelledby="budget-waiting" className="rounded-lg border border-warning/30 bg-warning-subtle p-4">
      <h2 id="budget-waiting" className="mb-1 text-sm font-semibold">{copy.waiting}</h2>
      <ul>
        {rows.map(({ a, item }) => {
          const amount = Number(a.version);
          const busy = answer.isPending && answer.variables.id === a.id;
          return (
            <li key={a.id} className="flex flex-wrap items-center gap-x-4 gap-y-2 border-t border-warning/20 py-3 first:border-t-0 last:pb-0">
              <span className="min-w-0 flex-1 basis-48">
                <span className="block text-sm [overflow-wrap:anywhere]">{a.question}</span>
                <span className="block text-xs text-muted-foreground">{item.name}</span>
              </span>
              <span className="font-semibold tabular-nums">{Number.isFinite(amount) ? formatAmount(t, amount, item.unit, i18n.language) : a.version}</span>
              {manage && (
                <span className="flex gap-2">
                  <Button size="sm" disabled={busy} onClick={() => answer.mutate({ id: a.id, is: 'approved' })}>{copy.yes}</Button>
                  <Button size="sm" variant="outline" disabled={busy} onClick={() => answer.mutate({ id: a.id, is: 'rejected' })}>{copy.no}</Button>
                </span>
              )}
            </li>
          );
        })}
      </ul>
    </section>
  );
}
