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

export interface Island {
  members: string[];
  /** Its frame on the map, and the y of the lane its links run back along (absent when none does). */
  left: number; right: number; top: number; bottom: number;
  backY: number | null;
}

export interface FlowPlan {
  /** Laid down the screen: the plan before it was turned, which the lines are routed on. */
  upright?: FlowPlan;
  pos: Record<string, Point>;
  /** Modules every other one reads: drawn as the rail along the top. */
  rails: string[];
  /** `from>to` of the links that run back against the steps. */
  back: Set<string>;
  /** Column and row of each module, inside its island. */
  col: Record<string, number>;
  row: Record<string, number>;
  /** Groups of modules that hand records to each other; groups with nothing between them stand apart. */
  islands: Island[];
  islandOf: Record<string, number>;
  /** The y of the rail, and of the lowest lane links run back along. */
  railY: number;
  backY: number;
  /** Each attachment's module it is drawn under; absent when it serves none (the tray). */
  home: Record<string, string>;
  tray: string[];
}

/** One tone per island, the same on the map's frame and in the menu's group (static class names). */
export const ISLAND_TONES = [
  { frame: 'fill-sky-500 stroke-sky-500', bar: 'border-sky-500' },
  { frame: 'fill-emerald-500 stroke-emerald-500', bar: 'border-emerald-500' },
  { frame: 'fill-amber-500 stroke-amber-500', bar: 'border-amber-500' },
  { frame: 'fill-violet-500 stroke-violet-500', bar: 'border-violet-500' },
  { frame: 'fill-rose-500 stroke-rose-500', bar: 'border-rose-500' },
] as const;
export const islandTone = (i: number) => ISLAND_TONES[i % ISLAND_TONES.length];

/**
 * The modules in the groups the work makes (the map's islands), each group in step order; the
 * modules in no group (nothing handed to or from them, or the rail) come last on their own.
 */
export function moduleGroups(modules: string[], links: FlowLink[]): { island: number | null; members: string[] }[] {
  const plan = flowPlan(modules, links, []);
  const byStep = (a: string, b: string) => (plan.col[a] ?? 0) - (plan.col[b] ?? 0) || (plan.row[a] ?? 0) - (plan.row[b] ?? 0);
  const grouped = new Set<string>();
  const out: { island: number | null; members: string[] }[] = [];
  // Only modules really linked to each other (not just all fed by the rail) make a group.
  const own = links.filter(l => !plan.rails.includes(l.from) && !plan.rails.includes(l.to));
  plan.islands.forEach((isl, i) => {
    const ms = isl.members.filter(m => modules.includes(m) && !plan.rails.includes(m));
    for (const part of parts(ms, own)) {
      if (part.length < 2) continue;
      part.forEach(m => grouped.add(m));
      out.push({ island: i, members: [...part].sort(byStep) });
    }
  });
  const rest = modules.filter(m => !grouped.has(m));
  if (rest.length) out.push({ island: null, members: rest });
  return out;
}

export const COL = 232;
/** Half the width and height of a module's card. */
export const HW = 76;
export const HH = 32;
const ATTACH_GAP = 44;
const ISLAND_GAP = 90;

/**
 * The same plan runs across a wide screen and down a phone. It is laid with the steps along x; on a
 * phone it is laid with the phone's measures and every point is then turned over (x for y).
 */
interface Dims {
  /** Step to step along the work, and row to row beside it. */
  col: number; row: number;
  /** Half the card along the work, and beside it. */
  hw: number; hh: number;
  /** How many of what serves a module stand in one line. */
  perLine: number;
}
const ACROSS: Dims = { col: COL, row: 112, hw: HW, hh: HH, perLine: 4 };
const DOWN: Dims = { col: 124, row: 196, hw: HH, hh: HW, perLine: 2 };
const turned = (p: Point): Point => ({ x: p.y, y: p.x });

const key = (a: string, b: string) => `${a}>${b}`;

