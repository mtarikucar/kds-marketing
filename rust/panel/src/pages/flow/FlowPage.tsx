import { useMemo, useState } from 'react';
import { useMutation, useQueryClient } from '@tanstack/react-query';
import { ArrowRight, Plus, Settings2, AlertTriangle } from 'lucide-react';
import { Link, useNavigate } from 'react-router-dom';
import type { FlowEdge, FlowNode, GraphOut } from '@/api/flow';
import { installModule } from '@/api/modules';
import { useSession } from '@/auth/useSession';
import { ErrorCallout } from '@/components/ErrorCallout';
import { QueryState } from '@/components/QueryState';
import { Badge, Button, PageHeader, cn } from '@/components/ui';
import { flowKey, useFlowGraph, useKindWords } from '@/lib/flow';
import { modulePath, moduleSettingsPath, modulesKey } from '@/lib/modules';
import { can, currentMembership } from '@/lib/roles';
import { BlueprintDialog } from '@/pages/modules/ModulesPage';
import { edgeKey, layout } from './layout';
import { useFlowCopy } from './copy';
import { TourHere, pageShown } from '@/tour/TourProvider';

const W = 184;
const H = 64;
const COL_GAP = 112;
const ROW_GAP = 28;
const PAD = 28;

interface DrawnEdge { from: string; to: string; kinds: string[]; waiting: number | null; native: boolean; maybe: boolean; moved: number | null }

/** The edges a module that is not installed would get, by the same rule the server draws them. */
function wouldConnect(g: GraphOut, ghost: FlowNode): DrawnEdge[] {
  const out: DrawnEdge[] = [];
  for (const n of g.nodes.filter(n => n.installed && n.id !== ghost.id)) {
    const inKinds = n.produces.filter(k => ghost.consumes.includes(k));
    if (inKinds.length) out.push({ from: n.id, to: ghost.id, kinds: inKinds, waiting: null, native: false, maybe: true, moved: null });
    const outKinds = ghost.produces.filter(k => n.consumes.includes(k));
    if (outKinds.length) out.push({ from: ghost.id, to: n.id, kinds: outKinds, waiting: null, native: false, maybe: true, moved: null });
  }
  return out;
}

/** One line per pair of modules, with every kind that flows between them. */
function grouped(edges: FlowEdge[]): DrawnEdge[] {
  const by = new Map<string, DrawnEdge>();
  for (const e of edges) {
    const key = edgeKey(e);
    const d = by.get(key) ?? { from: e.from, to: e.to, kinds: [], waiting: null, native: e.native, maybe: false, moved: null };
    d.kinds.push(e.kind);
    if (e.waiting !== null) d.waiting = (d.waiting ?? 0) + e.waiting;
    if (e.moved !== null && e.moved !== undefined) d.moved = (d.moved ?? 0) + e.moved;
    d.native = d.native && e.native;
    by.set(key, d);
  }
  return [...by.values()];
}

function clip(text: string, max: number) { return text.length > max ? `${text.slice(0, max - 1)}…` : text; }

function waitingAt(n: FlowNode) { return n.inputs.reduce((sum, i) => sum + i.waiting, 0); }

