import { useState } from 'react';
import { useTranslation } from 'react-i18next';
import { Link } from 'react-router-dom';
import { ArrowLeft, ArrowRight, Hammer, Search, Sparkles, Store } from 'lucide-react';
import type { Showcase } from '@/api/showcase';
import { ErrorCallout } from '@/components/ErrorCallout';
import { QueryState } from '@/components/QueryState';
import { Button, EmptyState, Input, cn, filterChip } from '@/components/ui';
import { useKindWords } from '@/lib/flow';
import { useModules } from '@/lib/modules';
import { useAddAgency } from '@/pages/guide/AgencySetup';
import { useGuideWords } from '@/pages/guide/words';
import { Front, Size, shelvesOf } from './Front';
import { Maker, Status, byUse, fits, flowing, isNew, itemPage, useItems, type Item } from './items';
import { useCanDeal, useNumbers, usePrice } from './shared';
import { plain } from '@/lib/search';

/** How many kinds the card leaves out, and which. */
function More({ of, first }: { of: string[]; first: number }) {
  const words = useKindWords();
  const rest = of.slice(first);
  if (rest.length === 0) return null;
  return <span title={rest.map(words.name).join(', ')} className="text-muted-foreground">+{rest.length}</span>;
}

function MarketCard({ item, flows }: { item: Item; flows: Set<string> }) {
  const { t } = useTranslation();
  const words = useKindWords();
  const price = usePrice();
  const { Icon, pricing } = item;
  const takes = [...item.takes].sort((a, b) => Number(flows.has(b)) - Number(flows.has(a)));
  // The name opens the module from anywhere on the card.
  const name = 'line-clamp-2 break-words text-start font-medium leading-5 after:absolute after:inset-0 after:rounded-lg focus-visible:outline-none focus-visible:after:ring-2 focus-visible:after:ring-ring';
  return (
    <li className="relative flex min-w-0 flex-col gap-3 rounded-lg border border-border bg-surface p-4 transition hover:border-border-strong hover:shadow-sm">
      <div className="flex items-start gap-3">
        <span className="flex h-10 w-10 shrink-0 items-center justify-center rounded-md bg-primary/10 text-primary"><Icon className="h-5 w-5" aria-hidden="true" /></span>
        <div className="min-w-0 flex-1">
          <Link to={itemPage(item.id)} className={name}>{item.name}</Link>
          <Maker item={item} />
        </div>
        <span className="shrink-0 text-caption font-medium">{pricing.kind === 'quote' ? t('showcase.byQuote') : price(pricing.kind === 'price' ? pricing.price_minor : 0, 'TRY')}</span>
      </div>
      <p className="line-clamp-2 text-sm text-muted-foreground">{item.text}</p>
      <div className="mt-auto flex min-h-8 flex-wrap items-center justify-between gap-2">
        <p className="flex min-w-0 flex-wrap items-center gap-1 text-xs">
          {takes.length > 0 && <span className="sr-only">{t('showcase.takes')}</span>}
          {takes.slice(0, 2).map((k) => <span key={k} className={cn('rounded px-1.5 py-0.5', !item.here && flows.has(k) ? 'bg-primary/10 font-medium text-primary' : 'bg-surface-muted')}>{words.name(k)}</span>)}
          <More of={takes} first={2} />
          {item.gives.length > 0 && <><ArrowRight className="h-3.5 w-3.5 text-muted-foreground" aria-hidden="true" /><span className="sr-only">{t('showcase.gives')}</span></>}
          {item.gives.slice(0, 1).map((k) => <span key={k} className="rounded bg-surface-muted px-1.5 py-0.5">{words.name(k)}</span>)}
          <More of={item.gives} first={1} />
        </p>
        <Status item={item} />
      </div>
    </li>
  );
}

const FILTERS = ['all', 'fits', 'new', 'used', 'jeeta', 'businesses', 'free'] as const;
type Filter = (typeof FILTERS)[number];

/**
 * The store: its front, or once something is searched or `show` names a part of it, every module
 * that can be added, Jeeta's own beside what businesses offer.
 */