/** The connected parts of `ms` over `ls`, each in the order of `ms`. */
function parts(ms: string[], ls: FlowLink[]): string[][] {
  const near = new Map<string, string[]>(ms.map(m => [m, []]));
  for (const l of ls) if (near.has(l.from) && near.has(l.to)) { near.get(l.from)!.push(l.to); near.get(l.to)!.push(l.from); }
  const seen = new Set<string>();
  const out: string[][] = [];
  for (const m of ms) {
    if (seen.has(m)) continue;
    const got = new Set([m]);
    const stack = [m];
    seen.add(m);
    while (stack.length) for (const n of near.get(stack.pop()!)!) if (!seen.has(n)) { seen.add(n); got.add(n); stack.push(n); }
    out.push(ms.filter(x => got.has(x)));
  }
  return out;
}

/**
 * Islands (owner 2026-12-18: things with nothing to do with each other must not stand as one line or
 * one whole). Modules joined by links are one part; a part splits in two where one side only hands
 * records over to the other through one or two links and each side is a flow of its own (three or
 * more modules). Smallest hand-over first, then the evener split; repeated while a part splits.
 */
function islandsOf(ms: string[], ls: FlowLink[]): string[][] {
  const pairs = [...new Set(ls.map(l => [l.from, l.to].sort().join('|')))];
  const split = (part: string[]): string[][] => {
    if (part.length < 6) return [part];
    const inPart = new Set(part);
    const own = ls.filter(l => inPart.has(l.from) && inPart.has(l.to));
    const mine = pairs.filter(p => p.split('|').every(x => inPart.has(x)));
    let best: { sides: string[][]; size: number; even: number } | null = null;
    const tryCut = (cut: string[]) => {
      const cutSet = new Set(cut);
      const sides = parts(part, own.filter(l => !cutSet.has([l.from, l.to].sort().join('|'))));
      if (sides.length !== 2 || sides.some(s => s.length < 3)) return;
      const a = new Set(sides[0]);
      const across = own.filter(l => a.has(l.from) !== a.has(l.to));
      const oneWay = across.every(l => a.has(l.from)) || across.every(l => !a.has(l.from));
      if (!oneWay) return;
      const even = Math.min(sides[0].length, sides[1].length);
      if (!best || cut.length < best.size || (cut.length === best.size && even > best.even)) best = { sides, size: cut.length, even };
    };
    mine.forEach(p => tryCut([p]));
    if (!best) for (let i = 0; i < mine.length; i++) for (let j = i + 1; j < mine.length; j++) tryCut([mine[i], mine[j]]);
    if (!best) return [part];
    const { sides } = best as { sides: string[][] };
    // The side that hands over comes first.
    const a = new Set(sides[0]);
    const giverFirst = own.some(l => a.has(l.from) && !a.has(l.to)) ? sides : [sides[1], sides[0]];
    return giverFirst.flatMap(split);
  };
  return parts(ms, ls).flatMap(split);
}

/** Columns, rows and what runs back, for the modules of one island. */
function layIsland(ms: string[], flowLinks: FlowLink[], back: Set<string>) {
  const inIt = new Set(ms);
  const own = flowLinks.filter(l => inIt.has(l.from) && inIt.has(l.to));
  for (const l of own) if (l.feedback) back.add(key(l.from, l.to));
  const fwd = new Map<string, string[]>(ms.map(m => [m, []]));
  for (const l of own) if (!back.has(key(l.from, l.to))) fwd.get(l.from)!.push(l.to);
  const indeg = new Map<string, number>(ms.map(m => [m, 0]));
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
  for (const m of [...ms].sort((a, b) => indeg.get(a)! - indeg.get(b)! || ms.indexOf(a) - ms.indexOf(b))) if (!state.has(m)) visit(m);
  const ahead = own.filter(l => !back.has(key(l.from, l.to)));
  const preds = new Map<string, string[]>(ms.map(m => [m, []]));
  const succs = new Map<string, string[]>(ms.map(m => [m, []]));
  for (const l of ahead) { preds.get(l.to)!.push(l.from); succs.get(l.from)!.push(l.to); }

  // Columns: the longest way in from a start; a start that only feeds later steps moves up to them.
  const col: Record<string, number> = {};
  const colOf = (m: string): number => {
    if (col[m] !== undefined) return col[m];
    col[m] = 0;
    col[m] = Math.max(0, ...preds.get(m)!.map(p => colOf(p) + 1));
    return col[m];
  };
  ms.forEach(colOf);
  for (const m of ms) {
    if (preds.get(m)!.length === 0 && succs.get(m)!.length) col[m] = Math.max(col[m], Math.min(...succs.get(m)!.map(s => col[s])) - 1);
  }
  // Rows: in each column, ordered by where what feeds them stands, a few sweeps both ways.
  const cols = Math.max(0, ...ms.map(m => col[m]!)) + 1;
  const byCol: string[][] = Array.from({ length: cols }, () => []);
  for (const m of ms) byCol[col[m]!].push(m);
  const row: Record<string, number> = {};
  byCol.forEach(cs => cs.forEach((m, i) => { row[m] = i; }));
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
      scored.sort((a, b) => a.s - b.s || ms.indexOf(a.m) - ms.indexOf(b.m));
      byCol[c] = scored.map(x => x.m);
      byCol[c].forEach((m, i) => { row[m] = i; });
    }
  }
  return { col, row, loops: own.some(l => back.has(key(l.from, l.to))) };
}

