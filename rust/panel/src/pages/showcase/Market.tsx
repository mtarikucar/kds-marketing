import { forwardRef, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { Link, useNavigate } from 'react-router-dom';
import { ArrowRight, Check, Layers, Plus, RefreshCw, Search, Sparkles, Store, type LucideIcon } from 'lucide-react';
import { installModule, type ModulesOut } from '@/api/modules';
import type { Pricing, Showcase, ShowcaseCard } from '@/api/showcase';
import { useSession } from '@/auth/useSession';
import { ErrorCallout } from '@/components/ErrorCallout';
import { QueryState } from '@/components/QueryState';
import { Badge, Button, EmptyState, Input, cn, filterChip } from '@/components/ui';
import { MODULE_ICONS } from '@/layout/place';
import { useKindWords } from '@/lib/flow';
import { modulePath, moduleSettingsPath, moduleVisibleTo, useModules } from '@/lib/modules';
import { useAddAgency } from '@/pages/guide/AgencySetup';
import { useGuideWords } from '@/pages/guide/words';
import { useCanDeal, useDeal, usePrice, useShowcase } from './shared';

/** A module to add, whoever made it: Jeeta or another business. */
interface Item {
  id: string;
  name: string;
  /** Null for Jeeta's own. */
  seller: string | null;
  text: string;
  takes: string[];
  gives: string[];
  pricing: Pricing;
  /** It runs in this workspace. */
  here: boolean;
  Icon: LucideIcon;
  /** The page of one of Jeeta's modules; an offer opens beside the list instead. */
  to?: string;
  offer?: ShowcaseCard;
}

/** Every business has knowledge: taking it says nothing about where a module fits. */
const everywhere = (kind: string) => kind === 'knowledge';

/** The kinds the installed modules put out. */
export function flowing(modules: ModulesOut | undefined): Set<string> {
  return new Set((modules?.modules ?? []).filter((m) => m.installed).flatMap((m) => m.blueprint.produces ?? []).filter((k) => !everywhere(k)));
}
/** Whether a module could go on from something this flow already makes. */
const fits = (item: Item, flows: Set<string>) => !item.here && item.takes.some((k) => flows.has(k));

function useItems(cards: ShowcaseCard[], registry: ModulesOut | undefined): Item[] {
  const me = useSession().data;
  const jeeta = (registry?.modules ?? [])
    .filter((m) => m.blueprint.builtin && !m.required && moduleVisibleTo(m, me))
    .map((m): Item => ({
      id: m.blueprint.id, name: m.blueprint.name, seller: null, text: m.blueprint.description, takes: m.blueprint.consumes ?? [], gives: m.blueprint.produces ?? [],
      pricing: { kind: 'free' }, here: m.installed, Icon: MODULE_ICONS[m.blueprint.id] ?? Layers, to: m.installed ? modulePath(m) : moduleSettingsPath(m.blueprint.id),
    }));
  const offers = cards.map((o): Item => ({
    id: o.offer_id, name: o.title, seller: o.seller, text: o.summary, takes: o.consumes ?? [], gives: o.produces ?? [], pricing: o.pricing,
    // It may have been taken out of the flow since.
    here: !!o.taken?.runs && registry?.modules.find((m) => m.blueprint.id === o.taken?.module_id)?.installed !== false,
    Icon: Store, offer: o,
  }));
  return [...offers, ...jeeta];
}

function Status({ item }: { item: Item }) {
  const { t } = useTranslation();
  const canDeal = useCanDeal();
  const add = useDeal(() => installModule(item.id), () => t('showcase.added'));
  const { offer } = item;
  if (offer?.taken?.waits) return <Badge tone="warning">{t('showcase.waitsOwner')}</Badge>;
  if (item.here && offer?.taken?.newer) return <Badge tone="warning"><RefreshCw className="h-3 w-3" aria-hidden="true" />{t('showcase.newer')}</Badge>;
  if (item.here) return <span className="inline-flex h-8 items-center gap-1 text-caption font-medium text-muted-foreground"><Check className="h-4 w-4" aria-hidden="true" />{t('showcase.inFlow')}</span>;
  if (offer?.quote && offer.quote.state !== 'open') return <Badge tone="warning">{t(`showcase.quoteState.${offer.quote.state}`)}</Badge>;
  // What an offer costs, does and may touch is read before it is taken.
  if (offer) return <span aria-hidden="true" className="inline-flex h-8 items-center gap-1 text-caption font-medium text-primary">{t('showcase.look')}<ArrowRight className="h-4 w-4" /></span>;
  if (!canDeal) return null;
  return <Button size="sm" className="relative" aria-label={`${t('showcase.add')}: ${item.name}`} loading={add.isPending} onClick={() => add.mutate(undefined)}><Plus className="h-4 w-4" aria-hidden="true" />{t('showcase.add')}</Button>;
}

/** How many kinds the card leaves out, and which. */
function More({ of, first }: { of: string[]; first: number }) {
  const words = useKindWords();
  const rest = of.slice(first);
  if (rest.length === 0) return null;
  return <span title={rest.map(words.name).join(', ')} className="text-muted-foreground">+{rest.length}</span>;
}

function MarketCard({ item, flows, onOpen }: { item: Item; flows: Set<string>; onOpen: () => void }) {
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
          {item.to ? <Link to={item.to} className={name}>{item.name}</Link> : <button type="button" onClick={onOpen} className={name}>{item.name}</button>}
          <p className="truncate text-caption text-muted-foreground">{item.seller ?? 'Jeeta'}</p>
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

const FILTERS = ['all', 'fits', 'jeeta', 'businesses', 'free'] as const;
type Filter = (typeof FILTERS)[number];

/** Every module that can be added, Jeeta's own beside what businesses offer. */
export function Market({ data, onOpen }: { data: Showcase; onOpen: (offer: string) => void }) {
  const { t, i18n } = useTranslation();
  const modules = useModules();
  const items = useItems(data.offers, modules.data);
  const flows = flowing(modules.data);
  const [filter, setFilter] = useState<Filter>('all');
  const [search, setSearch] = useState('');
  // The whole social media work in one choice, also for whoever started with another module.
  const agency = useAddAgency(modules.data?.modules ?? []);
  const canDeal = useCanDeal();
  const copy = useGuideWords();
  const fold = (text: string) => text.toLocaleLowerCase(i18n.language);
  const passes: Record<Filter, (item: Item) => boolean> = {
    all: () => true, fits: (m) => fits(m, flows), jeeta: (m) => !m.offer, businesses: (m) => !!m.offer, free: (m) => m.pricing.kind === 'free',
  };
  // First what goes on from this flow, last what is in it already.
  const rank = (m: Item) => (m.here ? 2 : fits(m, flows) ? 0 : 1);
  const shown = items
    .filter((m) => passes[filter](m) && fold(`${m.name} ${m.text} ${m.seller ?? 'Jeeta'}`).includes(fold(search.trim())))
    .sort((a, b) => rank(a) - rank(b));
  return (
    <div className="flex min-w-0 flex-col gap-4">
      <div className="flex min-w-0 flex-wrap items-center gap-3">
        <div className="relative w-full sm:w-72">
          <Search className="pointer-events-none absolute start-3 top-1/2 h-4 w-4 -translate-y-1/2 text-muted-foreground" aria-hidden="true" />
          <Input type="search" aria-label={t('showcase.search')} placeholder={t('showcase.search')} value={search} onChange={(e) => setSearch(e.target.value)} className="ps-9" />
        </div>
        <div role="group" aria-label={t('showcase.filters')} className="flex min-w-0 gap-1.5 overflow-x-auto">
          {FILTERS.map((f) => <button key={f} type="button" aria-pressed={filter === f} onClick={() => setFilter(f)} className={cn(filterChip(filter === f), 'shrink-0')}>{t(`showcase.filter.${f}`)}</button>)}
        </div>
        {agency.offered && canDeal && <Button variant="secondary" size="sm" className="sm:ms-auto" loading={agency.add.isPending} onClick={() => agency.add.mutate()}><Sparkles className="h-4 w-4" aria-hidden="true" />{copy.start.agency}</Button>}
      </div>
      <ErrorCallout error={agency.add.error} />
      {/* What businesses offer stays when Jeeta's own list cannot be read. */}
      <QueryState query={{ ...modules, data: modules.data ?? (items.length > 0 || undefined) }} keepOnError>
        {shown.length === 0
          ? <EmptyState icon={<Store className="h-8 w-8" />} title={t(filter === 'businesses' && data.offers.length === 0 ? 'showcase.emptyMarket' : 'showcase.nothingFound')} />
          : <ul className="grid gap-3 sm:grid-cols-2 xl:grid-cols-3">{shown.map((m) => <MarketCard key={m.offer ? `offer:${m.id}` : m.id} item={m} flows={flows} onOpen={() => onOpen(m.id)} />)}</ul>}
      </QueryState>
    </div>
  );
}

/** The modules that go on from what a young flow makes, on its map; nothing while none does. */
export const Fitting = forwardRef<HTMLElement, { className?: string }>(function Fitting({ className }, ref) {
  const { t } = useTranslation();
  const navigate = useNavigate();
  const modules = useModules().data;
  const flows = flowing(modules);
  const share = (m: Item) => { const takes = m.takes.filter((k) => !everywhere(k)); return takes.filter((k) => flows.has(k)).length / takes.length; };
  const list = useItems(useShowcase().data?.offers ?? [], modules).filter((m) => fits(m, flows)).sort((a, b) => share(b) - share(a)).slice(0, 3);
  if (list.length === 0) return null;
  return (
    <section ref={ref} aria-label={t('showcase.fitting')} className={className}>
      <div className="mb-2 flex items-center justify-between gap-2">
        <h2 className="text-sm font-medium">{t('showcase.fitting')}</h2>
        <Link to="/showcase" className="inline-flex items-center gap-1 text-caption font-medium text-primary hover:underline"><Store className="h-3.5 w-3.5" aria-hidden="true" />{t('showcase.title')}</Link>
      </div>
      <ul className="flex gap-3 overflow-x-auto lg:grid lg:grid-cols-3 [&>li]:max-lg:w-72 [&>li]:max-lg:shrink-0">{list.map((m) => <MarketCard key={m.offer ? `offer:${m.id}` : m.id} item={m} flows={flows} onOpen={() => navigate(`/showcase?offer=${encodeURIComponent(m.id)}`)} />)}</ul>
    </section>
  );
});
