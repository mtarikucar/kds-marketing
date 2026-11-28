import { useEffect, useMemo, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { MarkerType, Panel, Position, ReactFlow, ReactFlowProvider, useReactFlow, type Edge } from '@xyflow/react';
import '@xyflow/react/dist/base.css';
import { Maximize, Minus, Plus } from 'lucide-react';
import type { PostRow } from '@/api/postsPage';
import type { GraphKind, StudioNode } from '@/api/postsStudio';
import { IconButton } from '@/components/ui';
import { statusWord as rowStatusWord } from '../words';
import { bounds, edgesOf, placeNodes, readingOrder, type Orientation, type Side } from './layout';
import { NODE_TYPES, type FlowNode } from './nodes';
import { jobKindWord, nodeName, statusTone, statusWord } from './words';

// The pipeline canvas (design 2026-11-29 §11.3, D33): `@xyflow/react`, read only, fixed node sizes
// from the server's grid, straight edges with arrows (dashed for models), fit to view on load,
// zoom 0.4–1.5, no minimap. On a phone the grid is transposed and the canvas is as tall as the
// flow, so the page itself scrolls downward and nothing traps a finger.

const POSITION: Record<Side, Position> = { top: Position.Top, right: Position.Right, bottom: Position.Bottom, left: Position.Left };
const PAD = 24;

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
  const byRow = useMemo(() => new Map(rows.map((r) => [r.id, r])), [rows]);
  const placed = useMemo(() => placeNodes(nodes, orientation), [nodes, orientation]);
  const box = bounds(placed);
  const phone = orientation === 'phone';
  // A phone's canvas fits the flow's width and is as tall as the flow at that zoom.
  const zoom = Math.min(1, Math.max(0.4, (width - 2 * PAD) / Math.max(1, box.width)));
  const height = phone ? Math.ceil((box.height + 2 * PAD) * zoom) : undefined;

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
      <div
        data-testid="studio-canvas"
        data-orientation={orientation}
        className={phone ? 'w-full' : 'h-[min(64vh,560px)] min-h-[340px] w-full'}
        style={height ? { height } : undefined}
      >
        <ReactFlowProvider>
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
            fitView
            fitViewOptions={{ padding: phone ? PAD / Math.max(1, box.width) : 0.15, maxZoom: 1 }}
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
          </ReactFlow>
        </ReactFlowProvider>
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
