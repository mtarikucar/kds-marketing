import { modelParts, type GraphKind, type StudioNode } from '@/api/postsStudio';

// The canvas's layout (design 2026-11-29 §11.3, D32): the server gives every node a logical grid
// place (`column`, `lane`); the panel only turns it into pixels at fixed sizes, transposed on a
// phone so the flow runs downward, and draws the edges from the node keys. Pure, so the tests
// check the pixels and the edges without measuring anything.

export type FlowType = 'stage' | 'model' | 'publish';
export type Orientation = 'desk' | 'phone';
export type Side = 'top' | 'right' | 'bottom' | 'left';

/** Fixed node sizes (the mockup's `Hat.dc.html`): a stage or a post 184×72, a model 184×56. */
export const NODE_SIZE: Record<FlowType, { width: number; height: number }> = {
  stage: { width: 184, height: 72 },
  publish: { width: 184, height: 72 },
  model: { width: 184, height: 56 },
};

/** Desk: `x = column × 240`, `y = lane × 80` (§11.3). */
export const DESK = { column: 240, lane: 80 } as const;
/** Phone: columns become rows, branches sit side by side. */
export const PHONE = { row: 120, lane: 100, gap: 48 } as const;
/** Two model sub-nodes of one stage stack this far apart. */
const MODEL_STACK = NODE_SIZE.model.height + 12;

export const flowType = (node: Pick<StudioNode, 'key'>): FlowType =>
  node.key === 'model' ? 'model' : node.key === 'publish' ? 'publish' : 'stage';

export interface HandleSpec {
  id: 'in' | 'out' | 'model';
  type: 'source' | 'target';
  position: Side;
  x: number;
  y: number;
  width: number;
  height: number;
}

export interface Placed {
  id: string;
  type: FlowType;
  x: number;
  y: number;
  width: number;
  height: number;
  handles: HandleSpec[];
  node: StudioNode;
}

/** A 1×1 handle on `side` of a `width`×`height` box, where the edge meets it. */
function handleAt(id: HandleSpec['id'], type: HandleSpec['type'], side: Side, width: number, height: number): HandleSpec {
  const x = side === 'left' ? 0 : side === 'right' ? width - 1 : width / 2 - 0.5;
  const y = side === 'top' ? 0 : side === 'bottom' ? height - 1 : height / 2 - 0.5;
  return { id, type, position: side, x, y, width: 1, height: 1 };
}

/**
 * Where the edges meet a node: on a desk the flow enters on the left and leaves on the right, a
 * model hangs below its stage; on a phone the flow enters at the top and leaves at the bottom, a
 * model sits to the right of its stage.
 */
export function handlesOf(type: FlowType, orientation: Orientation): HandleSpec[] {
  const { width, height } = NODE_SIZE[type];
  const desk = orientation === 'desk';
  if (type === 'model') return [handleAt('out', 'source', desk ? 'top' : 'left', width, height)];
  const handles = [handleAt('in', 'target', desk ? 'left' : 'top', width, height)];
  if (type === 'stage') {
    handles.push(handleAt('out', 'source', desk ? 'right' : 'bottom', width, height));
    handles.push(handleAt('model', 'target', desk ? 'bottom' : 'right', width, height));
  }
  return handles;
}

/**
 * Where each model sub-node stands among its stage's models: the server puts a stage's first model
 * on the stage's lane + 2 and each further one a lane lower (§10.7); two on the very same place
 * (an older server) stack too. On a desk the lanes already part them; on a phone, where lanes
 * become columns, they stack under each other beside their stage.
 */
function modelSlots(nodes: readonly StudioNode[]): Map<string, { lane: number; index: number }> {
  const lanes = new Map(nodes.map((n) => [n.id, n.lane]));
  const seen = new Map<string, number>();
  const out = new Map<string, { lane: number; index: number }>();
  for (const n of nodes) {
    if (n.key !== 'model') continue;
    const stage = modelParts(n.id)?.stage;
    const stageLane = stage ? lanes.get(stage) ?? 0 : 0;
    const at = `${n.column}:${n.lane}`;
    const repeat = seen.get(at) ?? 0;
    seen.set(at, repeat + 1);
    out.set(n.id, { lane: stageLane + 2, index: Math.max(0, n.lane - stageLane - 2) + repeat });
  }
  return out;
}

/**
 * The pixels of every node. On a phone each grid column is a row as tall as what stands in it
 * (a stage with three models needs more than one), so the page scrolls downward and nothing
 * overlaps.
 */
