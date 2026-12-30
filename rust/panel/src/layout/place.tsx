import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuTrigger } from '@/components/ui/DropdownMenu';
import { createContext, useContext } from 'react';
import { ArrowLeft, BarChart3, Blocks, BookOpen, Bot, CalendarDays, Clapperboard, ClipboardCheck, DraftingCompass, Image, Inbox, Layers, Lightbulb, Megaphone, Phone, Plug, Radio, Send, ShoppingBag, Store, UserSearch, Users, Wallet, Workflow, type LucideIcon } from 'lucide-react';
import type { TFunction } from 'i18next';
import { useTranslation } from 'react-i18next';
import { Link } from 'react-router-dom';
import type { FlowNode, FlowWaits, WaitsFor } from '@/api/flow';
import { useKindWords } from '@/lib/flow';
import { AddPort } from '@/pages/flow/AddPort';

/** One mark per module, the same in the menu, in the page's title and on the map. */
export const MODULE_ICONS: Record<string, LucideIcon> = {
  strategy: BookOpen, results: BarChart3, ideas: Lightbulb, materials: Image, content: Clapperboard, social: CalendarDays,
  inbox: Inbox, ads: Megaphone, prospects: UserSearch, outreach: Send, calls: Phone, design: DraftingCompass, sales: ShoppingBag,
};
const PAGE_ICONS: Record<string, LucideIcon> = { '/': Workflow, '/live': Radio, '/budget': Wallet, '/users': Users, '/showcase': Store, '/setup': ClipboardCheck, '/capabilities': Plug, '/agents': Bot, '/own-modules': Blocks };
export function pageIcon(pathname: string): LucideIcon { return PAGE_ICONS[pathname] ?? (pathname.startsWith('/showcase/') ? Store : Layers); }

/** The things a count can be said with; anything else is "jobs". */
const UNITS = ['message', 'comment', 'approval', 'task', 'person', 'lead', 'research', 'content', 'file', 'post', 'campaign', 'note', 'proposal', 'order', 'idea', 'record', 'job'] as const;
type Unit = (typeof UNITS)[number];

/** What waits in a module for a person (or for `who`), by what it is. */
export function waitsOf(n: FlowNode, who: WaitsFor = 'person'): FlowWaits[] {
  const all: FlowWaits[] = n.waits ?? [{ unit: 'job', count: n.inputs.reduce((sum, i) => sum + i.waiting, 0) + n.work }];
  return all.filter(w => w.count > 0 && (w.who ?? 'person') === who);
}

/** How many things wait in these modules for a person (or for `who`), and the noun that fits all of them. */
export function waitingIn(nodes: FlowNode[], who: WaitsFor = 'person'): { count: number; unit: Unit } {
  const waits = nodes.flatMap(n => waitsOf(n, who));
  const units = new Set(waits.map(w => w.unit));
  const [only] = units;
  return { count: waits.reduce((sum, w) => sum + w.count, 0), unit: (units.size === 1 && UNITS.find(u => u === only)) || 'job' };
}

/** What waits, said in what it is: "7 messages"; '' when nothing does. */
export function waitingWords(t: TFunction, nodes: FlowNode[], who: WaitsFor = 'person'): string {
  const { count, unit } = waitingIn(nodes, who);
  return count ? t(`place.units.${unit}`, { count, shown: count }) : '';
}

/** What is there and nobody has to look at: what the agents take, and the stock to draw from. */
export function elsewhereWords(t: TFunction, nodes: FlowNode[]): string[] {
  return (['agent', 'list'] as const).flatMap(who => { const what = waitingWords(t, nodes, who); return what ? [t(`place.${who}`, { what })] : []; });
}

export interface Neighbour { id: string; name: string; to: string }
export interface Place {
  /** On a module's inner page, the module's own page. */
  up: Neighbour | null;
  Icon: LucideIcon; /** What waits here in words, '' when nothing does; null while the map is not read yet. */ waiting: string | null; /** What waits here for the agents, and the stock. */ elsewhere?: string[]; from: Neighbour[]; next: Neighbour[];
  /** The module this page is of, and its inputs nothing feeds and outputs nothing takes yet. */ module?: string; unfed?: string[]; untaken?: string[];
}
export const PlaceContext = createContext<Place | null>(null);
export const usePlace = () => useContext(PlaceContext);