export function Market({ data, show, onShow, onBuild }: { data: Showcase; show: string | null; onShow: (show: string | null) => void; onBuild: () => void }) {
  const { t } = useTranslation();
  const modules = useModules();
  const items = useItems(data, modules.data);
  const flows = flowing(modules.data);
  const numbers = useNumbers();
  const wanted = numbers.data?.wanted ?? [];
  const [search, setSearch] = useState('');
  // The whole social media work in one choice, also for whoever started with another module.
  const agency = useAddAgency(modules.data?.modules ?? []);
  const canDeal = useCanDeal();
  const copy = useGuideWords();
  const shelves = shelvesOf(items, flows);
  const hasFront = [shelves.fits, shelves.used, shelves.fresh, wanted].some((s) => s.length > 0);
  const asked = FILTERS.find((f) => f === show);
  const start = !asked && !search.trim();
  const front = hasFront && start;
  const filter = asked ?? 'all';
  const passes: Record<Filter, (item: Item) => boolean> = {
    all: () => true, fits: (m) => fits(m, flows), new: isNew, used: (m) => !!m.businesses, jeeta: (m) => m.seller === null, businesses: (m) => m.seller !== null, free: (m) => m.pricing.kind === 'free',
  };
  // First what goes on from this flow, last what is in it already.
  const rank = (m: Item) => (m.here ? 2 : fits(m, flows) ? 0 : 1);
  // What is counted is not known before the numbers are: neither the front nor what is asked of them.
  const counting = !hasFront ? start : filter === 'used' || filter === 'new';
  const shown = items
    .filter((m) => passes[filter](m) && plain(`${m.name} ${m.text} ${m.seller ?? 'Jeeta'}`).includes(plain(search.trim())))
    .sort((a, b) => (filter === 'used' ? 0 : rank(a) - rank(b)) || byUse(a, b));
  return (
    <div className="flex min-w-0 flex-col gap-6">
      <div className="flex min-w-0 flex-wrap items-center gap-x-6 gap-y-3">
        <div className="flex w-full min-w-0 items-center gap-1 sm:w-96">
          {hasFront && !front && <Button variant="ghost" size="sm" aria-label={t('showcase.toFront')} onClick={() => { setSearch(''); onShow(null); }}><ArrowLeft className="h-4 w-4" aria-hidden="true" /></Button>}
          <div className="relative min-w-0 flex-1">
            <Search className="pointer-events-none absolute start-3 top-1/2 h-4 w-4 -translate-y-1/2 text-muted-foreground" aria-hidden="true" />
            <Input type="search" aria-label={t('showcase.search')} placeholder={t('showcase.searchHint')} value={search} onChange={(e) => setSearch(e.target.value)} className="ps-9" />
          </div>
        </div>
        {front ? <><Size items={items} /><Button variant="ghost" size="sm" onClick={() => onShow('all')}>{t('showcase.allModules')}</Button></> : (
          <div role="group" aria-label={t('showcase.filters')} className="flex min-w-0 gap-1.5 strip">
            {FILTERS.map((f) => <button key={f} type="button" aria-pressed={filter === f} onClick={() => onShow(f)} className={cn(filterChip(filter === f), 'shrink-0')}>{t(`showcase.filter.${f}`)}</button>)}
          </div>
        )}
        {canDeal && start && (
          <div className="flex flex-wrap gap-2 sm:ms-auto">
            {agency.offered && <Button variant="outline" loading={agency.add.isPending} onClick={() => agency.add.mutate()}><Sparkles className="h-4 w-4" aria-hidden="true" />{copy.start.agency}</Button>}
            <Button variant="outline" onClick={onBuild}><Hammer className="h-4 w-4" aria-hidden="true" />{t('showcase.build')}</Button>
          </div>
        )}
      </div>
      <ErrorCallout error={agency.add.error} />
      {/* What businesses offer stays when Jeeta's own list cannot be read. */}
      <QueryState query={{ ...modules, data: modules.data ?? (items.length > 0 || undefined) }} keepOnError>
        {front ? <Front shelves={shelves} wanted={wanted} onShow={onShow} />
          : counting && numbers.isPending ? <QueryState query={numbers}>{null}</QueryState>
          : counting && !start && numbers.isError ? <ErrorCallout error={numbers.error} />
          : shown.length === 0
            ? <EmptyState icon={<Store className="h-8 w-8" />} title={t(filter === 'businesses' && data.offers.length === 0 ? 'showcase.emptyMarket' : 'showcase.nothingFound')} />
            : <ul className="grid gap-3 sm:grid-cols-2 xl:grid-cols-3">{shown.map((m) => <MarketCard key={m.seller === null ? m.id : `offer:${m.id}`} item={m} flows={flows} />)}</ul>}
      </QueryState>
    </div>
  );
}
