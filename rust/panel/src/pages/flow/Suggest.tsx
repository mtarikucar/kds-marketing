import { useNavigate } from 'react-router-dom';
import { useTranslation } from 'react-i18next';
import { Plus, X } from 'lucide-react';
import { cn } from '@/components/ui';
import { Maker, fittingAt, itemPage, type Item } from '@/pages/showcase/items';
import { suggestionKey } from './canvas';
import { useFlowCopy } from './copy';
import type { Point } from './layout';
import { useAddAt } from './Next';

/** A box on the map by its edges. */
export interface Rect { left: number; top: number; right: number; bottom: number }
/** The size of a suggested module's box. */
export const SUGGEST = { w: 224, h: 62 };

export const rectAt = (p: Point, w: number, h: number): Rect => ({ left: p.x - w, right: p.x + w, top: p.y - h, bottom: p.y + h });
const meet = (a: Rect, b: Rect) => a.left < b.right && b.left < a.right && a.top < b.bottom && b.top < a.bottom;

/**
 * Where a suggestion stands beside the plus at `plus`: on from it, or a little lower; null where
 * something is drawn already. The map never makes room for it.
 */
export function placeFor(plus: Point, upright: boolean, taken: Rect[], within?: { left: number; right: number }): Rect | null {
  const { w, h } = SUGGEST;
  const box = (left: number, top: number): Rect => ({ left, top, right: left + w, bottom: top + h });
  const spots = upright
    ? [box(within ? Math.min(Math.max(plus.x - w / 2, within.left), within.right - w) : plus.x - w / 2, plus.y + 27)]
    : [box(plus.x + 35, plus.y - h / 2), box(plus.x + 35, plus.y + 10), box(plus.x - 13, plus.y + 27)];
  return spots.find(s => !taken.some(t => meet({ left: s.left - 8, top: s.top - 8, right: s.right + 8, bottom: s.bottom + 8 }, t))) ?? null;
}

/** One module for each end that has one: what most businesses use there, no module twice, none a person closed. */
export function suggestAt<E extends { n: { id: string } }>(ends: E[], kindsOf: (id: string) => string[], items: Item[], closed: string[]): { end: E; item: Item }[] {
  const said = new Set<string>();
  return ends.flatMap(end => {
    const item = fittingAt(items, 'out', kindsOf(end.n.id)).find(m => !said.has(m.id));
    if (!item || closed.includes(suggestionKey(end.n.id, item.id))) return [];
    said.add(item.id);
    return [{ end, item }];
  });
}

/** A module that is not here, where it would go on from another: faint, read or added at a touch, and closed for good. */
export function Suggestion({ after, item, at, view, onAdded, onClose }: {
  after: { id: string; name: string }; item: Item; at: Rect; view: { x: number; y: number; k: number }; onAdded: (id: string) => void; onClose: () => void;
}) {
  const { t } = useTranslation();
  const copy = useFlowCopy();
  const navigate = useNavigate();
  const add = useAddAt(after.id, 'out', onAdded);
  // Seen from too far to hit a button, the box only opens the module.
  const near = view.k >= 0.45;
  const small = 'pointer-events-auto relative inline-flex shrink-0 items-center justify-center rounded focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring';
  return <section aria-label={copy('suggested', item.name, after.name)} onPointerDown={e => e.stopPropagation()}
    className="absolute left-0 top-0 flex flex-col justify-center gap-1 rounded-lg border border-dashed border-primary/60 bg-background/90 px-2.5 text-foreground"
    style={{ width: SUGGEST.w, height: SUGGEST.h, transformOrigin: '0 0', transform: `translate(${view.x + at.left * view.k}px, ${view.y + at.top * view.k}px) scale(${view.k})` }}>
    {!item.own && <button type="button" aria-label={`${t('showcase.look')}: ${item.name}`} onClick={() => navigate(itemPage(item.id))} className="absolute inset-0 rounded-lg hover:bg-primary/5 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring" />}
    <div className="pointer-events-none flex items-center gap-1.5">
      <item.Icon className="h-4 w-4 shrink-0 text-primary/80" aria-hidden="true" />
      <span className="min-w-0 flex-1 truncate text-[13px] font-medium">{item.name}</span>
      {/* What an offer costs and may touch is read before it is taken. */}
      {near && !item.offer && <button type="button" aria-label={`${t('showcase.add')}: ${item.name}`} disabled={add.isPending} onClick={() => add.mutate(item.id)} className={cn(small, 'h-6 gap-0.5 px-1 text-xs font-medium text-primary hover:bg-primary/10 disabled:opacity-60')}><Plus className="h-3.5 w-3.5" aria-hidden="true" />{t('showcase.add')}</button>}
      {near && <button type="button" aria-label={copy('closeSuggested', item.name)} onClick={onClose} className={cn(small, '-me-1 h-6 w-6 text-muted-foreground hover:text-foreground')}><X className="h-3.5 w-3.5" aria-hidden="true" /></button>}
    </div>
    <div className="pointer-events-none truncate text-caption text-muted-foreground">{item.own ? item.text : <Maker item={item} />}</div>
  </section>;
}