export function PlaceMark() {
  const place = usePlace();
  if (!place) return null;
  return <span aria-hidden="true" className="flex h-9 w-9 shrink-0 items-center justify-center rounded-md bg-primary text-primary-foreground max-md:hidden"><place.Icon className="h-5 w-5" /></span>;
}

export function PlaceSummary({ children }: { children?: React.ReactNode }) {
  const { t } = useTranslation();
  const place = usePlace();
  if (!place || (!children && place.waiting === null)) return null;
  return <p className="flex flex-wrap items-center gap-x-3 text-caption leading-5 text-muted-foreground">
    {children}
    {place.waiting && <span className="inline-flex items-center gap-1.5 font-medium text-warning"><span aria-hidden="true" className="h-2 w-2 rounded-full bg-warning" />{t('place.waits', { what: place.waiting })}</span>}
    {!children && !place.waiting && <span>{t('place.nothing')}</span>}
    {(place.elsewhere ?? []).map(w => <span key={w}>{w}</span>)}
  </p>;
}

/** On an inner page the line under the title is the way back up. */
export function PlaceUp({ up }: { up: Pick<Neighbour, 'name' | 'to'> }) {
  return <Link to={up.to} className="tap inline-flex min-h-6 items-center gap-1 text-caption font-medium leading-5 text-muted-foreground hover:text-foreground hover:underline"><ArrowLeft aria-hidden="true" className="h-3.5 w-3.5" />{up.name}</Link>;
}

/** What comes in with nobody writing it yet, or goes out with nobody taking it. */
function OpenEnds({ kinds }: { kinds: string[] }) {
  const words = useKindWords();
  return <>{kinds.slice(0, 2).map(k => <span key={k} title={words.hint(k) || undefined} className="text-caption leading-5 text-muted-foreground">{words.name(k)}</span>)}</>;
}

/** How many neighbours are named on each side; the rest are counted. */
const NEAR = 2;

/** Where the page stands in the work: what comes in from which module, and where it goes on. */
export function PlaceTrail() {
  const { t } = useTranslation();
  const place = usePlace();
  if (!place || (!place.module && !place.from.length && !place.next.length)) return null;
  // Side information: quiet beside the page's own name and its action, and never long enough to push them down.
  const side = (label: string, list: Neighbour[], open: string[] | undefined, which: 'input' | 'output') => (place.module || list.length > 0) && <div className="min-w-0 border-s border-border ps-4">
    <p className="text-xs leading-4 text-muted-foreground">{label}</p>
    <p className="flex items-center gap-x-3 whitespace-nowrap">{list.slice(0, NEAR).map(n => {
      const Icon = MODULE_ICONS[n.id] ?? Layers;
      return <Link key={n.id} to={n.to} className="tap inline-flex min-h-6 items-center gap-1 text-caption leading-5 text-muted-foreground hover:text-foreground hover:underline"><Icon aria-hidden="true" className="h-3.5 w-3.5" />{n.name}</Link>;
    })}
    {list.length > NEAR && <DropdownMenu>
      <DropdownMenuTrigger aria-label={list.slice(NEAR).map(n => n.name).join(', ')} className="tap min-h-6 min-w-6 rounded text-caption leading-5 text-muted-foreground hover:text-foreground focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring">+{list.length - NEAR}</DropdownMenuTrigger>
      <DropdownMenuContent>{list.slice(NEAR).map(n => <DropdownMenuItem key={n.id} asChild><Link to={n.to}>{n.name}</Link></DropdownMenuItem>)}</DropdownMenuContent>
    </DropdownMenu>}
    {place.module && <><OpenEnds kinds={(open ?? []).slice(0, Math.max(0, NEAR - list.length))} /><AddPort moduleId={place.module} side={which} /></>}</p>
  </div>;
  return <nav aria-label={t('place.trail')} className="hidden shrink-0 gap-5 xl:flex">
    {side(t('place.from'), place.from, place.unfed, 'input')}
    {side(t('place.next'), place.next, place.untaken, 'output')}
  </nav>;
}
