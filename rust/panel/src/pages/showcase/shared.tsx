import { useState } from 'react';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { useTranslation } from 'react-i18next';
import { ArrowDownToLine, ArrowUpFromLine, ChevronDown } from 'lucide-react';
import { getShowcase, getShowcaseNumbers, type Pricing, type Put, type ShowcaseQuote } from '@/api/showcase';
import { isApiError } from '@/api/client';
import { useSession } from '@/auth/useSession';
import { Badge, cn, toast } from '@/components/ui';
import { errorMessage } from '@/lib/errors';
import { formatMoney } from '@/lib/format';
import { flowKey, useKindWords } from '@/lib/flow';
import { modulesKey } from '@/lib/modules';
import { can, currentMembership } from '@/lib/roles';

export const modulePage = (id: string) => `/modules/${encodeURIComponent(id)}`;

/** Where a module put here goes on: its page, or the owner's answer to its code. */
export const putPage = (r: Put) => (r.proposal ? '/own-modules' : modulePage(r.module_id));

export const showcaseKey = (workspaceId: string | null | undefined) => ['showcase', workspaceId] as const;

/** The showcase as this workspace sees it; `watch`ed, it is read again now and then, for the other side's answer. */
export function useShowcase({ on = true, watch = true } = {}) {
  const workspaceId = useSession().data?.current_workspace;
  return useQuery({ queryKey: showcaseKey(workspaceId), queryFn: getShowcase, enabled: on && !!workspaceId, refetchInterval: watch ? 20_000 : false, staleTime: watch ? undefined : 60_000 });
}

/** How many businesses have each module: counted over all of them, so read less often than the offers. */
export function useNumbers(on = true) {
  const workspaceId = useSession().data?.current_workspace;
  return useQuery({ queryKey: [...showcaseKey(workspaceId), 'numbers'], queryFn: getShowcaseNumbers, enabled: on && !!workspaceId, staleTime: 60_000 });
}

/** Whether a quote waits for this side's next step. */
export const waitsHere = (q: ShowcaseQuote) => (q.selling ? q.state === 'asked' || q.state === 'accepted' : q.state === 'answered');

/** Who may add modules here speaks for the business on the showcase too. */
export function useCanDeal(): boolean {
  const me = useSession().data;
  return currentMembership(me)?.workspace_status === 'active' && can(me, 'capabilities.manage');
}

const REFUSALS = [
  'payments_not_open', 'jeetas_own_module', 'not_your_module', 'offered_already', 'quote_needed', 'not_by_quote', 'quote_open',
  'quote_moved_on', 'price_changed', 'review_moved_on', 'not_a_reviewer', 'not_paid', 'no_trial_needed',
  'tried_already', 'payout_needed', 'nothing_to_refund', 'refund_running', 'refund_refused', 'clashes', 'nothing_to_pay', 'not_for_a_price',
  'stands_in_a_page', 'does_not_hold', 'owner_only', 'another_module', 'not_taken',
] as const;

/** One step on the showcase: what it says when done, and a refusal in the person's words. */
export function useDeal<V, R>(run: (v: V) => Promise<R>, done: (r: R) => string, then?: (r: R) => void) {
  const { t } = useTranslation();
  const client = useQueryClient();
  const workspaceId = useSession().data?.current_workspace;
  return useMutation({
    mutationFn: run,
    onSuccess: (r) => { toast.success(done(r)); then?.(r); },
    onError: (e) => {
      const reason = isApiError(e) ? (e.details as { reason?: string })?.reason : undefined;
      const known = REFUSALS.find((x) => x === reason);
      toast.error(known ? t(`showcase.refused.${known}`) : errorMessage(t, e));
    },
    // A refusal too says that something moved on since it was read.
    onSettled: () => Promise.all([
      client.invalidateQueries({ queryKey: ['showcase'] }),
      client.invalidateQueries({ queryKey: modulesKey(workspaceId) }),
      client.invalidateQueries({ queryKey: flowKey(workspaceId) }),
    ]),
  });
}

export function PriceBadge({ pricing }: { pricing: Pricing }) {
  const { t } = useTranslation();
  if (pricing.kind === 'free') return <Badge tone="success">{t('showcase.free')}</Badge>;
  if (pricing.kind === 'quote') return <Badge tone="info">{t('showcase.byQuote')}</Badge>;
  return <Badge tone="info">{formatMoney(pricing.price_minor, 'TRY')}</Badge>;
}

