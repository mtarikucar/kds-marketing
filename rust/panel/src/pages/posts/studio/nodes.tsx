import { memo } from 'react';
import { Handle, type Node, type NodeProps, type Position } from '@xyflow/react';
import { Loader2, Lock } from 'lucide-react';
import type { StudioNode } from '@/api/postsStudio';
import { cn } from '@/components/ui';
import { PILL, type Tone } from './words';

// The canvas's three node types (design 2026-11-29 §11.3): a stage, a model sub-node and a post.
// Each is one real button filling the node, named `{Adım}: {durum}`, so the canvas is reached and
// opened from the keyboard; the server's status is all it shows (no status logic here).

export interface FlowNodeData extends Record<string, unknown> {
  node: StudioNode;
  name: string;
  pill: string;
  tone: Tone;
  /** A second line: a model's job kind, a post's accounts' approval. */
  sub: string | null;
  selected: boolean;
  /** A model chosen but not used yet (§9.6: dashed). */
  planned: boolean;
  /** Where the edges meet it (`layout.ts`), drawn as invisible handles the browser measures. */
  handles: { id: string; type: 'source' | 'target'; position: Position }[];
  onOpen: (id: string) => void;
}

/** The node's edge ends: invisible, never connectable, measured by React Flow in a browser. */
function Ends({ data }: { data: FlowNodeData }) {
  return (
    <>
        {data.handles.map((h) => (
          <Handle key={h.id} id={h.id} type={h.type} position={h.position} isConnectable={false} className="!pointer-events-none !min-h-0 !min-w-0 !border-0 !bg-transparent" style={{ opacity: 0, width: 1, height: 1 }} />
        ))}
    </>
  );
}

export type FlowNode = Node<FlowNodeData, 'stage' | 'model' | 'publish'>;

/** The node's frame by its status (§3.2, §11.7: a blocked node is ringed red). */
function frame(node: StudioNode): string {
  // A file still being analysed holds the node as the agent's work, not as a fault.
  if (node.status === 'blocked' && node.why?.code === 'files_analysing') return 'border-primary/50';
  switch (node.status) {
    case 'blocked':
      return 'border-2 border-danger ring-2 ring-danger/30';
    case 'person_turn':
      return 'border-2 border-info bg-info-subtle';
    case 'done_person':
      return 'border-warning/50 bg-warning-subtle';
    case 'stale':
      return 'border-dashed border-warning';
    case 'agent_working':
      return 'border-primary/50';
    case 'done_agent':
      return 'border-success/40';
    case 'skipped':
      return 'border-dashed border-border text-muted-foreground';
    default:
      return 'border-dashed border-border-strong bg-surface-muted';
  }
}

function Pill({ data }: { data: FlowNodeData }) {
  return (
    <span className={cn('inline-flex max-w-full items-center gap-1 truncate rounded-full px-2 py-0.5 text-xs font-semibold', PILL[data.tone])}>
      {data.node.status === 'agent_working' && <Loader2 aria-hidden="true" className="h-3 w-3 shrink-0 animate-spin motion-reduce:animate-none" />}
      {data.node.locked && <Lock aria-hidden="true" className="h-3 w-3 shrink-0" />}
      <span className="truncate">{data.pill}</span>
    </span>
  );
}

/**
 * The names the studio's tour finds a step by: any step, one not waiting for the person (to show
 * opening a step apart from approving one), one waiting for them, the post's last.
 */
function tourNames(node: StudioNode): string {
  const waiting = node.status === 'person_turn';
  return ['studio-step', !waiting && 'studio-open', waiting && 'studio-waiting', node.key === 'publish' && 'studio-publish']
    .filter(Boolean)
    .join(' ');
}

const button = 'nodrag nopan flex h-full w-full flex-col justify-center gap-1 overflow-hidden px-3 py-2 text-start text-foreground focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-offset-2 focus-visible:ring-offset-background';

function StageNodeView({ id, data }: NodeProps<FlowNode>) {
  return (
    <>
      <Ends data={data} />
      <button
        type="button"
        data-node={id}
        data-tour={tourNames(data.node)}
        data-status={data.node.status}
        aria-label={`${data.name}: ${data.pill}`}
        aria-current={data.selected || undefined}
        onClick={() => data.onOpen(id)}
        className={cn(button, 'rounded-xl border bg-surface shadow-sm', frame(data.node), data.selected && 'outline outline-2 outline-offset-2 outline-primary')}
      >
        <span className="truncate text-[15px] font-semibold leading-5">{data.name}</span>
        <Pill data={data} />
        {data.sub && <span className="truncate text-xs text-muted-foreground">{data.sub}</span>}
      </button>
    </>
  );
}

function ModelNodeView({ id, data }: NodeProps<FlowNode>) {
  return (
    <>
      <Ends data={data} />
      <button
        type="button"
        data-node={id}
        aria-label={`${data.name}: ${data.sub ?? ''}`}
        aria-current={data.selected || undefined}
        onClick={() => data.onOpen(id)}
        className={cn(
          button,
          'items-center rounded-full border bg-surface text-center text-[13px] leading-[18px]',
          data.planned ? 'border-dashed border-border-strong' : 'border-border-strong',
          data.selected && 'outline outline-2 outline-offset-2 outline-primary',
        )}
      >
        <span className="max-w-full truncate font-semibold">{data.name}</span>
        {data.sub && <span className="max-w-full truncate text-muted-foreground">{data.sub}</span>}
      </button>
    </>
  );
}

export const StageNode = memo(StageNodeView);
export const ModelNode = memo(ModelNodeView);

/** Stable for React Flow (a new object every render would remount the nodes). */
export const NODE_TYPES = { stage: StageNode, publish: StageNode, model: ModelNode } as const;
