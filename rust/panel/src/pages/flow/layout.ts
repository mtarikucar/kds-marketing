/** Where each box sits on the map (owner request 2026-12-11: a graph with the knowledge base in
 * the middle, not a pipeline). The centre is fixed; the rest are rings by how far they are from
 * it, then settled by a few hundred steps of a spring model: linked boxes pull together, every
 * pair pushes apart. Pure and deterministic, so it can be tested. */
export interface LayoutEdge { from: string; to: string }
export interface Point { x: number; y: number }

export const edgeKey = (e: LayoutEdge) => `${e.from}>${e.to}`;

const RING = 170;

export function graphLayout(ids: string[], edges: LayoutEdge[], center: string | null, short: Set<string> = new Set()): Record<string, Point> {
  const known = new Set(ids);
  const es = edges.filter(e => known.has(e.from) && known.has(e.to) && e.from !== e.to);
  const near = new Map<string, Set<string>>(ids.map(id => [id, new Set()]));
  for (const e of es) { near.get(e.from)!.add(e.to); near.get(e.to)!.add(e.from); }
  const mid = center && known.has(center) ? center
    : [...ids].sort((a, b) => near.get(b)!.size - near.get(a)!.size || ids.indexOf(a) - ids.indexOf(b))[0] ?? null;
  const at: Record<string, Point> = {};
  if (!mid) return at;
  // Rings by distance from the centre; what is not reached goes on the outermost.
  const ring = new Map<string, number>([[mid, 0]]);
  const queue = [mid];
  while (queue.length) {
    const v = queue.shift()!;
    for (const w of near.get(v)!) if (!ring.has(w)) { ring.set(w, ring.get(v)! + 1); queue.push(w); }
  }
  const far = Math.max(0, ...ring.values()) + 1;
  for (const id of ids) if (!ring.has(id)) ring.set(id, far);
  at[mid] = { x: 0, y: 0 };
  const angle = new Map<string, number>([[mid, 0]]);
  for (let r = 1; r <= far; r++) {
    const here = ids.filter(id => ring.get(id) === r);
    const wanted = (id: string) => {
      const inner = [...near.get(id)!].filter(n => angle.has(n) && ring.get(n)! < r);
      if (!inner.length) return Number.POSITIVE_INFINITY;
      const sx = inner.reduce((s, n) => s + Math.cos(angle.get(n)!), 0), sy = inner.reduce((s, n) => s + Math.sin(angle.get(n)!), 0);
      return Math.atan2(sy, sx);
    };
    here.sort((a, b) => wanted(a) - wanted(b) || ids.indexOf(a) - ids.indexOf(b));
    here.forEach((id, i) => {
      const a = -Math.PI / 2 + (2 * Math.PI * i) / Math.max(1, here.length) + (r % 2 ? 0 : Math.PI / Math.max(2, here.length));
      angle.set(id, a);
      at[id] = { x: Math.cos(a) * RING * r, y: Math.sin(a) * RING * r };
    });
  }
  // Settle: springs along the links, every pair pushing apart, the centre held.
  const list = ids.filter(id => at[id]);
  const len = (e: LayoutEdge) => (short.has(e.from) || short.has(e.to) ? 90 : 160);
  let temp = 40;
  for (let step = 0; step < 300; step++) {
    const move = new Map<string, Point>(list.map(id => [id, { x: 0, y: 0 }]));
    for (let i = 0; i < list.length; i++) {
      for (let j = i + 1; j < list.length; j++) {
        const a = at[list[i]], b = at[list[j]];
        let dx = a.x - b.x, dy = a.y - b.y;
        let d = Math.hypot(dx, dy);
        if (d < 0.01) { dx = (i - j) || 1; dy = 1; d = Math.hypot(dx, dy); }
        const f = (110 * 110) / d;
        const ma = move.get(list[i])!, mb = move.get(list[j])!;
        ma.x += (dx / d) * f; ma.y += (dy / d) * f;
        mb.x -= (dx / d) * f; mb.y -= (dy / d) * f;
      }
    }
    for (const e of es) {
      const a = at[e.from], b = at[e.to];
      const dx = b.x - a.x, dy = b.y - a.y, d = Math.max(0.01, Math.hypot(dx, dy));
      const f = ((d - len(e)) * 0.6);
      const ma = move.get(e.from)!, mb = move.get(e.to)!;
      ma.x += (dx / d) * f; ma.y += (dy / d) * f;
      mb.x -= (dx / d) * f; mb.y -= (dy / d) * f;
    }
    for (const id of list) {
      if (id === mid) continue;
      const m = move.get(id)!;
      // A pull to the middle keeps what hangs loose from drifting off.
      m.x -= at[id].x * 0.05; m.y -= at[id].y * 0.05;
      const d = Math.hypot(m.x, m.y);
      if (d > 0) { const s = Math.min(d, temp) / d; at[id] = { x: at[id].x + m.x * s, y: at[id].y + m.y * s }; }
    }
    temp = Math.max(1, temp * 0.985);
  }
  return at;
}
