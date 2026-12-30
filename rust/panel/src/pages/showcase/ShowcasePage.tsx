import { useTranslation } from 'react-i18next';
import { Navigate, useNavigate, useSearchParams } from 'react-router-dom';
import { QueryState } from '@/components/QueryState';
import { PageHeader, lineTab } from '@/components/ui';
import { TourHere, pageShown } from '@/tour/TourProvider';
import { Market } from './Market';
import { Mine } from './Mine';
import { Orders } from './Orders';
import { Quotes } from './Quotes';
import { Reviews } from './Reviews';
import { itemPage } from './items';
import { useShowcase, waitsHere } from './shared';

const TABS = ['market', 'own', 'quotes', 'orders', 'reviews'] as const;
type Tab = (typeof TABS)[number];

/**
 * Every module there is to add, Jeeta's own beside what businesses offer (`jt_app::usecases::
 * showcase`), and the ones this workspace made. Quotes, orders and reviews join once there are any.
 */
export function ShowcasePage() {
  const { t } = useTranslation();
  const [params, setParams] = useSearchParams();
  const navigate = useNavigate();
  const showcase = useShowcase();
  const data = showcase.data;
  const asked = params.get('tab');
  const used: Record<Tab, boolean> = { market: true, own: true, quotes: !!data?.quotes.length || asked === 'quotes', orders: !!data?.orders.length || asked === 'orders', reviews: !!data?.reviewer };
  const tabs = TABS.filter((x) => used[x]);
  const tab: Tab = tabs.find((x) => x === asked) ?? 'market';
  const go = (next: Record<string, string>) => setParams(next);
  const drop = (key: string) => setParams((p) => { const n = new URLSearchParams(p); n.delete(key); return n; }, { replace: true });
  const waiting = (data?.quotes ?? []).filter(waitsHere).length;
  // Links from before a module had a page of its own.
  const offer = params.get('offer');
  if (offer) return <Navigate to={itemPage(offer)} replace />;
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
            ? <Market data={data} show={params.get('show')} onShow={(show) => go(show ? { tab, show } : { tab })} onBuild={() => go({ tab: 'own' })} />
            : tab === 'own' ? <Mine data={data} module={params.get('module')} onModuleDone={() => drop('module')} build={params.get('build')} onBuildDone={() => drop('build')} onQuotes={() => go({ tab: 'quotes' })} />
            : tab === 'quotes' ? <Quotes quotes={data.quotes} onOffer={(id) => navigate(itemPage(id))} />
            : tab === 'orders' ? <Orders orders={data.orders} />
            : <Reviews />)}
        </QueryState>
      </div>
    </div>
  );
}
