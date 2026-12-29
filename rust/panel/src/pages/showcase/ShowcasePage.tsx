import { useTranslation } from 'react-i18next';
import { useSearchParams } from 'react-router-dom';
import { Check, RefreshCw, Store } from 'lucide-react';
import type { ShowcaseCard } from '@/api/showcase';
import { QueryState } from '@/components/QueryState';
import { Badge, EmptyState, PageHeader, lineTab } from '@/components/ui';
import { TourHere, pageShown } from '@/tour/TourProvider';
import { OfferSheet } from './OfferSheet';
import { Orders } from './Orders';
import { OwnOffers } from './OwnOffers';
import { Quotes } from './Quotes';
import { Reviews } from './Reviews';
import { PriceBadge, useShowcase } from './shared';

function OfferCard({ offer, onOpen }: { offer: ShowcaseCard; onOpen: () => void }) {
  const { t } = useTranslation();
  return (
    <li>
      <button
        type="button" onClick={onOpen}
        className="flex h-full w-full flex-col gap-2 rounded-lg border border-border bg-surface p-4 text-left transition hover:border-border-strong hover:shadow-sm focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
      >
        <span className="break-words font-medium leading-5">{offer.title}</span>
        <span className="text-caption text-muted-foreground">{offer.seller}</span>
        <span className="line-clamp-3 text-sm text-muted-foreground">{offer.summary}</span>
        <span className="mt-auto flex flex-wrap gap-1.5 pt-1">
          <PriceBadge pricing={offer.pricing} />
          {offer.taken && (offer.taken.newer
            ? <Badge tone="warning"><RefreshCw className="h-3 w-3" aria-hidden="true" />{t('showcase.newer')}</Badge>
            : <Badge><Check className="h-3 w-3" aria-hidden="true" />{t('showcase.here')}</Badge>)}
          {offer.quote && offer.quote.state !== 'open' && !offer.taken && <Badge tone="warning">{t(`showcase.quoteState.${offer.quote.state}`)}</Badge>}
        </span>
      </button>
    </li>
  );
}

const TABS = ['market', 'own', 'quotes', 'orders', 'reviews'] as const;
type Tab = (typeof TABS)[number];

/**
 * Modules businesses offer one another (`jt_app::usecases::showcase`): the ones to take, the ones
 * this workspace offers, the prices asked on either side and, for the reviewer, what waits.
 */
export function ShowcasePage() {
  const { t } = useTranslation();
  const [params, setParams] = useSearchParams();
  const showcase = useShowcase();
  const data = showcase.data;
  const tabs = TABS.filter((x) => (x === 'reviews' ? data?.reviewer : x === 'orders' ? data?.prices_open || !!data?.orders.length : true));
  const tab: Tab = tabs.find((x) => x === params.get('tab')) ?? 'market';
  const go = (next: Record<string, string>) => setParams(next);
  const drop = (key: string) => setParams((p) => { const n = new URLSearchParams(p); n.delete(key); return n; }, { replace: true });
  // What waits for this side's next step.
  const waiting = (data?.quotes ?? []).filter((q) => (q.selling ? q.state === 'asked' || q.state === 'accepted' : q.state === 'answered')).length;
  return (
    <div className="flex min-w-0 flex-col gap-6">
      <TourHere tour="showcase" {...pageShown(showcase)} />
      <PageHeader title={t('showcase.title')} />
      <div data-tour="showcase-tabs" role="group" aria-label={t('showcase.tabs')} className="flex gap-5 overflow-x-auto border-b border-border">
        {tabs.map((x) => (
          <button key={x} type="button" aria-pressed={tab === x} onClick={() => go({ tab: x })} className={lineTab(tab === x)}>
            {t(`showcase.${x}`)}{x === 'quotes' && waiting > 0 && <span className="text-xs font-medium tabular-nums text-warning">{waiting}</span>}
          </button>
        ))}
      </div>
      <div data-tour="showcase-list" className="min-w-0">
        <QueryState query={showcase} keepOnError>
          {data && (tab === 'market'
            ? (data.offers.length === 0
              ? <EmptyState icon={<Store className="h-8 w-8" />} title={t('showcase.emptyMarket')} />
              : <ul className="grid gap-3 sm:grid-cols-2 xl:grid-cols-3">{data.offers.map((o) => <OfferCard key={o.offer_id} offer={o} onOpen={() => go({ tab, offer: o.offer_id })} />)}</ul>)
            : tab === 'own' ? <OwnOffers data={data} module={params.get('module')} onModuleDone={() => drop('module')} />
            : tab === 'quotes' ? <Quotes quotes={data.quotes} onOffer={(id) => go({ tab: 'market', offer: id })} />
            : tab === 'orders' ? <Orders orders={data.orders} />
            : <Reviews />)}
        </QueryState>
      </div>
      <OfferSheet id={params.get('offer')} onClose={() => drop('offer')} />
    </div>
  );
}
