import type { Point } from './layout';

/**
 * Groups on the map (owner request 2026-12-11): a person gathers boxes into a named, coloured area,
 * moves it as one and folds it into a single box. They are this person's arrangement of the map,
 * like the boxes' positions, so they are kept on the device with them.
 */
export interface MapGroup { id: string; name: string; color: string; members: string[]; collapsed: boolean }

export const GROUP_COLORS: { key: string; hex: string }[] = [
  { key: 'indigo', hex: '#6366f1' },
  { key: 'green', hex: '#10b981' },
  { key: 'amber', hex: '#f59e0b' },
  { key: 'rose', hex: '#f43f5e' },
  { key: 'sky', hex: '#0ea5e9' },
  { key: 'violet', hex: '#a855f7' },
];

const key = (ws: string | null | undefined) => `jeeta.flow.groups.${ws ?? 'none'}`;

export function readGroups(ws: string | null | undefined): MapGroup[] {
  try {
    const raw = JSON.parse(window.localStorage.getItem(key(ws)) ?? '[]') as unknown;
    return Array.isArray(raw) ? (raw as MapGroup[]).filter((g) => g && typeof g.id === 'string' && Array.isArray(g.members)) : [];
  } catch {
    return [];
  }
}

export function writeGroups(ws: string | null | undefined, groups: MapGroup[]) {
  try { window.localStorage.setItem(key(ws), JSON.stringify(groups)); } catch { /* private mode: groups last the visit */ }
}

export const groupNodeId = (g: MapGroup) => `grp:${g.id}`;

/** A box belongs to one group at most: making a group takes its boxes out of any other. */
export function addGroup(groups: MapGroup[], group: MapGroup): MapGroup[] {
  const taken = new Set(group.members);
  const rest = groups
    .map((g) => ({ ...g, members: g.members.filter((m) => !taken.has(m)) }))
    .filter((g) => g.members.length > 0);
  return [...rest, group];
}

/** Where each box is drawn: itself, or the folded group that holds it. */
export function visibleId(groups: MapGroup[], shown: ReadonlySet<string>): (id: string) => string {
  const folded = new Map<string, string>();
  for (const g of groups) {
    if (!g.collapsed) continue;
    if (!g.members.some((m) => shown.has(m))) continue;
    for (const m of g.members) folded.set(m, groupNodeId(g));
  }
  return (id) => folded.get(id) ?? id;
}

/** The middle of the members that are on the map. */
export function centroid(points: Point[]): Point {
  if (points.length === 0) return { x: 0, y: 0 };
  return { x: points.reduce((s, p) => s + p.x, 0) / points.length, y: points.reduce((s, p) => s + p.y, 0) / points.length };
}

/** The rounded area around an open group's boxes, `pad` beyond their circles. */
export function bounds(points: { p: Point; r: number }[], pad = 26) {
  const minX = Math.min(...points.map(({ p, r }) => p.x - r)) - pad;
  const maxX = Math.max(...points.map(({ p, r }) => p.x + r)) + pad;
  const minY = Math.min(...points.map(({ p, r }) => p.y - r)) - pad;
  // Room for the labels under the boxes.
  const maxY = Math.max(...points.map(({ p, r }) => p.y + r)) + pad + 22;
  return { x: minX, y: minY, w: maxX - minX, h: maxY - minY };
}