export function flowPlan(modules: string[], links: FlowLink[], attachments: Attachment[], down = false): FlowPlan {
  if (!down) return layPlan(modules, links, attachments, ACROSS, false);
  const upright = layPlan(modules, links, attachments, DOWN, true);
  return {
    ...upright, upright,
    pos: Object.fromEntries(Object.entries(upright.pos).map(([id, p]) => [id, turned(p)])),
    islands: upright.islands.map(i => ({ ...i, left: i.top, right: i.bottom, top: i.left, bottom: i.right })),
  };
}

function layPlan(modules: string[], links: FlowLink[], attachments: Attachment[], d: Dims, down: boolean): FlowPlan {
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

  const groups = islandsOf(rest, flowLinks);
  const linked = groups.filter(g => g.length > 1);
  // Modules on no path of their own (only the rail feeds them) stand together, last.
  const alone = groups.filter(g => g.length === 1).flat();

  // What serves each module stands under it: under the first of its modules along the steps.
  const back = new Set<string>();
  const laid = linked.map(g => layIsland(g, flowLinks, back));
  const col: Record<string, number> = {};
  const row: Record<string, number> = {};
  laid.forEach(l => { Object.assign(col, l.col); Object.assign(row, l.row); });
  alone.forEach((m, i) => { col[m] = i; row[m] = 0; });
  const home: Record<string, string> = {};
  const tray: string[] = [];
  const under = new Map<string, string[]>();
  for (const a of attachments) {
    const hs = a.homes.filter(h => known.has(h));
    if (!hs.length) { tray.push(a.id); continue; }
    const h = [...hs].sort((x, y) => (col[x] ?? -1) - (col[y] ?? -1) || hs.indexOf(x) - hs.indexOf(y))[0];
    home[a.id] = h;
    under.set(h, [...(under.get(h) ?? []), a.id]);
  }
  const lines = (m: string) => Math.ceil((under.get(m)?.length ?? 0) / d.perLine);

  const pos: Record<string, Point> = {};
  const dock = (m: string) => {
    const p = pos[m];
    (under.get(m) ?? []).forEach((a, i, as) => {
      const line = Math.floor(i / d.perLine), inLine = Math.min(d.perLine, as.length - line * d.perLine);
      pos[a] = { x: p.x + ((i % d.perLine) - (inLine - 1) / 2) * 42, y: p.y + d.hh + 32 + line * ATTACH_GAP };
    });
  };
  // Islands stand one under the other, each with its own steps from the left and its own lane back.
  const islands: Island[] = [];
  const islandOf: Record<string, number> = {};
  let y = 0;
  // Down a phone the islands follow one another along the work instead, a step apart.
  let from = 0;
  const stack = (ms: string[], loops: boolean) => {
    if (down) { y = 0; for (const m of ms) col[m] = col[m]! + from; from = Math.max(...ms.map(m => col[m]!)) + 2; }
    const rows = Math.max(0, ...ms.map(m => row[m]!)) + 1;
    let ry = y;
    for (let r = 0; r < rows; r++) {
      const inRow = ms.filter(m => row[m] === r);
      for (const m of inRow) { pos[m] = { x: col[m]! * d.col, y: ry }; dock(m); }
      ry += (r < rows - 1 ? d.row : 0) + Math.max(0, ...inRow.map(lines)) * ATTACH_GAP;
    }
    const lowest = Math.max(...ms.map(m => pos[m].y + d.hh), ...ms.flatMap(m => (under.get(m) ?? []).map(a => pos[a].y + 16)));
    const backY = loops ? lowest + 22 : null;
    const xs = ms.map(m => pos[m].x);
    islands.push({ members: ms, left: Math.min(...xs) - d.hw - (backY === null ? 28 : 48), right: Math.max(...xs) + d.hw + (backY === null ? 28 : 48), top: y - d.hh - 40, bottom: (backY ?? lowest) + 32, backY });
    ms.forEach(m => { islandOf[m] = islands.length - 1; });
    y = (backY ?? lowest) + 32 + ISLAND_GAP - 34 + d.hh + 40;
  };
  linked.forEach((g, i) => stack(g, laid[i].loops));
  if (alone.length) stack(alone, false);

  const width = Math.max(0, ...rest.map(m => pos[m].x));
  const railY = down ? -(d.hh + 94) : -d.row * 0.8;
  rails.forEach((m, i) => { pos[m] = down ? { x: -d.col - i * 80, y: railY + d.hh - 14 } : { x: -d.col * 0.75, y: railY - i * 70 }; col[m] = -1; row[m] = -1; });
  const backY = Math.max(0, ...islands.map(i => i.backY ?? 0));
  const low = Math.max(0, ...islands.map(i => i.bottom), ...Object.values(pos).map(p => p.y));
  // Many in the tray wrap to the map's width.
  const perRow = down ? 3 : Math.max(1, Math.floor((width + 120) / 120));
  tray.forEach((a, i) => { pos[a] = down ? { x: width + d.col + Math.floor(i / perRow) * 90, y: (i % perRow) * 120 } : { x: (i % perRow) * 120, y: low + 100 + Math.floor(i / perRow) * 90 }; });
  return { pos, rails, back, col, row, islands, islandOf, railY, backY, home, tray };
}

