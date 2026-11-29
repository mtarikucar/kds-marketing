import { useEffect, useMemo, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { MarkerType, Panel, Position, ReactFlow, ReactFlowProvider, useReactFlow, type Edge } from '@xyflow/react';
import '@xyflow/react/dist/base.css';
import { Maximize, Minus, Plus } from 'lucide-react';
import type { PostRow } from '@/api/postsPage';
import type { GraphKind, NodeStatus, StudioNode } from '@/api/postsStudio';
import { IconButton } from '@/components/ui';
import { statusWord as rowStatusWord } from '../words';
import { bounds, edgesOf, placeNodes, readingOrder, type Orientation, type Placed, type Side } from './layout';
import { NODE_TYPES, type FlowNode } from './nodes';
import { jobKindWord, nodeName, statusTone, statusWord } from './words';

// The pipeline canvas (design 2026-11-29 §11.3, D33): `@xyflow/react`, read only, fixed node sizes
// from the server's grid, edges of straight segments with arrows (a branch bends at right angles,
// as in the owner's mockup; a model's link is dashed, without one), zoom 0.4–1.5, no minimap.
// A desk sees the whole line at a glance: on open, and whenever the canvas changes width (the
// node panel opening or closing), the line is fitted whole, no smaller than a readable zoom; a line
// too long for that starts at its first node not done, the rest a pan away ("Hepsini göster" fits
// it all at any size). An opened node comes into view, the line moving no more than it must. The
// canvas is as tall as the line at its zoom. On a phone the grid is transposed and the canvas is
// as tall as the flow, so the page itself scrolls downward and nothing traps a finger.

const POSITION: Record<Side, Position> = { top: Position.Top, right: Position.Right, bottom: Position.Bottom, left: Position.Left };
const PAD = 24;
/** A phone's margin: its narrow canvas keeps every pixel for the line. */
const PHONE_PAD = 12;
/** Room under a desk's line for the zoom buttons. */
const BUTTONS = 56;
/** How long the view takes to move. */
const MOVE_MS = 200;
/** Below this zoom a node's words are too small to read: a long line starts somewhere instead. */
export const READABLE_ZOOM = 0.6;

type Box = { x: number; y: number; width: number; height: number };
export interface View { x: number; y: number; zoom: number }

const DONE: ReadonlySet<NodeStatus> = new Set(['done_agent', 'done_person', 'skipped']);

/** Where a line too long to show whole starts: its first node not done (in the line's order), else its first. */
export function startOf(placed: readonly Placed[]): Placed | undefined {
  const line = placed.filter((p) => p.type !== 'model').sort((a, b) => a.x - b.x || a.y - b.y);
  return line.find((p) => !DONE.has(p.node.status)) ?? line[0];
}

/** The zoom a desk shows its line at in a canvas `width` wide: whole when that is readable. */
export function deskZoom(box: Box, width: number): number {
  return Math.max(READABLE_ZOOM, Math.min(1, (width - 2 * PAD) / Math.max(1, box.width)));
}

/** A desk canvas's height: the line at its zoom, with room for the buttons, within bounds. */
export function deskHeight(box: Box, width: number): number {
  return Math.min(560, Math.max(240, Math.ceil(box.height * deskZoom(box, width) + 2 * PAD + BUTTONS)));
}

/**
 * A desk's view of the line (`box`) in a `width`×`height` canvas: the whole line, centred, when
 * it fits at a readable zoom; else, at that zoom, from `startX` (the first node not done), never
 * past either end of the line.
 */
export function fitLine(box: Box, width: number, height: number, startX = box.x): View {
  const roomW = width - 2 * PAD;
  const roomH = height - PAD - BUTTONS;
  const fit = Math.min(1, roomW / Math.max(1, box.width), roomH / Math.max(1, box.height));
  const zoom = Math.max(READABLE_ZOOM, fit);
  let x: number;
  if (box.width * zoom <= roomW) x = (width - box.width * zoom) / 2 - box.x * zoom;
  else {
    const first = PAD - box.x * zoom;
    const last = width - PAD - (box.x + box.width) * zoom;
    x = Math.min(first, Math.max(last, PAD - startX * zoom));
  }
  const y = box.height * zoom <= roomH ? PAD + (roomH - box.height * zoom) / 2 - box.y * zoom : PAD - box.y * zoom;
  return { x, y, zoom };
}

/** `view` moved no more than it must for `rect` (flow pixels) to stand inside the canvas. */
export function reveal(view: View, rect: Box, width: number, height: number): View {
  const shift = (start: number, size: number, from: number, to: number) => {
    const a = start * view.zoom;
    const b = (start + size) * view.zoom;
    if (a < from) return from - a;
    if (b > to) return Math.max(from - a, to - b);
    return 0;
  };
  return {
    x: view.x + shift(rect.x + view.x / view.zoom, rect.width, PAD, width - PAD),
    y: view.y + shift(rect.y + view.y / view.zoom, rect.height, PAD, height - PAD),
    zoom: view.zoom,
  };
}


/** A delivered post's pill is its row's (§3.3) where the table read the row. */
function pillOf(t: ReturnType<typeof useTranslation>['t'], node: StudioNode, row: PostRow | undefined): string {
  return node.key === 'publish' && row ? rowStatusWord(t, row) : statusWord(t, node);
}

/** The canvas's width, followed as the window changes (the page's own width before it is measured). */
function useWidth() {
  const ref = useRef<HTMLDivElement>(null);
  const [width, setWidth] = useState(() => (typeof window !== 'undefined' ? window.innerWidth : 1024));
  useEffect(() => {
    const el = ref.current;
    if (!el) return;
    if (el.clientWidth) setWidth(el.clientWidth);
    const observer = new ResizeObserver((entries) => {
      const w = entries[0]?.contentRect.width;
      if (w) setWidth(w);
    });
    observer.observe(el);
    return () => observer.disconnect();
  }, []);
  return [ref, width] as const;
}

function ZoomButtons() {
  const { t } = useTranslation();
  const flow = useReactFlow();
  return (
    <Panel position="bottom-left" className="flex gap-1 rounded-lg border border-border bg-surface p-1 shadow-sm">
      <IconButton size="sm" variant="ghost" aria-label={t('postsStudio.canvas.zoomIn')} title={t('postsStudio.canvas.zoomIn')} onClick={() => void flow.zoomIn()}>
        <Plus className="h-4 w-4" />
      </IconButton>
      <IconButton size="sm" variant="ghost" aria-label={t('postsStudio.canvas.zoomOut')} title={t('postsStudio.canvas.zoomOut')} onClick={() => void flow.zoomOut()}>
        <Minus className="h-4 w-4" />
      </IconButton>
      <IconButton size="sm" variant="ghost" aria-label={t('postsStudio.canvas.fit')} title={t('postsStudio.canvas.fit')} onClick={() => void flow.fitView({ padding: 0.15 })}>
        <Maximize className="h-4 w-4" />
      </IconButton>
    </Panel>
  );
}

/**
 * A desk's view: the whole line (`fitLine`) on open, for a new line, and whenever the canvas
 * changes size (the node panel opening or closing), with the opened node in view; a new
 * selection comes into view, the line moving no more than it must. A read of the same graph, or
 * a node finishing, never moves it.
 */
function DeskView({ ready, placed, box, width, height, selected }: { ready: boolean; placed: readonly Placed[]; box: Box; width: number; height: number; selected: string | undefined }) {
  const flow = useReactFlow();
  const latest = useRef({ placed, width, height, selected });
  latest.current = { placed, width, height, selected };
  const shown = useRef(false);
  // The view last asked for, and when: a move still under way is judged by where it goes, not by
  // where it is (a pan's animation zooms out on its way).
  const target = useRef<{ view: View; at: number } | null>(null);
  const rect = (id: string | undefined) => (id ? latest.current.placed.find((p) => p.id === id) : undefined);
  const move = (view: View, animate: boolean) => {
    target.current = { view, at: Date.now() };
    void flow.setViewport(view, { duration: animate ? MOVE_MS : 0 });
  };

  const fitted = useRef<{ key: string; width: number } | null>(null);
  useEffect(() => {
    if (!ready || !width || !height) return;
    // A scroll bar coming or going (a few pixels) is not a new canvas: the person's view stays.
    const key = `${box.x}:${box.y}:${box.width}:${box.height}:${height}`;
    if (fitted.current?.key === key && Math.abs(fitted.current.width - width) < 24) return;
    fitted.current = { key, width };
    const view = fitLine(box, width, height, startOf(latest.current.placed)?.x);
    const open = rect(latest.current.selected);
    move(open ? reveal(view, open, width, height) : view, shown.current);
    shown.current = true;
    // Only a new line or a new canvas size refits; the line's start and selection are read as they are.
  }, [ready, box.x, box.y, box.width, box.height, width, height]);

  useEffect(() => {
    if (!ready || !selected) return;
    // After the panel has taken its place beside the canvas (and the view above has followed).
    const id = window.setTimeout(() => {
      const open = rect(selected);
      if (!open) return;
      const moving = target.current && Date.now() - target.current.at < MOVE_MS + 50;
      const now = moving ? target.current!.view : flow.getViewport();
      const next = reveal(now, open, latest.current.width, latest.current.height);
      if (next.x !== now.x || next.y !== now.y) move(next, true);
    }, 120);
    return () => window.clearTimeout(id);
    // Only a new selection moves the view, never a read of the same graph.
  }, [ready, selected]);
  return null;
}

export interface StudioCanvasProps {
  nodes: StudioNode[];
  kind: GraphKind;
  selected: string | undefined;
  onSelect: (id: string) => void;
  orientation: Orientation;
  /** The table's rows, for the posts' accounts and pills. */
  rows: readonly PostRow[];
}

export function StudioCanvas({ nodes, kind, selected, onSelect, orientation, rows }: StudioCanvasProps) {
  const { t } = useTranslation();
  const [ref, width] = useWidth();
  const frame = useRef<HTMLDivElement>(null);
  const byRow = useMemo(() => new Map(rows.map((r) => [r.id, r])), [rows]);
  const placed = useMemo(() => placeNodes(nodes, orientation), [nodes, orientation]);
  const box = useMemo(() => bounds(placed), [placed]);
  const phone = orientation === 'phone';
  const [ready, setReady] = useState(false);
  // A phone's canvas fits the flow's width and is as tall as the flow at that zoom, never below a
  // readable one: a line wider than that (three formats or more) scrolls sideways inside the
  // canvas, the page itself still scrolling downward.
  const zoom = Math.min(1, Math.max(READABLE_ZOOM, (width - 2 * PHONE_PAD) / Math.max(1, box.width)));
  const wide = phone && box.width * zoom + 2 * PHONE_PAD > width + 1;
  const flowWidth = wide ? Math.ceil(box.width * zoom + 2 * PHONE_PAD) : undefined;
  const scroller = useRef<HTMLDivElement>(null);
  // A wide line opens on its main lane (lane 0), in the middle of the screen.
  useEffect(() => {
    const el = scroller.current;
    if (!wide || !el) return;
    el.scrollLeft = Math.max(0, PHONE_PAD + (0 - box.x) * zoom + (184 * zoom) / 2 - width / 2);
  }, [wide, box.x, zoom, width]);
  // A desk's canvas is as tall as the line at the zoom it is shown at.
  const height = phone ? Math.ceil((box.height + 2 * PAD) * zoom) : deskHeight(box, width);

  const flowNodes: FlowNode[] = useMemo(() => placed.map((p) => {
    const row = p.node.row_id ? byRow.get(p.node.row_id) : undefined;
    const approval = p.node.key === 'publish' && !p.node.row_id && p.node.accounts?.some((a) => a.requires_human_approval);
    return {
      id: p.id,
      type: p.type,
      position: { x: p.x, y: p.y },
      width: p.width,
      height: p.height,
      handles: p.handles.map((h) => ({ ...h, position: POSITION[h.position] })),
      draggable: false,
      connectable: false,
      // The node's own button names it; the wrapper only says what kind of thing it is.
      domAttributes: { 'aria-roledescription': t('postsStudio.canvas.role') },
      data: {
        node: p.node,
        name: nodeName(t, p.node, kind, row),
        pill: pillOf(t, p.node, row),
        tone: statusTone(p.node),
        sub: p.type === 'model' ? jobKindWord(t, p.node.id) : approval ? t('postsStudio.panel.approval') : null,
        selected: p.id === selected,
        planned: p.type === 'model' && p.node.by.length === 0,
        handles: p.handles.map((h) => ({ id: h.id, type: h.type, position: POSITION[h.position] })),
        onOpen: onSelect,
      },
    };
  }), [placed, byRow, t, kind, selected, onSelect]);

  const flowEdges: Edge[] = useMemo(() => edgesOf(nodes, kind).map((e) => ({
    id: e.id,
    source: e.source,
    target: e.target,
    sourceHandle: e.sourceHandle,
    targetHandle: e.targetHandle,
    type: e.dashed ? 'straight' : 'step',
    focusable: false,
    selectable: false,
    // Decoration: the hidden list under the canvas reads the line in order.
    domAttributes: { 'aria-hidden': 'true' },
    style: { stroke: 'var(--muted-foreground)', strokeWidth: 1.5, ...(e.dashed ? { strokeDasharray: '6 6' } : {}) },
    ...(e.dashed ? {} : { markerEnd: { type: MarkerType.ArrowClosed, color: 'var(--muted-foreground)', width: 14, height: 14 } }),
  })), [nodes, kind]);

  return (
    <div ref={ref} className="relative w-full min-w-0">
      <div ref={scroller} data-testid="studio-canvas-scroll" className={wide ? 'overflow-x-auto overscroll-x-contain' : undefined}>
      <div
        ref={frame}
        data-testid="studio-canvas"
        data-orientation={orientation}
        className={wide ? undefined : 'w-full'}
        // The library's credit sits on the canvas's own colour, light or dark.
        style={{ height, width: flowWidth, ['--xy-attribution-background-color' as string]: 'transparent' }}
      >
        {/* A phone that turns, or a canvas that changes width, starts its view again. */}
        <ReactFlowProvider key={phone ? `phone:${Math.round(width)}` : 'desk'}>
          <ReactFlow
            nodes={flowNodes}
            edges={flowEdges}
            nodeTypes={NODE_TYPES}
            nodesDraggable={false}
            nodesConnectable={false}
            nodesFocusable={false}
            edgesFocusable={false}
            elementsSelectable
            deleteKeyCode={null}
            selectionKeyCode={null}
            multiSelectionKeyCode={null}
            // A phone's view is the zoom its height was made for, the flow centred across.
            defaultViewport={phone ? { x: wide ? PHONE_PAD - box.x * zoom : (width - box.width * zoom) / 2 - box.x * zoom, y: PAD * zoom - box.y * zoom, zoom } : undefined}
            // A desk's view is set once React Flow can move its viewport (`DeskView`).
            onInit={() => setReady(true)}
            minZoom={0.4}
            maxZoom={1.5}
            panOnDrag={!phone}
            zoomOnScroll={!phone}
            zoomOnPinch={!phone}
            zoomOnDoubleClick={false}
            panOnScroll={false}
            preventScrolling={!phone}
            ariaLabelConfig={{
              'node.a11yDescription.default': t('postsStudio.canvas.help'),
              'node.a11yDescription.keyboardDisabled': t('postsStudio.canvas.help'),
              'edge.a11yDescription.default': t('postsStudio.canvas.help'),
            }}
            className="rounded-2xl border border-border bg-background"
          >
            {!phone && <ZoomButtons />}
            {!phone && <DeskView ready={ready} placed={placed} box={box} width={width} height={height} selected={selected} />}
          </ReactFlow>
        </ReactFlowProvider>
      </div>
      </div>
      <ol aria-label={t('postsStudio.canvas.list')} className="sr-only">
        {readingOrder(nodes).map((n) => {
          const row = n.row_id ? byRow.get(n.row_id) : undefined;
          return <li key={n.id}>{t('postsStudio.canvas.node', { node: nodeName(t, n, kind, row), status: pillOf(t, n, row) })}</li>;
        })}
      </ol>
    </div>
  );
}

export default StudioCanvas;
