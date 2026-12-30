import { ArrowRight, Check, Layers, Plus, RefreshCw, Store, type LucideIcon } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { installModule, type ModulesOut } from '@/api/modules';
import type { Pricing, Showcase, ShowcaseCard } from '@/api/showcase';
import { useSession } from '@/auth/useSession';
import { Badge, Button, cn } from '@/components/ui';
import { MODULE_ICONS } from '@/layout/place';
import { modulePath, moduleVisibleTo, useModules } from '@/lib/modules';
import { currentMembership } from '@/lib/roles';
import { useCanDeal, useDeal, useNumbers, useShowcase } from './shared';

/** A module to add, whoever made it: Jeeta or another business. */
export interface Item {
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
  /** Where it works, for one of Jeeta's that runs here. */
  opens?: string;
  offer?: ShowcaseCard;
  /** This workspace offers it: the module it is here. */
  mine?: string;
  /** In how many businesses it is, once counted. */
  businesses?: number;
  /** How many of them took it this week. */
  lately?: number;
  /** When a business's module came to the showcase. */
  since?: string;
  /** The workspace's own, taken out of its flow: it stands on no page of the showcase. */
  own?: boolean;
}

/** Every business has knowledge: taking it says nothing about where a module fits. */
const everywhere = (kind: string) => kind === 'knowledge';

/** What a module gives that another takes, so the other can go on from it. */
export const between = (from: Item, to: Item) => from.gives.find((k) => !everywhere(k) && to.takes.includes(k));

/** The page of a module on the showcase, whoever made it. */
export const itemPage = (id: string) => `/showcase/${encodeURIComponent(id)}`;

/** The kinds the installed modules put out. */
export function flowing(modules: ModulesOut | undefined): Set<string> {
  return new Set((modules?.modules ?? []).filter((m) => m.installed).flatMap((m) => m.blueprint.produces ?? []).filter((k) => !everywhere(k)));
}
/** Whether a module could go on from something this flow already makes. */
export const fits = (item: Item, flows: Set<string>) => !item.here && !item.mine && item.takes.some((k) => flows.has(k));

export function useItems({ offers: cards = [], own = [] }: Partial<Pick<Showcase, 'offers' | 'own'>>, registry: ModulesOut | undefined, on = true): Item[] {
  const counted = useNumbers(on).data?.modules ?? [];
  const me = useSession().data;
  const seller = currentMembership(me)?.workspace_name ?? '';
  const jeeta = (registry?.modules ?? [])
    .filter((m) => m.blueprint.builtin && !m.required && moduleVisibleTo(m, me))
    .map((m): Item => ({
      id: m.blueprint.id, name: m.blueprint.name, seller: null, text: m.blueprint.description, takes: m.blueprint.consumes ?? [], gives: m.blueprint.produces ?? [],
      pricing: { kind: 'free' }, here: m.installed, Icon: MODULE_ICONS[m.blueprint.id] ?? Layers, opens: m.installed ? modulePath(m) : undefined,
    }));
  const offers = cards.map((o): Item => ({
    id: o.offer_id, name: o.title, seller: o.seller, text: o.summary, takes: o.consumes ?? [], gives: o.produces ?? [], pricing: o.pricing,
    // It may have been taken out of the flow since.
    here: !!o.taken?.runs && registry?.modules.find((m) => m.blueprint.id === o.taken?.module_id)?.installed !== false,
    Icon: Store, offer: o,
  }));
  // What this workspace offers stands there as the others see it.
  const mine = own.filter((o) => !o.withdrawn && o.listed_version).map((o): Item => {
    const here = registry?.modules.find((m) => m.blueprint.id === o.module_id);
    return { id: o.offer_id, name: o.title, seller, text: o.summary, takes: here?.blueprint.consumes ?? [], gives: here?.blueprint.produces ?? [], pricing: o.pricing, here: !!here?.installed, Icon: Store, mine: o.module_id };
  });
  return [...offers, ...mine, ...jeeta].map((m) => {
    const n = counted.find((c) => (m.seller !== null ? c.offer_id : c.module_id) === m.id);
    return n ? { ...m, businesses: n.businesses, lately: n.lately ?? undefined, since: n.since ?? undefined } : m;
  });
}