export function FlowPage() {
  const copy = useFlowCopy();
  const words = useKindWords();
  const graph = useFlowGraph();
  const session = useSession();
  const workspaceId = session.data?.current_workspace;
  const active = currentMembership(session.data)?.workspace_status === 'active';
  const manage = active && can(session.data, 'capabilities.manage');
  const navigate = useNavigate();
  const client = useQueryClient();
  const [selected, setSelected] = useState<string | null>(null);
  const [showAll, setShowAll] = useState(false);
  const [creating, setCreating] = useState(false);
  const install = useMutation({
    mutationFn: ({ id }: { id: string; workspaceId: typeof workspaceId }) => installModule(id),
    onSuccess: async (_, v) => {
      await Promise.all([client.invalidateQueries({ queryKey: modulesKey(v.workspaceId) }), client.invalidateQueries({ queryKey: flowKey(v.workspaceId) })]);
    },
  });

  const g = graph.data;
  const view = useMemo(() => {
    if (!g) return null;
    const nodes = g.nodes.filter(n => n.installed || showAll);
    const edges: DrawnEdge[] = grouped(g.edges);
    if (showAll) for (const ghost of g.nodes.filter(n => !n.installed)) edges.push(...wouldConnect(g, ghost));
    const l = layout(nodes.map(n => n.id), edges);
    const x = (id: string) => PAD + l.at[id].col * (W + COL_GAP);
    const y = (id: string) => PAD + l.at[id].row * (H + ROW_GAP);
    const width = Math.max(PAD * 2 + l.cols * W + Math.max(0, l.cols - 1) * COL_GAP, 320);
    const height = PAD * 2 + l.rows * H + Math.max(0, l.rows - 1) * ROW_GAP + 48;
    return { nodes, edges, l, x, y, width, height };
  }, [g, showAll]);

  const node = g?.nodes.find(n => n.id === selected) ?? null;
  const nameOf = (id: string) => g?.nodes.find(n => n.id === id)?.name ?? id;
  const unfed = (id: string) => g?.loose.filter(l => l.module === id && l.side === 'input').map(l => l.kind) ?? [];
  const untaken = (id: string) => g?.loose.filter(l => l.module === id && l.side === 'output').map(l => l.kind) ?? [];
  const open = (n: FlowNode) => navigate(n.installed ? modulePath({ id: n.id, builtin: n.builtin, name: n.name, description: n.description, version: '', requirements: [], workflow: [] }) : moduleSettingsPath(n.id));

  return <div className="flex min-w-0 flex-col gap-6">
    <TourHere tour="flow" {...pageShown(graph)} />
    <PageHeader title={copy('title')} description={copy('lead')}
      actions={<div data-tour="flow-add" className="flex flex-wrap gap-2">
        <Button variant="outline" size="sm" aria-pressed={showAll} onClick={() => setShowAll(v => !v)}>{showAll ? copy('hideOthers') : copy('showOthers')}</Button>
        {manage && <Button size="sm" onClick={() => setCreating(true)}><Plus className="h-4 w-4" aria-hidden="true" />{copy('newModule')}</Button>}
      </div>} />
    <QueryState query={graph}>{g && view && <div className="grid min-w-0 gap-4 xl:grid-cols-[minmax(0,1fr)_320px]">
      <div data-tour="flow-map" className="min-w-0 rounded-lg border border-border bg-surface">
        <div className="overflow-x-auto" role="region" aria-label={copy('mapLabel')} tabIndex={0}>
          <svg width={view.width} height={view.height} viewBox={`0 0 ${view.width} ${view.height}`} className="block" role="group" aria-label={copy('mapLabel')}>
            <defs>
              <marker id="flow-arrow" viewBox="0 0 10 10" refX="9" refY="5" markerWidth="7" markerHeight="7" orient="auto-start-reverse"><path d="M0,0 L10,5 L0,10 z" className="fill-muted-foreground" /></marker>
              <marker id="flow-arrow-shared" viewBox="0 0 10 10" refX="9" refY="5" markerWidth="7" markerHeight="7" orient="auto-start-reverse"><path d="M0,0 L10,5 L0,10 z" className="fill-primary" /></marker>
            </defs>
            {view.edges.map(e => {
              if (!view.l.at[e.from] || !view.l.at[e.to]) return null;
              const back = view.l.back.has(edgeKey(e)) || view.l.at[e.from].col >= view.l.at[e.to].col;
              const x1 = view.x(e.from), y1 = view.y(e.from), x2 = view.x(e.to), y2 = view.y(e.to);
              let d: string; let lx: number; let ly: number;
              if (back) {
                const low = Math.max(y1, y2) + H + 22;
                d = `M${x1 + W / 2},${y1 + H} C${x1 + W / 2},${low} ${x2 + W / 2},${low} ${x2 + W / 2},${y2 + H + 2}`;
                lx = (x1 + x2 + W) / 2; ly = low - 4;
              } else {
                const sx = x1 + W, sy = y1 + H / 2, ex = x2 - 2, ey = y2 + H / 2, m = (sx + ex) / 2;
                d = `M${sx},${sy} C${m},${sy} ${m},${ey} ${ex},${ey}`;
                lx = m; ly = (sy + ey) / 2 - 6;
              }
              const hot = selected === e.from || selected === e.to;
              const stalled = !e.maybe && e.moved === 0;
              const label = clip(e.kinds.map(words.name).join(', '), 26) + (e.moved ? ` · ${e.moved}` : '');
              return <g key={`${edgeKey(e)}${e.maybe ? '?' : ''}`} opacity={selected && !hot ? 0.35 : 1}>
                <path d={d} fill="none" strokeWidth={hot ? 2.5 : 1.75} strokeDasharray={e.maybe ? '5 5' : stalled ? '2 4' : undefined}
                  className={stalled ? 'stroke-danger' : e.native ? 'stroke-muted-foreground' : 'stroke-primary'} markerEnd={`url(#${e.native ? 'flow-arrow' : 'flow-arrow-shared'})`}>
                  <title>{e.moved === null ? copy('notCounted') : copy('movedN', e.moved)}</title>
                </path>
                <text x={lx} y={ly} textAnchor="middle" className={cn(stalled ? 'fill-danger' : 'fill-muted-foreground', 'text-[11px]')} style={{ paintOrder: 'stroke', stroke: 'var(--color-surface, #fff)', strokeWidth: 4 }}>{label}</text>
                {!!e.waiting && <g><rect x={lx - 16} y={ly + 4} width={32} height={18} rx={9} className="fill-warning" /><text x={lx} y={ly + 17} textAnchor="middle" className="fill-white text-[11px] font-semibold">{e.waiting}</text></g>}
              </g>;
            })}
            {view.nodes.map(n => {
              const x = view.x(n.id), y = view.y(n.id), on = selected === n.id;
              const waiting = waitingAt(n), missing = unfed(n.id).length;
              const sub = !n.installed ? copy('notInstalled') : waiting ? copy('waitingN', waiting) : n.work ? copy('workN', n.work) : !n.ready ? copy('needsConnection') : n.builtin ? copy('builtin') : copy('own');
              return <g key={n.id} role="button" tabIndex={0} aria-pressed={on} aria-label={`${n.name}: ${sub}`} className="cursor-pointer focus:outline-none"
                onClick={() => setSelected(n.id)} onDoubleClick={() => open(n)}
                onKeyDown={ev => { if (ev.key === 'Enter' || ev.key === ' ') { ev.preventDefault(); if (on) open(n); else setSelected(n.id); } }}>
                <rect x={x} y={y} width={W} height={H} rx={10} strokeWidth={on ? 2.5 : 1.25} strokeDasharray={n.installed ? undefined : '5 4'}
                  className={cn(on ? 'stroke-primary' : 'stroke-border', n.installed ? 'fill-background' : 'fill-surface')} opacity={n.installed ? 1 : 0.75} />
                <text x={x + 14} y={y + 26} className={cn('text-[14px] font-semibold', n.installed ? 'fill-foreground' : 'fill-muted-foreground')}>{clip(n.name, 21)}</text>
                <text x={x + 14} y={y + 46} className={cn('text-[12px]', waiting || n.work ? 'fill-warning' : 'fill-muted-foreground')}>{clip(sub, 26)}</text>
                {n.installed && missing > 0 && <g><circle cx={x} cy={y + H / 2} r={7} className="fill-danger" /><text x={x} y={y + H / 2 + 4} textAnchor="middle" className="fill-white text-[10px] font-bold">!</text></g>}
                {!n.builtin && <text x={x + W - 12} y={y + 18} textAnchor="end" className="fill-primary text-[10px] font-semibold">{copy('ownShort')}</text>}
              </g>;
            })}
          </svg>
        </div>
        <ul className="flex flex-wrap gap-x-5 gap-y-1 border-t border-border px-4 py-3 text-xs text-muted-foreground">
          <li className="flex items-center gap-2"><span className="inline-block h-0 w-6 border-t-2 border-muted-foreground" aria-hidden="true" />{copy('legendNative')}</li>
          <li className="flex items-center gap-2"><span className="inline-block h-0 w-6 border-t-2 border-primary" aria-hidden="true" />{copy('legendShared')}</li>
          {showAll && <li className="flex items-center gap-2"><span className="inline-block h-0 w-6 border-t-2 border-dashed border-primary" aria-hidden="true" />{copy('legendMaybe')}</li>}
          <li className="flex items-center gap-2"><span className="inline-block h-0 w-6 border-t-2 border-dotted border-danger" aria-hidden="true" />{copy('legendStalled')}</li>
          <li className="flex items-center gap-2"><span className="inline-block h-3 w-3 rounded-full bg-danger" aria-hidden="true" />{copy('legendUnfed')}</li>
          <li>{copy('legendHow')}</li>
        </ul>
      </div>
      <aside data-tour="flow-side" className="flex min-w-0 flex-col gap-4 rounded-lg border border-border bg-surface p-4 [overflow-wrap:anywhere]" aria-live="polite">
        {!node ? <>
          <h2 className="text-base font-semibold">{copy('pickTitle')}</h2>
          <p className="text-sm text-muted-foreground">{copy('pickBody')}</p>
          {g.edges.some(e => e.moved === 0) && <div className="flex flex-col gap-2">
            <h3 className="text-sm font-medium">{copy('stalledTitle')}</h3>
            <ul className="space-y-1 text-sm">{g.edges.filter(e => e.moved === 0).map(e => <li key={`${e.from}-${e.to}-${e.kind}`} className="flex gap-2"><AlertTriangle className="mt-0.5 h-4 w-4 shrink-0 text-danger" aria-hidden="true" /><button type="button" className="text-left underline-offset-2 hover:underline" onClick={() => setSelected(e.from)}>{copy('stalledLine', nameOf(e.from), nameOf(e.to), words.name(e.kind))}</button></li>)}</ul>
          </div>}
          {g.loose.some(l => l.side === 'input') && <div className="flex flex-col gap-2">
            <h3 className="text-sm font-medium">{copy('brokenTitle')}</h3>
            <ul className="space-y-1 text-sm">{g.loose.filter(l => l.side === 'input').map(l => <li key={`${l.module}-${l.kind}`} className="flex gap-2"><AlertTriangle className="mt-0.5 h-4 w-4 shrink-0 text-danger" aria-hidden="true" /><button type="button" className="text-left underline-offset-2 hover:underline" onClick={() => setSelected(l.module)}>{copy('unfedLine', nameOf(l.module), words.name(l.kind))}</button></li>)}</ul>
          </div>}
        </> : <>
          <div>
            <div className="flex flex-wrap items-center gap-2"><h2 className="text-lg font-semibold">{node.name}</h2>{!node.builtin && <Badge tone="primary" size="sm">{copy('own')}</Badge>}{!node.installed && <Badge size="sm">{copy('notInstalled')}</Badge>}</div>
            {node.description && <p className="mt-1 text-sm text-muted-foreground">{node.description}</p>}
          </div>
          <section>
            <h3 className="mb-2 text-sm font-medium">{copy('consumes')}</h3>
            {node.consumes.length === 0 ? <p className="text-sm text-muted-foreground">{copy('source')}</p> : <ul className="space-y-2">{node.consumes.map(k => {
              const input = node.inputs.find(i => i.kind === k);
              const from = input?.from ?? [];
              return <li key={k} className="text-sm">
                <div className="flex flex-wrap items-center gap-2"><span className="font-medium">{words.name(k)}</span>{!!input?.waiting && <Badge tone="warning" size="sm">{copy('waitingN', input.waiting)}</Badge>}</div>
                <p className={cn('text-xs', node.installed && from.length === 0 ? 'text-danger' : 'text-muted-foreground')}>{from.length ? copy('fedBy', from.map(nameOf).join(', ')) : node.installed ? copy('nobodyMakes') : words.hint(k)}</p>
              </li>;
            })}</ul>}
          </section>
          <section>
            <h3 className="mb-2 text-sm font-medium">{copy('produces')}</h3>
            {node.produces.length === 0 ? <p className="text-sm text-muted-foreground">{copy('sink')}</p> : <ul className="space-y-2">{node.produces.map(k => {
              const out = g.edges.filter(e => e.from === node.id && e.kind === k);
              const to = out.map(e => nameOf(e.to));
              const moved = out.find(e => e.moved !== null && e.moved !== undefined)?.moved;
              return <li key={k} className="text-sm"><div className="flex flex-wrap items-center gap-2"><span className="font-medium">{words.name(k)}</span>{moved !== undefined && moved !== null && <Badge tone={moved ? 'success' : 'danger'} size="sm">{copy('movedN', moved)}</Badge>}</div>
                <p className="text-xs text-muted-foreground">{to.length ? copy('goesTo', to.join(', ')) : node.installed && untaken(node.id).includes(k) ? copy('nobodyTakes') : words.hint(k)}</p></li>;
            })}</ul>}
          </section>
          {node.installed && <dl className="grid grid-cols-2 gap-2 text-sm">
            <div><dt className="text-xs text-muted-foreground">{copy('workLabel')}</dt><dd className="font-semibold">{node.work}</dd></div>
            <div><dt className="text-xs text-muted-foreground">{copy('agentsLabel')}</dt><dd className="font-semibold">{node.agents || copy('anyAgent')}</dd></div>
          </dl>}
          <ErrorCallout error={install.error} />
          <div className="flex flex-wrap gap-2">
            {node.installed ? <Button size="sm" onClick={() => open(node)}>{copy('openScreen')}<ArrowRight className="h-4 w-4" aria-hidden="true" /></Button>
              : manage && <Button size="sm" loading={install.isPending} onClick={() => install.mutate({ id: node.id, workspaceId })}><Plus className="h-4 w-4" aria-hidden="true" />{copy('install')}</Button>}
            {node.installed && <Button asChild size="sm" variant="ghost"><Link to={moduleSettingsPath(node.id)}><Settings2 className="h-4 w-4" aria-hidden="true" />{copy('settings')}</Link></Button>}
          </div>
        </>}
      </aside>
    </div>}</QueryState>
    {manage && <BlueprintDialog open={creating} onClose={() => setCreating(false)} />}
  </div>;
}
