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
 * Every link between modules routed at once, so that no two share a stretch (owner 2026-12-18:
 * lines must not run over each other). Each link leaves its module at its own height and reaches
 * the next at its own height; each vertical stretch has its own lane in the gap between columns,
 * each stretch above a row or along the bottom its own track.
 */
export function flowRoutes(plan: FlowPlan, links: { from: string; to: string }[], r: number): Map<string, Point[]> {
  const out = new Map<string, Point[]>();
  const P = (id: string) => plan.pos[id];
  const all = links.filter(l => P(l.from) && P(l.to) && l.from !== l.to);
  const ls = all.filter(l => !plan.rails.includes(l.from));
  const PORT = 9, LANE = 10, TRACK = 10;
  // Ports: what leaves one module spreads over its right side, what reaches one over its left, ordered by where the other end is.
  const ports = (key: 'from' | 'to', other: 'from' | 'to') => {
    const by = new Map<string, typeof ls>();
    for (const l of ls) by.set(l[key], [...(by.get(l[key]) ?? []), l]);
    const at = new Map<string, number>();
    for (const [, group] of by) {
      group.sort((a, b) => P(a[other]).y - P(b[other]).y || P(a[other]).x - P(b[other]).x);
      group.forEach((l, i) => at.set(`${l.from}>${l.to}`, (i - (group.length - 1) / 2) * Math.min(PORT, (r * 1.4) / Math.max(1, group.length - 1))));
    }
    return at;
  };
  const outY = ports('from', 'to'), inY = ports('to', 'from');
  // Ports in sit a little off the ports out, so a line into a module never lies on one leaving its neighbour.
  for (const [k, v] of inY) inY.set(k, v + 2.5);
  // Lanes in the gaps and tracks above rows and along the bottom, handed out in turn.
  const lanes = new Map<number, number>(), tracks = new Map<number, number>();
  const take = (m: Map<number, number>, k: number) => { const n = m.get(k) ?? 0; m.set(k, n + 1); return n; };
  const spread = (n: number) => (n % 2 ? -1 : 1) * Math.ceil(n / 2);
  const gapX = (g: number) => g * COL + COL / 2;
  const colOf = (id: string) => Math.round(P(id).x / COL);
  const sorted = [...ls].sort((a, b) => colOf(a.from) - colOf(b.from) || P(a.from).y - P(b.from).y || colOf(a.to) - colOf(b.to));
  for (const l of sorted) {
    const key = `${l.from}>${l.to}`;
    const a = P(l.from), b = P(l.to);
    const ya = a.y + (outY.get(key) ?? 0), yb = b.y + (inY.get(key) ?? 0);
    const start = { x: a.x + Math.sqrt(Math.max(0, r * r - (ya - a.y) ** 2)), y: ya };
    const end = { x: b.x - Math.sqrt(Math.max(0, r * r - (yb - b.y) ** 2)) - 6, y: yb };
    const ca = colOf(l.from), cb = colOf(l.to);
    const laneA = gapX(ca) + spread(take(lanes, ca)) * LANE;
    if (plan.back.has(key) || cb <= ca) {
      const laneB = gapX(cb - 1) + spread(take(lanes, cb - 1)) * LANE;
      const y = plan.backY + take(tracks, -1) * TRACK;
      out.set(key, [start, { x: laneA, y: ya }, { x: laneA, y }, { x: laneB, y }, { x: laneB, y: yb }, end]);
    } else if (cb === ca + 1) {
      out.set(key, Math.abs(ya - yb) < 4 ? [start, { x: end.x, y: ya }] : [start, { x: laneA, y: ya }, { x: laneA, y: yb }, end]);
    } else {
      const laneB = gapX(cb - 1) + spread(take(lanes, cb - 1)) * LANE;
      const top = Math.min(a.y, b.y);
      const y = top - r - 30 - take(tracks, Math.round(top)) * TRACK;
      out.set(key, [start, { x: laneA, y: ya }, { x: laneA, y }, { x: laneB, y }, { x: laneB, y: yb }, end]);
    }
  }
  // The rail's drops: straight down onto the top row, else down a lane of its own before the module.
  for (const l of all.filter(x => plan.rails.includes(x.from))) {
    const b = P(l.to), cb = colOf(l.to);
    if (plan.row[l.to] === 0) { out.set(`${l.from}>${l.to}`, [{ x: b.x, y: plan.railY }, { x: b.x, y: b.y - r - 6 }]); continue; }
    const lane = gapX(cb - 1) + spread(take(lanes, cb - 1)) * LANE;
    const y = b.y - r - 16;
    out.set(`${l.from}>${l.to}`, [{ x: lane, y: plan.railY }, { x: lane, y }, { x: b.x, y }, { x: b.x, y: b.y - r - 6 }]);
  }
  return out;
}
