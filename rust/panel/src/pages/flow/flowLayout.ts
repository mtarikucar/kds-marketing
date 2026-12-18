import type { Point } from './layout';

/**
 * The map laid out by the work itself (owner 2026-12-18: the home screen must show, in one look,
 * the workflow moving and where what happens). A box's place says its step: modules stand in
 * columns by how far along the records reach them, left to right; a module that every other one
 * reads (the knowledge base) is a rail along the top, not a hub in the middle; what feeds back
 * (results into the next ideas) runs back underneath; accounts, models and agents sit under the
 * module they serve. Nothing a person drags decides it, so a new module or source finds its own
 * place. Pure and deterministic, so it can be tested.
 */
export interface FlowLink { from: string; to: string; feedback?: boolean }
/** Something that serves modules without being one: an account, a tool, a model, an agent. */
export interface Attachment { id: string; homes: string[] }

export interface FlowPlan {
  pos: Record<string, Point>;
  /** Modules every other one reads: drawn as the rail along the top. */
  rails: string[];
  /** `from>to` of the links that run back against the steps. */
  back: Set<string>;
  /** Column and row of each module. */
  col: Record<string, number>;
  row: Record<string, number>;
  /** The y of the rail, of the lane links run back along, and of the tray of what serves no module. */
  railY: number;
  backY: number;
  /** Each attachment's module it is drawn under; absent when it serves none (the tray). */
  home: Record<string, string>;
  tray: string[];
}

export const COL = 220;
const ROW = 170;
const R = 32;
const ATTACH_GAP = 44;
const PER_LINE = 4;

const key = (a: string, b: string) => `${a}>${b}`;

export function flowPlan(modules: string[], links: FlowLink[], attachments: Attachment[]): FlowPlan {
  const known = new Set(modules);
  const ls = links.filter(l => known.has(l.from) && known.has(l.to) && l.from !== l.to);
  const out = new Map<string, Set<string>>(modules.map(m => [m, new Set()]));
  const inn = new Map<string, Set<string>>(modules.map(m => [m, new Set()]));
  for (const l of ls) { out.get(l.from)!.add(l.to); inn.get(l.to)!.add(l.from); }

  // A rail: reads nothing from the others and feeds at least three, most of them.
  const rails = modules.filter(m => inn.get(m)!.size === 0 && out.get(m)!.size >= 3 && out.get(m)!.size * 2 >= modules.length - 1);
  const railSet = new Set(rails);
  const rest = modules.filter(m => !railSet.has(m));
  const flowLinks = ls.filter(l => !railSet.has(l.from) && !railSet.has(l.to));

  // What runs back: links marked feedback, then whatever closes a loop, found by walking from the starts.
  const back = new Set(flowLinks.filter(l => l.feedback).map(l => key(l.from, l.to)));
  const fwd = new Map<string, string[]>(rest.map(m => [m, []]));
  for (const l of flowLinks) if (!back.has(key(l.from, l.to))) fwd.get(l.from)!.push(l.to);
  const indeg = new Map<string, number>(rest.map(m => [m, 0]));
  for (const [, ts] of fwd) for (const t of ts) indeg.set(t, indeg.get(t)! + 1);
  const state = new Map<string, 0 | 1 | 2>();
  const visit = (m: string) => {
    state.set(m, 1);
    for (const t of fwd.get(m)!) {
      if (state.get(t) === 1) back.add(key(m, t));
      else if (!state.has(t)) visit(t);
    }
    state.set(m, 2);
  };
  for (const m of [...rest].sort((a, b) => indeg.get(a)! - indeg.get(b)! || rest.indexOf(a) - rest.indexOf(b))) if (!state.has(m)) visit(m);
  const ahead = flowLinks.filter(l => !back.has(key(l.from, l.to)));
  const preds = new Map<string, string[]>(rest.map(m => [m, []]));
  const succs = new Map<string, string[]>(rest.map(m => [m, []]));
  for (const l of ahead) { preds.get(l.to)!.push(l.from); succs.get(l.from)!.push(l.to); }

  // Columns: the longest way in from a start; a start that only feeds later steps moves up to them.
  const col: Record<string, number> = {};
  const colOf = (m: string): number => {
    if (col[m] !== undefined) return col[m];
    col[m] = 0;
    col[m] = Math.max(0, ...preds.get(m)!.map(p => colOf(p) + 1));
    return col[m];
  };
  rest.forEach(colOf);
  for (const m of rest) {
    if (preds.get(m)!.length === 0 && succs.get(m)!.length) col[m] = Math.max(col[m], Math.min(...succs.get(m)!.map(s => col[s])) - 1);
  }
  // Modules on no path of their own (only the rail feeds them) stand after the chain, in a row of their own.
  const alone = rest.filter(m => preds.get(m)!.length === 0 && succs.get(m)!.length === 0 && !flowLinks.some(l => l.from === m || l.to === m));
  const chained = rest.filter(m => !alone.includes(m));

  // Rows: in each column, ordered by where what feeds them stands, a few sweeps both ways.
  const cols = Math.max(0, ...chained.map(m => col[m]!)) + 1;
  const byCol: string[][] = Array.from({ length: cols }, () => []);
  for (const m of chained) byCol[col[m]!].push(m);
  const row: Record<string, number> = {};
  byCol.forEach(ms => ms.forEach((m, i) => { row[m] = i; }));
  const mean = (xs: number[]) => (xs.length ? xs.reduce((s, x) => s + x, 0) / xs.length : NaN);
  for (let sweep = 0; sweep < 4; sweep++) {
    const down = sweep % 2 === 0;
    for (let c = down ? 1 : cols - 2; down ? c < cols : c >= 0; c += down ? 1 : -1) {
      const score = (m: string) => {
        const near = down ? preds.get(m)! : succs.get(m)!;
        const v = mean(near.filter(n => row[n] !== undefined).map(n => row[n]));
        const other = mean((down ? succs : preds).get(m)!.filter(n => row[n] !== undefined).map(n => row[n]));
        return Number.isNaN(v) ? (Number.isNaN(other) ? row[m] + 0.5 : other) : v;
      };
      const scored = byCol[c].map(m => ({ m, s: score(m) }));
      scored.sort((a, b) => a.s - b.s || chained.indexOf(a.m) - chained.indexOf(b.m));
      byCol[c] = scored.map(x => x.m);
      byCol[c].forEach((m, i) => { row[m] = i; });
    }
  }
  // Modules on no path of their own stand apart, under the lane what feeds back runs along.
  const lastRow = Math.max(-1, ...chained.map(m => row[m]!)) + 1;
  alone.forEach((m, i) => { col[m] = i; row[m] = lastRow; });

  // What serves each module stands under it: under the first of its modules along the steps.
  const home: Record<string, string> = {};
  const tray: string[] = [];
  const under = new Map<string, string[]>();
  const placed = new Set(rest);
  for (const a of attachments) {
    const hs = a.homes.filter(h => known.has(h));
    if (!hs.length) { tray.push(a.id); continue; }
    const h = [...hs].sort((x, y) => (placed.has(x) ? col[x] ?? 0 : -1) - (placed.has(y) ? col[y] ?? 0 : -1) || hs.indexOf(x) - hs.indexOf(y))[0];
    home[a.id] = h;
    under.set(h, [...(under.get(h) ?? []), a.id]);
  }
  const lines = (m: string) => Math.ceil((under.get(m)?.length ?? 0) / PER_LINE);
  const rows = Math.max(0, ...rest.map(m => row[m]!)) + 1;
  const rowY: number[] = [];
  let y = 0;
  for (let r = 0; r < rows; r++) {
    rowY.push(y);
    const deepest = Math.max(0, ...rest.filter(m => row[m] === r).map(lines));
    y += ROW + deepest * ATTACH_GAP;
  }

  const pos: Record<string, Point> = {};
  const dock = (m: string) => {
    const p = pos[m];
    (under.get(m) ?? []).forEach((a, i, as) => {
      const line = Math.floor(i / PER_LINE), inLine = Math.min(PER_LINE, as.length - line * PER_LINE);
      pos[a] = { x: p.x + ((i % PER_LINE) - (inLine - 1) / 2) * 42, y: p.y + R + 50 + line * ATTACH_GAP };
    });
  };
  for (const m of chained) { pos[m] = { x: col[m]! * COL, y: rowY[row[m]!] }; dock(m); }
  const bottom = Math.max(0, ...Object.values(pos).map(p => p.y));
  const backY = bottom + 60;
  const aloneY = backY + 110;
  for (const m of alone) { pos[m] = { x: col[m]! * COL, y: aloneY }; dock(m); }
  const width = Math.max(0, ...rest.map(m => pos[m].x));
  const railY = -ROW * 0.8;
  rails.forEach((m, i) => { pos[m] = { x: -COL * 0.75, y: railY - i * 70 }; col[m] = -1; row[m] = -1; });
  const low = Math.max(backY, ...Object.values(pos).map(p => p.y));
  // Many in the tray wrap to the map's width.
  const perRow = Math.max(1, Math.floor((width + 120) / 120));
  tray.forEach((a, i) => { pos[a] = { x: (i % perRow) * 120, y: low + 120 + Math.floor(i / perRow) * 90 }; });
  return { pos, rails, back, col, row, railY, backY, home, tray };
}