export function placeNodes(nodes: readonly StudioNode[], orientation: Orientation): Placed[] {
  const slots = modelSlots(nodes);
  if (orientation === 'desk') {
    // Two models the server put on one place stack; otherwise their lanes part them.
    const repeats = new Map<string, number>();
    return nodes.map((node) => {
      const type = flowType(node);
      let k = 0;
      if (node.key === 'model') {
        const at = `${node.column}:${node.lane}`;
        k = repeats.get(at) ?? 0;
        repeats.set(at, k + 1);
      }
      return {
        id: node.id,
        type,
        x: node.column * DESK.column,
        y: node.lane * DESK.lane + k * MODEL_STACK,
        ...NODE_SIZE[type],
        handles: handlesOf(type, orientation),
        node,
      };
    });
  }
  // Each row's height: a stage's, or its stacked models' when taller.
  const columns = [...new Set(nodes.map((n) => n.column))].sort((a, b) => a - b);
  const rowHeight = new Map<number, number>();
  for (const c of columns) {
    const stacked = Math.max(0, ...nodes.filter((n) => n.column === c && n.key === 'model').map((n) => (slots.get(n.id)?.index ?? 0) + 1));
    const tallest = stacked * MODEL_STACK - 12;
    rowHeight.set(c, Math.max(PHONE.row - PHONE.gap, tallest) + PHONE.gap);
  }
  const rowTop = new Map<number, number>();
  let top = 0;
  for (const c of columns) {
    rowTop.set(c, top);
    top += rowHeight.get(c)!;
  }
  return nodes.map((node) => {
    const type = flowType(node);
    const slot = slots.get(node.id);
    return {
      id: node.id,
      type,
      x: (slot?.lane ?? node.lane) * PHONE.lane,
      y: rowTop.get(node.column)! + (slot?.index ?? 0) * MODEL_STACK,
      ...NODE_SIZE[type],
      handles: handlesOf(type, orientation),
      node,
    };
  });
}

/** The pixel box around every placed node. */
export function bounds(placed: readonly Placed[]): { x: number; y: number; width: number; height: number } {
  if (!placed.length) return { x: 0, y: 0, width: 0, height: 0 };
  const minX = Math.min(...placed.map((p) => p.x));
  const minY = Math.min(...placed.map((p) => p.y));
  const maxX = Math.max(...placed.map((p) => p.x + p.width));
  const maxY = Math.max(...placed.map((p) => p.y + p.height));
  return { x: minX, y: minY, width: maxX - minX, height: maxY - minY };
}

export interface FlowEdge {
  id: string;
  source: string;
  target: string;
  sourceHandle: 'out';
  targetHandle: 'in' | 'model';
  /** A model's link to its stage (§2.1: dashed, no arrow). */
  dashed: boolean;
}

/** The main line's order of each kind (§2.1, §2.2, §2.4); legacy productions hold a subset. */
export const MAIN_ORDER: Record<GraphKind, readonly string[]> = {
  video: ['source', 'idea', 'script', 'material', 'edit', 'voice', 'cover'],
  photo: ['source', 'idea', 'material', 'image', 'text'],
  undecided: ['source', 'idea', 'undecided'],
};

const edge = (source: string, target: string, targetHandle: FlowEdge['targetHandle'] = 'in', dashed = false): FlowEdge => ({
  id: `${source}->${target}`,
  source,
  target,
  sourceHandle: 'out',
  targetHandle,
  dashed,
});

/**
 * The edges (§2.1, §2.2): the main line in pipeline order, the last main node to each format
 * branch, each branch to the posts of its aspect (by aspect; a legacy branch by lane), each model
 * to its stage. A production without branches links its posts to the main line's end.
 */
export function edgesOf(nodes: readonly StudioNode[], kind: GraphKind): FlowEdge[] {
  const order = MAIN_ORDER[kind];
  const main = nodes
    .filter((n) => n.key !== 'versions' && n.key !== 'publish' && n.key !== 'model')
    .sort((a, b) => a.column - b.column || order.indexOf(a.key) - order.indexOf(b.key));
  const out: FlowEdge[] = [];
  for (let i = 1; i < main.length; i += 1) out.push(edge(main[i - 1].id, main[i].id));
  const last = main.at(-1);
  const versions = nodes.filter((n) => n.key === 'versions');
  if (last) for (const v of versions) out.push(edge(last.id, v.id));
  for (const p of nodes.filter((n) => n.key === 'publish')) {
    const from = (p.aspect && versions.find((v) => v.aspect === p.aspect))
      ?? versions.find((v) => v.lane === p.lane)
      ?? [...versions].sort((a, b) => Math.abs(a.lane - p.lane) - Math.abs(b.lane - p.lane))[0]
      ?? last;
    if (from) out.push(edge(from.id, p.id));
  }
  const ids = new Set(nodes.map((n) => n.id));
  for (const m of nodes.filter((n) => n.key === 'model')) {
    const stage = modelParts(m.id)?.stage;
    if (stage && ids.has(stage)) out.push(edge(m.id, stage, 'model', true));
  }
  return out;
}

/** The nodes in reading order (the main line, then the branches top to bottom, then the models). */
export function readingOrder(nodes: readonly StudioNode[]): StudioNode[] {
  const rank = (n: StudioNode) => (n.key === 'model' ? 1 : 0);
  return [...nodes].sort((a, b) => rank(a) - rank(b) || a.column - b.column || a.lane - b.lane);
}