/** An agreed price in the reader's money, or that it is free. */
export function usePrice(): (minor: number, currency: string) => string {
  const { t } = useTranslation();
  return (minor, currency) => (minor === 0 ? t('showcase.free') : formatMoney(minor, currency));
}

/** What a module takes and gives, in the flow's own words. */
export function Kinds({ consumes, produces }: { consumes: string[]; produces: string[] }) {
  const { t } = useTranslation();
  const words = useKindWords();
  const sides = ([[t('showcase.takes'), consumes, ArrowDownToLine], [t('showcase.gives'), produces, ArrowUpFromLine]] as const).filter(([, list]) => list.length > 0);
  if (sides.length === 0) return null;
  return (
    <dl className="grid gap-4 sm:grid-cols-2">
      {sides.map(([label, list, Icon]) => (
        <div key={label}>
          <dt className="mb-1.5 flex items-center gap-1.5 text-sm font-medium"><Icon className="h-4 w-4 text-muted-foreground" aria-hidden="true" />{label}</dt>
          <dd className="flex flex-wrap gap-1.5">{list.map((k) => <span key={k} className="rounded bg-surface-muted px-2 py-0.5 text-xs">{words.name(k)}</span>)}</dd>
        </div>
      ))}
    </dl>
  );
}

/** A tool's own name says something to an agent, nothing to the person reading the page. */
const TOOL = /\b[a-z0-9]+(?:[_.][a-z0-9]+)+\b/;
export const capital = (s: string) => s.slice(0, 1).toLocaleUpperCase('en') + s.slice(1);

/** What a step is, and how it is done: a step is written as "name: how", or as sentences. */
export function stepWords(step: string): { name: string; how: string } {
  const cut = /[:;.](?=\s)/.exec(step);
  const whole = !cut || cut.index > 80;
  const name = whole ? step : step.slice(0, cut.index);
  const how = (whole ? '' : step.slice(cut.index + 1)).split(/(?<=[.;])\s+/).map((s) => s.trim()).filter((s) => s && !TOOL.test(s)).join(' ');
  return { name: name.replace(/\.$/, '').trim(), how: capital(how.replace(/;$/, '.')) };
}

/** How many steps are read before the rest is asked for. */
const FIRST = 6;

/** The steps of a module's work: each by its name, and how it is done when it is opened. */
export function Steps({ steps }: { steps: string[] }) {
  const { t } = useTranslation();
  const [all, setAll] = useState(false);
  const row = 'flex min-w-0 items-center gap-3 px-4 py-2.5 text-sm';
  const number = (i: number) => <span aria-hidden="true" className="flex h-6 w-6 shrink-0 items-center justify-center rounded-full bg-surface-muted text-xs font-medium tabular-nums text-muted-foreground">{i + 1}</span>;
  return (
    <div className="overflow-hidden rounded-xl border border-border bg-surface">
      <ol className="divide-y divide-border">
        {(all ? steps : steps.slice(0, FIRST)).map((s, i) => {
          const { name, how } = stepWords(s);
          return (
            <li key={i}>
              {how ? (
                <details className="group">
                  <summary className={cn(row, 'cursor-pointer list-none hover:bg-surface-muted/60 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-ring [&::-webkit-details-marker]:hidden')}>
                    {number(i)}<span className="min-w-0 flex-1 break-words font-medium">{name}</span>
                    <ChevronDown aria-hidden="true" className="h-4 w-4 shrink-0 text-muted-foreground transition-transform group-open:rotate-180" />
                  </summary>
                  <p className="break-words pb-3 pe-4 ps-[3.25rem] text-sm leading-6 text-muted-foreground [overflow-wrap:anywhere]">{how}</p>
                </details>
              ) : <div className={row}>{number(i)}<span className="min-w-0 break-words font-medium">{name}</span></div>}
            </li>
          );
        })}
      </ol>
      {steps.length > FIRST && !all && <button type="button" onClick={() => setAll(true)} className="flex min-h-11 w-full items-center justify-center border-t border-border text-caption font-medium text-muted-foreground hover:bg-surface-muted/60 hover:text-foreground focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-ring">{t('showcase.allSteps', { count: steps.length })}</button>}
    </div>
  );
}
