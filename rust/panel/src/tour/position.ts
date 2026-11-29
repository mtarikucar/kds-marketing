/** Where a tour's card goes: beside its element on a desk, docked at the bottom on a phone. */

export interface Box {
  top: number;
  left: number;
  width: number;
  height: number;
}

export type Placement =
  | { mode: 'float'; top: number; left: number }
  | { mode: 'dock' | 'dockTop' }
  | { mode: 'center' };

/** Between the element and the card. */
export const GAP = 12;
/** Kept free at the window's edges. */
export const MARGIN = 16;

const clamp = (value: number, min: number, max: number) => Math.min(Math.max(value, min), Math.max(min, max));

/** The part of `box` inside the window. */
export function visiblePart(box: Box, view: { width: number; height: number }): Box {
  const top = clamp(box.top, 0, view.height);
  const left = clamp(box.left, 0, view.width);
  const bottom = clamp(box.top + box.height, 0, view.height);
  const right = clamp(box.left + box.width, 0, view.width);
  return { top, left, width: Math.max(0, right - left), height: Math.max(0, bottom - top) };
}

/**
 * Docked across the window's width: at the bottom, or at the top when the bottom would cover the
 * element and the top would not (an element at the end of a page that cannot scroll further).
 */
function dock(a: Box, card: { height: number }, view: { height: number }): Placement {
  const room = card.height + MARGIN + GAP;
  if (a.top + a.height <= view.height - room) return { mode: 'dock' };
  if (a.top >= room) return { mode: 'dockTop' };
  return { mode: 'dock' };
}

/**
 * The card's place for an element at `anchor` (null: no element, the card alone in the middle).
 * On a phone it docks; on a desk it goes below the element, else above, else to its side, else
 * docks (an element as large as the window).
 */
export function placeCard(
  anchor: Box | null,
  card: { width: number; height: number },
  view: { width: number; height: number },
  phone: boolean,
): Placement {
  if (!anchor) return { mode: 'center' };
  const a = visiblePart(anchor, view);
  if (phone) return dock(a, card, view);
  const bottom = a.top + a.height;
  const right = a.left + a.width;
  const alongX = clamp(a.left, MARGIN, view.width - card.width - MARGIN);
  const alongY = clamp(a.top, MARGIN, view.height - card.height - MARGIN);
  if (bottom + GAP + card.height <= view.height - MARGIN) return { mode: 'float', top: bottom + GAP, left: alongX };
  if (a.top - GAP - card.height >= MARGIN) return { mode: 'float', top: a.top - GAP - card.height, left: alongX };
  if (right + GAP + card.width <= view.width - MARGIN) return { mode: 'float', top: alongY, left: right + GAP };
  if (a.left - GAP - card.width >= MARGIN) return { mode: 'float', top: alongY, left: a.left - GAP - card.width };
  return dock(a, card, view);
}
