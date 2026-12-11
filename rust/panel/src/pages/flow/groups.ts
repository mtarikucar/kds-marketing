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

const GRP = 'grp:';
export const isGroupId = (id: string) => id.startsWith(GRP);
const byNodeId = (groups: MapGroup[], id: string) => groups.find((g) => groupNodeId(g) === id);

/** The group that directly holds a box or a group (groups nest, owner 2026-12-11). */
export function parentOf(groups: MapGroup[], memberId: string): MapGroup | undefined {
  return groups.find((g) => g.members.includes(memberId));
}

/** The groups around one, innermost first. */
export function ancestors(groups: MapGroup[], g: MapGroup): MapGroup[] {
  const out: MapGroup[] = [];
  const seen = new Set([g.id]);
  for (let p = parentOf(groups, groupNodeId(g)); p && !seen.has(p.id); p = parentOf(groups, groupNodeId(p))) { seen.add(p.id); out.push(p); }
  return out;
}

/** Every box inside a group, through the groups inside it. */
export function leaves(groups: MapGroup[], g: MapGroup, seen: Set<string> = new Set()): string[] {
  if (seen.has(g.id)) return [];
  seen.add(g.id);
  return g.members.flatMap((m) => {
    if (!isGroupId(m)) return [m];
    const inner = byNodeId(groups, m);
    return inner ? leaves(groups, inner, seen) : [];
  });
}

/** How many levels of groups sit inside this one. */
export function height(groups: MapGroup[], g: MapGroup, seen: Set<string> = new Set()): number {
  if (seen.has(g.id)) return 0;
  seen.add(g.id);
  const inner = g.members.filter(isGroupId).map((m) => byNodeId(groups, m)).filter((x): x is MapGroup => !!x);
  return inner.length ? 1 + Math.max(...inner.map((x) => height(groups, x, seen))) : 0;
}

/** Groups left with nothing in them go, and so do references to groups that are gone. */
export function prune(groups: MapGroup[]): MapGroup[] {
  let out = groups;
  for (;;) {
    const ids = new Set(out.map(groupNodeId));
    const next = out
      .map((g) => ({ ...g, members: g.members.filter((m) => !isGroupId(m) || (ids.has(m) && m !== groupNodeId(g))) }))
      .filter((g) => g.members.length > 0);
    if (next.length === out.length && next.every((g, i) => g.members.length === out[i].members.length)) return next;
    out = next;
  }
}

/**
 * A new group of boxes and groups. Each thing sits in one group at most, so they leave the group
 * they were in; when they all came from the same group, the new one goes inside it.
 */
export function addGroup(groups: MapGroup[], group: MapGroup): MapGroup[] {
  const taken = new Set(group.members);
  const parents = group.members.map((m) => parentOf(groups, m)?.id);
  const common = parents.length > 0 && parents.every((p) => p && p === parents[0]) ? parents[0] : undefined;
  const rest = groups.map((g) => {
    const members = g.members.filter((m) => !taken.has(m));
    return { ...g, members: g.id === common ? [...members, groupNodeId(group)] : members };
  });
  return prune([...rest, group]);
}

/** Groups come apart: what they held goes back to the group around them. */
export function dissolve(groups: MapGroup[], ids: ReadonlySet<string>): MapGroup[] {
  let out = groups;
  for (const g of groups) {
    if (!ids.has(groupNodeId(g))) continue;
    const self = out.find((x) => x.id === g.id);
    if (!self) continue;
    const gid = groupNodeId(self);
    out = out
      .filter((x) => x.id !== self.id)
      .map((x) => (x.members.includes(gid) ? { ...x, members: x.members.flatMap((m) => (m === gid ? self.members : [m])) } : x));
  }
  return prune(out);
}

/** Where each box or group is drawn: itself, or the outermost folded group around it. */
export function visibleId(groups: MapGroup[], shown: ReadonlySet<string>): (id: string) => string {
  const folded = new Map<string, string>();
  for (const g of groups) {
    if (!g.collapsed) continue;
    if (ancestors(groups, g).some((a) => a.collapsed)) continue;
    const inside = leaves(groups, g);
    if (!inside.some((m) => shown.has(m))) continue;
    for (const m of inside) folded.set(m, groupNodeId(g));
    const walk = (x: MapGroup, seen: Set<string>) => {
      for (const m of x.members) {
        if (!isGroupId(m) || seen.has(m)) continue;
        seen.add(m);
        folded.set(m, groupNodeId(g));
        const inner = byNodeId(groups, m);
        if (inner) walk(inner, seen);
      }
    };
    walk(g, new Set());
  }
  return (id) => folded.get(id) ?? id;
}

/** The middle of the members that are on the map. */
export function centroid(points: Point[]): Point {
  if (points.length === 0) return { x: 0, y: 0 };
  return { x: points.reduce((s, p) => s + p.x, 0) / points.length, y: points.reduce((s, p) => s + p.y, 0) / points.length };
}

/** The rounded area around an open group's boxes, `pad` beyond their circles. */
export function bounds(points: { p: Point; r: number }[], pad = 26, label = 22) {
  const minX = Math.min(...points.map(({ p, r }) => p.x - r)) - pad;
  const maxX = Math.max(...points.map(({ p, r }) => p.x + r)) + pad;
  const minY = Math.min(...points.map(({ p, r }) => p.y - r)) - pad;
  // Room for the labels under the boxes.
  const maxY = Math.max(...points.map(({ p, r }) => p.y + r)) + pad + label;
  return { x: minX, y: minY, w: maxX - minX, h: maxY - minY };
}
