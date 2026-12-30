import type { MapGroup } from './groups';
import type { Point } from './layout';

/**
 * The map's arrangement (owner requests 2026-12-11): where each box sits, the groups, the boxes a
 * person took off the map, the bends of each line and how lines are drawn. Kept on the server
 * (`PUT /api/flow/canvas`) so every device shows the same map, and on the device meanwhile.
 */
export type Route = 'straight' | 'square';
/** `flow`: the work lays the map out (owner 2026-12-18); `free`: where a person put each box. */
export type Mode = 'flow' | 'free';
export interface CanvasDoc {
  v: 1;
  mode?: Mode;
  pos: Record<string, Point>;
  groups: MapGroup[];
  hidden: string[];
  bends: Record<string, Point[]>;
  route: Route;
  /** The suggestions a person closed, each as [`suggestionKey`]. */
  closedSuggestions?: string[];
}
/** A module suggested at the end of another. */
export const suggestionKey = (end: string, item: string) => `${end}>${item}`;

export const emptyDoc = (): CanvasDoc => ({ v: 1, pos: {}, groups: [], hidden: [], bends: {}, route: 'square' });

const isPoint = (p: unknown): p is Point => !!p && typeof (p as Point).x === 'number' && typeof (p as Point).y === 'number';

/** A stored document, read defensively: anything malformed falls back to empty parts. */
export function readDoc(raw: unknown): CanvasDoc {
  const d = emptyDoc();
  if (!raw || typeof raw !== 'object') return d;
  const r = raw as Partial<CanvasDoc>;
  if (r.pos && typeof r.pos === 'object') for (const [k, v] of Object.entries(r.pos)) if (isPoint(v)) d.pos[k] = { x: v.x, y: v.y };
  if (Array.isArray(r.groups)) d.groups = r.groups.filter(g => g && typeof g.id === 'string' && Array.isArray(g.members));
  if (Array.isArray(r.hidden)) d.hidden = r.hidden.filter((h): h is string => typeof h === 'string');
  if (r.bends && typeof r.bends === 'object') for (const [k, v] of Object.entries(r.bends)) if (Array.isArray(v)) d.bends[k] = v.filter(isPoint);
  if (r.route === 'straight' || r.route === 'square') d.route = r.route;
  if (r.mode === 'free') d.mode = 'free';
  if (Array.isArray(r.closedSuggestions)) d.closedSuggestions = r.closedSuggestions.filter((x): x is string => typeof x === 'string');
  return d;
}

const key = (ws: string | null | undefined) => `jeeta.flow.canvas.${ws ?? 'none'}`;

/** The device's copy; an older device copy (places and groups kept apart) is carried over. */
export function readLocal(ws: string | null | undefined): CanvasDoc | null {
  try {
    const raw = window.localStorage.getItem(key(ws));
    if (raw) return readDoc(JSON.parse(raw));
    const pos = window.localStorage.getItem(`jeeta.flow.graph.${ws ?? 'none'}`);
    const groups = window.localStorage.getItem(`jeeta.flow.groups.${ws ?? 'none'}`);
    if (!pos && !groups) return null;
    return readDoc({ pos: pos ? JSON.parse(pos) : {}, groups: groups ? JSON.parse(groups) : [] });
  } catch {
    return null;
  }
}
export function writeLocal(ws: string | null | undefined, doc: CanvasDoc) {
  try { window.localStorage.setItem(key(ws), JSON.stringify(doc)); } catch { /* private mode */ }
}

export const GRID = 10;
export const snap = (v: number) => Math.round(v / GRID) * GRID;

/**
 * The points a line goes through, from the middle of one box to the middle of the other: through
 * its bends, and in `square` with a right angle between each pair (across first, then down), like a
 * circuit diagram. The ends are then pulled back to the boxes' rims.
 */
export function routePoints(a: Point, b: Point, bends: Point[], route: Route, ra: number, rb: number): Point[] {
  const through = [a, ...bends, b];
  let pts: Point[] = [through[0]];
  for (let i = 1; i < through.length; i++) {
    const p = pts[pts.length - 1], q = through[i];
    if (route === 'square' && Math.abs(p.x - q.x) > 0.5 && Math.abs(p.y - q.y) > 0.5) {
      // Leave a box along its longer side, so the elbow sits between the two.
      const across = i === 1 && bends.length === 0 ? Math.abs(q.x - p.x) >= Math.abs(q.y - p.y) : true;
      if (across) {
        const mx = i === 1 && bends.length === 0 ? (p.x + q.x) / 2 : q.x;
        if (i === 1 && bends.length === 0) pts.push({ x: mx, y: p.y }, { x: mx, y: q.y });
        else pts.push({ x: q.x, y: p.y });
      } else {
        const my = (p.y + q.y) / 2;
        pts.push({ x: p.x, y: my }, { x: q.x, y: my });
      }
    }
    pts.push(q);
  }
  pts = pts.filter((p, i) => i === 0 || Math.hypot(p.x - pts[i - 1].x, p.y - pts[i - 1].y) > 0.5);
  if (pts.length < 2) return pts;
  const pull = (from: Point, toward: Point, r: number) => {
    const dx = toward.x - from.x, dy = toward.y - from.y, d = Math.max(1, Math.hypot(dx, dy));
    return { x: from.x + (dx / d) * Math.min(r, d / 2), y: from.y + (dy / d) * Math.min(r, d / 2) };
  };
  pts[0] = pull(pts[0], pts[1], ra);
  pts[pts.length - 1] = pull(pts[pts.length - 1], pts[pts.length - 2], rb);
  return pts;
}