/**
 * Every link between modules routed at once, so that no two share a stretch (owner 2026-12-18:
 * lines must not run over each other). Each link leaves its module at its own height and reaches
 * the next at its own height; each vertical stretch has its own lane in the gap between columns,
 * each stretch above a row or along the bottom its own track.
 */
export function flowRoutes(plan: FlowPlan, links: { from: string; to: string }[]): Map<string, Point[]> {
  if (!plan.upright) return route(plan, links, ACROSS);
  return new Map([...route(plan.upright, links, DOWN)].map(([key, pts]) => [key, pts.map(turned)]));
}

function route(plan: FlowPlan, links: { from: string; to: string }[], d: Dims): Map<string, Point[]> {
  const out = new Map<string, Point[]>();
  const P = (id: string) => plan.pos[id];
  const all = links.filter(l => P(l.from) && P(l.to) && l.from !== l.to);
  const ls = all.filter(l => !plan.rails.includes(l.from));
  const PORT = 11, LANE = 10, TRACK = 14;
  // Ports: what leaves one module spreads over its right side, what reaches one over its left, ordered by where the other end is.
  const ports = (key: 'from' | 'to', other: 'from' | 'to') => {
    const by = new Map<string, typeof ls>();
    for (const l of ls) by.set(l[key], [...(by.get(l[key]) ?? []), l]);
    const at = new Map<string, number>();
    for (const [, group] of by) {
      group.sort((a, b) => P(a[other]).y - P(b[other]).y || P(a[other]).x - P(b[other]).x);
      // A link to the next module in the same row runs straight through the middle; the others spread around it.
      const next = group.findIndex(straight);
      const mid = next >= 0 ? next : (group.length - 1) / 2;
      const step = Math.min(PORT, (d.hh * 1.5) / Math.max(1, group.length - 1));
      group.forEach((l, i) => at.set(`${l.from}>${l.to}`, (i - mid) * step));
    }
    return at;
  };
  const straight = (l: { from: string; to: string }) => P(l.from).y === P(l.to).y && Math.round((P(l.to).x - P(l.from).x) / d.col) === 1;
  const outY = ports('from', 'to'), inY = ports('to', 'from');
  // Ports in sit a little off the ports out, so a line into a module never lies on one leaving its neighbour.
  for (const [k, v] of inY) if (v !== 0) inY.set(k, v + 2.5);
  // Lanes in the gaps and tracks above rows and along the bottom, handed out in turn.
  const lanes = new Map<number, number>(), tracks = new Map<number, number>();
  const take = (m: Map<number, number>, k: number) => { const n = m.get(k) ?? 0; m.set(k, n + 1); return n; };
  const spread = (n: number) => (n % 2 ? -1 : 1) * Math.ceil(n / 2);
  const gapX = (g: number) => g * d.col + d.col / 2;
  const colOf = (id: string) => Math.round(P(id).x / d.col);
  const sorted = [...ls].sort((a, b) => colOf(a.from) - colOf(b.from) || P(a.from).y - P(b.from).y || colOf(a.to) - colOf(b.to));
  for (const l of sorted) {
    const key = `${l.from}>${l.to}`;
    const a = P(l.from), b = P(l.to);
    const ya = a.y + (outY.get(key) ?? 0), yb = b.y + (inY.get(key) ?? 0);
    const start = { x: a.x + d.hw, y: ya };
    const end = { x: b.x - d.hw - 3, y: yb };
    const ca = colOf(l.from), cb = colOf(l.to);
    const laneA = gapX(ca) + spread(take(lanes, ca)) * LANE;
    const ia = plan.islandOf[l.from], ib = plan.islandOf[l.to];
    if (ia !== ib && ia !== undefined && ib !== undefined) {
      // A hand-over between islands: out through its own lane, along the gap above the island it reaches, in.
      const laneB = gapX(cb - 1) + spread(take(lanes, cb - 1)) * LANE;
      const isl = plan.islands[Math.max(ia, ib)];
      const y = isl.top - 20 - take(tracks, 1000 + Math.max(ia, ib)) * TRACK;
      out.set(key, [start, { x: laneA, y: ya }, { x: laneA, y }, { x: laneB, y }, { x: laneB, y: yb }, end]);
    } else if (plan.back.has(key) || cb <= ca) {
      const laneB = gapX(cb - 1) + spread(take(lanes, cb - 1)) * LANE;
      const isl = ia !== undefined ? plan.islands[ia] : undefined;
      const y = (isl?.backY ?? plan.backY) + take(tracks, -1 - (ia ?? 0)) * TRACK;
      out.set(key, [start, { x: laneA, y: ya }, { x: laneA, y }, { x: laneB, y }, { x: laneB, y: yb }, end]);
    } else if (cb === ca + 1) {
      out.set(key, Math.abs(ya - yb) < 4 ? [start, { x: end.x, y: ya }] : [start, { x: laneA, y: ya }, { x: laneA, y: yb }, end]);
    } else {
      const laneB = gapX(cb - 1) + spread(take(lanes, cb - 1)) * LANE;
      const top = Math.min(a.y, b.y);
      const y = top - d.hh - 18 - take(tracks, Math.round(top)) * TRACK;
      out.set(key, [start, { x: laneA, y: ya }, { x: laneA, y }, { x: laneB, y }, { x: laneB, y: yb }, end]);
    }
  }
  // The rail's drops: straight down onto the top row, else down a lane of its own before the module.
  for (const l of all.filter(x => plan.rails.includes(x.from))) {
    const b = P(l.to), cb = colOf(l.to);
    if (plan.row[l.to] === 0 && (d === DOWN || plan.islandOf[l.to] === 0)) { out.set(`${l.from}>${l.to}`, [{ x: b.x, y: plan.railY }, { x: b.x, y: b.y - d.hh - 4 }]); continue; }
    // Into an island further down, the drop falls straight from the rail's box, so it crosses no other island.
    const lower = d === ACROSS && (plan.islandOf[l.to] ?? 0) > 0;
    const rail = P(l.from);
    const lane = lower ? rail.x + spread(take(lanes, -1000)) * LANE : gapX(cb - 1) + spread(take(lanes, cb - 1)) * LANE;
    const y = b.y - d.hh - 16 - (lower ? take(tracks, 2000 + plan.islandOf[l.to]) * TRACK : 0);
    out.set(`${l.from}>${l.to}`, [{ x: lane, y: lower ? rail.y + d.hh : plan.railY }, { x: lane, y }, { x: b.x, y }, { x: b.x, y: b.y - d.hh - 4 }]);
  }
  return out;
}
