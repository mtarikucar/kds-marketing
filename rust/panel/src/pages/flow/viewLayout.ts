/** Where the modules of one line of work stand, left to right, and the lines between them. */
export interface ViewLink { from: string; to: string; kinds: string[]; moved: number | null; waiting: number | null; feedback: boolean }
export interface Placed { id: string; col: number; x: number; y: number }
export interface Drawn extends ViewLink { /** The way of the line. */ d: string; /** Its end, where the arrow stands. */ end: { x: number; y: number }; /** Where its words stand. */ label: { x: number; y: number }; /** Another line ends beside it: its words take one row. */ tight: boolean }
export interface ViewPlan { boxes: Placed[]; lines: Drawn[]; width: number; height: number }

export const BOX_W = 156;
export const BOX_H = 88;
const GAP_X = 112;
const GAP_Y = 28;
/** Room beside the first and the last boxes for the lines that go round. */
const EDGE = 28;
const LANE = 22;

/**
 * A module stands one column after the last one that feeds it. A line to the next column goes
 * straight; one that skips a column or goes back runs below the boxes, so no line crosses one.
 * A line nothing went along is drawn only at a module nothing else would join to the others.
 */
export function viewPlan(ids: string[], links: ViewLink[]): ViewPlan {
  const inside = links.filter(l => l.from !== l.to && ids.includes(l.from) && ids.includes(l.to));
  const live = inside.filter(l => (l.moved ?? 0) > 0);
  const joined = new Set(live.flatMap(l => [l.from, l.to]));
  const on = inside.filter(l => live.includes(l) || !joined.has(l.from) || !joined.has(l.to));
  const back = new Set<ViewLink>();
  const state = new Map<string, 'open' | 'done'>();
  const visit = (id: string) => {
    state.set(id, 'open');
    for (const l of on.filter(x => x.from === id)) {
      const s = state.get(l.to);
      if (s === 'open') back.add(l);
      else if (!s) visit(l.to);
    }
    state.set(id, 'done');
  };
  // First what nothing feeds; in work that goes round, then what only a report of the results feeds.
  const fed = (i: string, by: (l: ViewLink) => boolean) => on.some(l => l.to === i && by(l));
  const reports = (i: string) => fed(i, l => l.feedback) && !fed(i, l => !l.feedback);
  for (const id of [...ids.filter(i => !fed(i, () => true)), ...ids.filter(i => !fed(i, l => !reports(l.from))), ...ids]) if (!state.has(id)) visit(id);
  const forward = on.filter(l => !back.has(l));
  const col = new Map<string, number>();
  const colOf = (id: string): number => {
    const known = col.get(id);
    if (known !== undefined) return known;
    const c = Math.max(-1, ...forward.filter(l => l.to === id).map(l => colOf(l.from))) + 1;
    col.set(id, c);
    return c;
  };
  ids.forEach(colOf);

  const cols: string[][] = [];
  for (const id of ids) (cols[col.get(id)!] ??= []).push(id);
  const tall = Math.max(...cols.map(c => c.length), 0) * (BOX_H + GAP_Y) - GAP_Y;
  const boxes = cols.flatMap((c, i) => c.map((id, j) => ({
    id, col: i, x: EDGE + i * (BOX_W + GAP_X), y: (tall - (c.length * (BOX_H + GAP_Y) - GAP_Y)) / 2 + j * (BOX_H + GAP_Y),
  })));
  const at = new Map(boxes.map(b => [b.id, b]));
  const straight = (l: ViewLink) => !back.has(l) && col.get(l.to) === col.get(l.from)! + 1;
  const round = on.filter(l => !straight(l));
  const lines = on.map(l => {
    const a = at.get(l.from)!, b = at.get(l.to)!;
    const into = on.filter(x => x.to === l.to).sort((p, q) => Number(straight(q)) - Number(straight(p)) || at.get(p.from)!.y - at.get(q.from)!.y);
    const step = Math.min(24, BOX_H / (into.length + 1));
    const y2 = b.y + BOX_H / 2 + (into.indexOf(l) - (into.length - 1) / 2) * step;
    const x1 = a.x + BOX_W, y1 = a.y + BOX_H / 2, x2 = b.x;
    // Each box of a column turns its lines on its own upright, so two never run into one.
    const turn = x1 + 10 + (cols[a.col]!.indexOf(a.id) % 4) * 6;
    const end = { x: x2, y: y2 }, tight = into.length > 1;
    if (straight(l)) return { ...l, end, tight, d: y1 === y2 ? `M${x1},${y1} H${x2 - 7}` : `M${x1},${y1} H${turn} V${y2} H${x2 - 7}`, label: { x: (x1 + 30 + x2) / 2, y: y2 } };
    const lane = tall + LANE * (round.indexOf(l) + 1);
    const rise = x2 - 12 - (round.indexOf(l) % 3) * 5;
    return { ...l, end, tight: true, d: `M${x1},${y1} H${turn} V${lane} H${rise} V${y2} H${x2 - 7}`, label: { x: (turn + rise) / 2, y: lane } };
  });
  return { boxes, lines, width: Math.max(0, cols.length * (BOX_W + GAP_X) - GAP_X) + 2 * EDGE, height: tall + (round.length ? LANE * (round.length + 1) : 0) };
}
