/** Where each module sits on the map: columns follow the flow (a producer left of what it feeds),
 * rows keep a column's modules near what feeds them. Pure, so it can be tested. */
export interface LayoutEdge { from: string; to: string }
export interface Placed { col: number; row: number }
export interface Layout { at: Record<string, Placed>; cols: number; rows: number; back: Set<string> }

export const edgeKey = (e: LayoutEdge) => `${e.from}>${e.to}`;

export function layout(ids: string[], edges: LayoutEdge[]): Layout {
  const known = new Set(ids);
  const es = edges.filter(e => known.has(e.from) && known.has(e.to) && e.from !== e.to);
  const out = new Map<string, string[]>(ids.map(id => [id, []]));
  const inc = new Map<string, string[]>(ids.map(id => [id, []]));
  for (const e of es) { out.get(e.from)!.push(e.to); inc.get(e.to)!.push(e.from); }
  // Back edges: the ones a depth-first walk from the sources finds pointing at a module still open.
  const back = new Set<string>();
  const state = new Map<string, 1 | 2>();
  const visit = (v: string) => {
    state.set(v, 1);
    for (const w of out.get(v)!) {
      const s = state.get(w);
      if (s === 1) back.add(edgeKey({ from: v, to: w }));
      else if (!s) visit(w);
    }
    state.set(v, 2);
  };
  const sources = ids.filter(id => inc.get(id)!.length === 0);
  for (const id of [...sources, ...ids]) if (!state.get(id)) visit(id);
  // Longest path over what is left: a module one column right of its furthest feeder.
  const col = new Map<string, number>(ids.map(id => [id, 0]));
  const forward = es.filter(e => !back.has(edgeKey(e)));
  const indeg = new Map<string, number>(ids.map(id => [id, 0]));
  for (const e of forward) indeg.set(e.to, indeg.get(e.to)! + 1);
  const queue = ids.filter(id => indeg.get(id) === 0);
  while (queue.length) {
    const v = queue.shift()!;
    for (const e of forward.filter(f => f.from === v)) {
      col.set(e.to, Math.max(col.get(e.to)!, col.get(v)! + 1));
      indeg.set(e.to, indeg.get(e.to)! - 1);
      if (indeg.get(e.to) === 0) queue.push(e.to);
    }
  }
  const cols = ids.length ? Math.max(...col.values()) + 1 : 0;
  const at: Record<string, Placed> = {};
  let rows = 0;
  for (let c = 0; c < cols; c++) {
    const here = ids.filter(id => col.get(id) === c);
    const order = ids.indexOf.bind(ids);
    const center = (id: string) => {
      const feeders = inc.get(id)!.filter(f => at[f]);
      return feeders.length ? feeders.reduce((sum, f) => sum + at[f].row, 0) / feeders.length : Number.POSITIVE_INFINITY;
    };
    here.sort((a, b) => center(a) - center(b) || order(a) - order(b));
    here.forEach((id, row) => { at[id] = { col: c, row }; });
    rows = Math.max(rows, here.length);
  }
  return { at, cols, rows, back };
}