export function Status({ item }: { item: Item }) {
  const { t } = useTranslation();
  const canDeal = useCanDeal();
  const add = useDeal(() => installModule(item.id), () => t('showcase.added'));
  const { offer } = item;
  if (item.mine) return <Badge>{t('showcase.yours')}</Badge>;
  if (offer?.taken?.waits) return <Badge tone="warning">{t('showcase.waitsOwner')}</Badge>;
  if (item.here && offer?.taken?.newer) return <Badge tone="warning"><RefreshCw className="h-3 w-3" aria-hidden="true" />{t('showcase.newer')}</Badge>;
  if (item.here) return <span title={t('showcase.inFlow')} className="inline-flex h-8 items-center gap-1 text-caption font-medium text-muted-foreground"><Check className="h-4 w-4" aria-hidden="true" /><span className="sr-only">{t('showcase.inFlow')}</span></span>;
  if (offer?.quote && offer.quote.state !== 'open') return <Badge tone="warning">{t(`showcase.quoteState.${offer.quote.state}`)}</Badge>;
  // What an offer costs, does and may touch is read before it is taken.
  if (offer) return <span aria-hidden="true" className="inline-flex h-8 items-center gap-1 text-caption font-medium text-primary">{t('showcase.look')}<ArrowRight className="h-4 w-4" /></span>;
  if (!canDeal) return null;
  return <Button size="sm" className="relative" aria-label={`${t('showcase.add')}: ${item.name}`} loading={add.isPending} onClick={() => add.mutate(undefined)}><Plus className="h-4 w-4" aria-hidden="true" />{t('showcase.add')}</Button>;
}

/** Who made it, and in how many businesses it is. */
export function Maker({ item, note }: { item: Item; note?: string }) {
  const { t } = useTranslation();
  const by = item.seller ?? 'Jeeta';
  const beside = note ?? (item.businesses ? t('showcase.inBusinesses', { count: item.businesses }) : undefined);
  return (
    <p className="flex min-w-0 items-center gap-1.5 text-caption text-muted-foreground">
      <span aria-hidden="true" className={cn('flex h-4 w-4 shrink-0 items-center justify-center rounded-full text-[9px] font-semibold', item.seller ? 'bg-border text-foreground' : 'bg-primary text-primary-foreground')}>{by.slice(0, 1)}</span>
      <span className="truncate">{by}</span>
      {beside && <><span aria-hidden="true">·</span><span className="shrink-0">{beside}</span></>}
    </p>
  );
}

const WEEK = 7 * 24 * 3_600_000;
export const isNew = (m: Item) => !!m.since && Date.now() - Date.parse(m.since) < WEEK;
export const byUse = (a: Item, b: Item) => (b.businesses ?? 0) - (a.businesses ?? 0);

/** Every module that runs here, the workspace's own too: where another would stand among them. */
export const running = (registry: ModulesOut | undefined): Item[] => (registry?.modules ?? []).filter((m) => m.installed).map(({ blueprint: b }) => ({
  id: b.id, name: b.name, seller: null, text: b.description, takes: b.consumes ?? [], gives: b.produces ?? [], pricing: { kind: 'free' }, here: true, Icon: MODULE_ICONS[b.id] ?? Layers,
}));

/** What can go on from one end of a module, or feed it: what most businesses use first, then what needs little else beside that end. */
export function fittingAt(items: Item[], side: 'in' | 'out', kinds: string[]): Item[] {
  const share = (own: string[]) => own.filter((k) => kinds.includes(k)).length / Math.max(1, own.length);
  return items.map((m) => ({ m, share: share(side === 'out' ? m.takes : m.gives) })).filter((x) => x.share > 0)
    .sort((a, b) => byUse(a.m, b.m) || b.share - a.share).map(({ m }) => m);
}

/** What can still be added: Jeeta's modules, what businesses offer, and the workspace's own that were taken out of the flow. */
export function useAddable(on = true): { items: Item[]; loading: boolean; error: unknown } {
  const showcase = useShowcase({ on, watch: false });
  const modules = useModules();
  const numbers = useNumbers(on);
  const items = useItems(showcase.data ?? {}, modules.data, on);
  const taken = new Set((showcase.data?.offers ?? []).map((o) => o.taken?.module_id));
  const own = (modules.data?.modules ?? []).filter((m) => !m.blueprint.builtin && !m.installed && !taken.has(m.blueprint.id)).map(({ blueprint: b }): Item => ({
    id: b.id, name: b.name, seller: null, text: b.description, takes: b.consumes ?? [], gives: b.produces ?? [], pricing: { kind: 'free' }, here: false, Icon: Layers, own: true,
  }));
  return { items: [...own, ...items.filter((m) => !m.here && !m.mine)], loading: showcase.isPending || modules.isPending || numbers.isPending, error: modules.error ?? showcase.error };
}