/**
 * The points of a link between two modules on the plan: out of the right of one, along the gap
 * between columns, into the left of the other. A link that skips columns runs in the channel
 * above its target's row; a link that runs back goes along the lane under everything.
 */
export function flowRoute(a: Point, b: Point, isBack: boolean, backY: number, r: number, lane = 0): Point[] {
  const gapA = a.x + COL / 2 + lane, gapB = b.x - COL / 2 + lane;
  if (isBack) {
    return [{ x: a.x + r, y: a.y }, { x: gapA, y: a.y }, { x: gapA, y: backY + lane }, { x: gapB, y: backY + lane }, { x: gapB, y: b.y }, { x: b.x - r - 6, y: b.y }];
  }
  if (Math.abs(b.x - a.x - COL) < 1) {
    return a.y === b.y ? [{ x: a.x + r, y: a.y }, { x: b.x - r - 6, y: b.y }]
      : [{ x: a.x + r, y: a.y }, { x: gapA, y: a.y }, { x: gapA, y: b.y }, { x: b.x - r - 6, y: b.y }];
  }
  const channel = Math.min(a.y, b.y) - r - 34 - lane;
  return [{ x: a.x + r, y: a.y }, { x: gapA, y: a.y }, { x: gapA, y: channel }, { x: gapB, y: channel }, { x: gapB, y: b.y }, { x: b.x - r - 6, y: b.y }];
}

/** The rail's drop into a module: straight down onto a module in the top row, else down the gap before it. */
export function railRoute(railY: number, p: Point, r: number, firstRow: boolean): Point[] {
  if (firstRow) return [{ x: p.x, y: railY }, { x: p.x, y: p.y - r - 6 }];
  const gap = p.x - COL / 2 + 8;
  return [{ x: gap, y: railY }, { x: gap, y: p.y - r - 18 }, { x: p.x, y: p.y - r - 18 }, { x: p.x, y: p.y - r - 6 }];
}