/** The line cut where it meets a card's edge (`w`, `h`: half its size with the air around it), at its start or its end. */
export function cutAt(pts: Point[], card: Point, w: number, h: number, end: 'start' | 'end'): Point[] {
  const line = end === 'start' ? [...pts].reverse() : [...pts];
  const inside = (p: Point) => Math.abs(p.x - card.x) < w && Math.abs(p.y - card.y) < h;
  while (line.length > 1 && inside(line[line.length - 1])) {
    const last = line[line.length - 1], before = line[line.length - 2];
    if (inside(before)) { line.pop(); continue; }
    // How far back along the last stretch the edge is.
    const dx = before.x - last.x, dy = before.y - last.y;
    const t = Math.min(dx ? (w - Math.sign(dx) * (last.x - card.x)) / Math.abs(dx) : Infinity, dy ? (h - Math.sign(dy) * (last.y - card.y)) / Math.abs(dy) : Infinity);
    line[line.length - 1] = { x: last.x + dx * t, y: last.y + dy * t };
    break;
  }
  if (line.length < 2) return pts;
  return end === 'start' ? line.reverse() : line;
}

export const pathOf = (pts: Point[]) => pts.map((p, i) => `${i ? 'L' : 'M'}${p.x.toFixed(1)},${p.y.toFixed(1)}`).join(' ');

/** The point halfway along a line, where its count is written. */
export function midOf(pts: Point[]): Point {
  const lens = pts.slice(1).map((p, i) => Math.hypot(p.x - pts[i].x, p.y - pts[i].y));
  let half = lens.reduce((s, l) => s + l, 0) / 2;
  for (let i = 0; i < lens.length; i++) {
    if (half <= lens[i]) {
      const t = lens[i] ? half / lens[i] : 0;
      return { x: pts[i].x + (pts[i + 1].x - pts[i].x) * t, y: pts[i].y + (pts[i + 1].y - pts[i].y) * t };
    }
    half -= lens[i];
  }
  return pts[pts.length - 1] ?? { x: 0, y: 0 };
}

/** Where a new bend goes among `bends` so the line passes `p` in order: after the nearest segment. */
export function bendIndex(a: Point, b: Point, bends: Point[], p: Point): number {
  const through = [a, ...bends, b];
  let best = 0, bestD = Number.POSITIVE_INFINITY;
  for (let i = 0; i < through.length - 1; i++) {
    const s = through[i], e = through[i + 1];
    const dx = e.x - s.x, dy = e.y - s.y, l2 = dx * dx + dy * dy || 1;
    const t = Math.max(0, Math.min(1, ((p.x - s.x) * dx + (p.y - s.y) * dy) / l2));
    const d = Math.hypot(p.x - (s.x + dx * t), p.y - (s.y + dy * t));
    if (d < bestD) { bestD = d; best = i; }
  }
  return best;
}

export type Align = 'left' | 'hcenter' | 'right' | 'top' | 'vcenter' | 'bottom' | 'hspace' | 'vspace';

/** Lines up or spaces evenly the boxes `ids` at `at`, as a design tool does. */
export function aligned(ids: string[], at: (id: string) => Point, how: Align): Record<string, Point> {
  const ps = ids.map(id => ({ id, p: at(id) }));
  const out: Record<string, Point> = {};
  if (ps.length < 2) return out;
  const xs = ps.map(q => q.p.x), ys = ps.map(q => q.p.y);
  const minX = Math.min(...xs), maxX = Math.max(...xs), minY = Math.min(...ys), maxY = Math.max(...ys);
  const set = (id: string, p: Point) => { out[id] = { x: snap(p.x), y: snap(p.y) }; };
  for (const { id, p } of ps) {
    if (how === 'left') set(id, { x: minX, y: p.y });
    if (how === 'right') set(id, { x: maxX, y: p.y });
    if (how === 'hcenter') set(id, { x: (minX + maxX) / 2, y: p.y });
    if (how === 'top') set(id, { x: p.x, y: minY });
    if (how === 'bottom') set(id, { x: p.x, y: maxY });
    if (how === 'vcenter') set(id, { x: p.x, y: (minY + maxY) / 2 });
  }
  if (how === 'hspace' || how === 'vspace') {
    const axis = how === 'hspace' ? 'x' : 'y';
    const sorted = [...ps].sort((a, b) => a.p[axis] - b.p[axis]);
    const lo = sorted[0].p[axis], hi = sorted[sorted.length - 1].p[axis];
    sorted.forEach((q, i) => set(q.id, { ...q.p, [axis]: lo + ((hi - lo) * i) / (sorted.length - 1) }));
  }
  return out;
}
