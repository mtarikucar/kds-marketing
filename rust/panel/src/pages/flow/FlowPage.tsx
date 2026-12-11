import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { useMutation, useQueryClient } from '@tanstack/react-query';
import { AlertTriangle, ArrowRight, Link2, Maximize2, Minus, Plus, RotateCcw, Scissors, Settings2, X } from 'lucide-react';
import { Link, useNavigate } from 'react-router-dom';
import { wireFlow, type FlowEdge, type FlowNode, type GraphOut, type WireInput } from '@/api/flow';
import { installModule, removeModule } from '@/api/modules';
import { ApiError } from '@/api/client';
import { useSession } from '@/auth/useSession';
import { ErrorCallout } from '@/components/ErrorCallout';
import { QueryState } from '@/components/QueryState';
import { Badge, Button, cn } from '@/components/ui';
import { flowKey, useFlowGraph, useKindWords } from '@/lib/flow';
import { modulePath, moduleSettingsPath, modulesKey } from '@/lib/modules';
import { can, currentMembership } from '@/lib/roles';
import { BlueprintDialog } from '@/pages/modules/ModulesPage';
import { edgeKey, layout } from './layout';
import { useFlowCopy } from './copy';
import { TourHere, pageShown } from '@/tour/TourProvider';

const W = 176;
const H = 60;
const COL_GAP = 88;
const ROW_GAP = 36;
/** On a phone the chain runs top to bottom: a column of the desk's map is a row. */
const V_COL_GAP = 56;
const V_ROW_GAP = 20;

/** One line per pair of modules, with every kind that flows between them. */
export interface DrawnEdge {
  from: string; to: string; kinds: string[]; waiting: number | null; moved: number | null;
  native: boolean; feedback: boolean; approval: boolean; cuttable: boolean; maybe: boolean;
}

/** The edges a module that is not installed would get, by the same rule the server draws them. */
function wouldConnect(g: GraphOut, ghost: FlowNode): DrawnEdge[] {
  const out: DrawnEdge[] = [];
  const base = { waiting: null, moved: null, native: false, feedback: false, approval: false, cuttable: false, maybe: true };
  for (const n of g.nodes.filter(n => n.installed && n.id !== ghost.id)) {
    const inKinds = n.produces.filter(k => ghost.consumes.includes(k));
    if (inKinds.length) out.push({ ...base, from: n.id, to: ghost.id, kinds: inKinds });
    const outKinds = ghost.produces.filter(k => n.consumes.includes(k));
    if (outKinds.length) out.push({ ...base, from: ghost.id, to: n.id, kinds: outKinds });
  }
  return out;
}

export function grouped(edges: FlowEdge[]): DrawnEdge[] {
  const by = new Map<string, DrawnEdge>();
  for (const e of edges) {
    const key = edgeKey(e);
    const d = by.get(key) ?? {
      from: e.from, to: e.to, kinds: [], waiting: null, moved: null, native: e.native,
      feedback: !!e.feedback, approval: !!e.approval, cuttable: e.cuttable ?? !e.native, maybe: false,
    };
    d.kinds.push(e.kind);
    if (e.waiting !== null) d.waiting = (d.waiting ?? 0) + e.waiting;
    if (e.moved !== null && e.moved !== undefined) d.moved = (d.moved ?? 0) + e.moved;
    d.native = d.native && e.native;
    d.feedback = d.feedback || !!e.feedback;
    d.approval = d.approval || !!e.approval;
    by.set(key, d);
  }
  return [...by.values()];
}

function clip(text: string, max: number) { return text.length > max ? `${text.slice(0, max - 1)}…` : text; }
function waitingAt(n: FlowNode) { return n.inputs.reduce((sum, i) => sum + i.waiting, 0); }

type Pos = Record<string, { x: number; y: number }>;
type Pick = { node: string } | { edge: string } | null;
interface View { x: number; y: number; k: number }

const posKey = (ws: string | null | undefined) => `jeeta.flow.positions.${ws ?? 'none'}`;
function readPos(ws: string | null | undefined): Pos {
  try { return JSON.parse(window.localStorage.getItem(posKey(ws)) ?? '{}') as Pos; } catch { return {}; }
}
function writePos(ws: string | null | undefined, p: Pos) {
  try { window.localStorage.setItem(posKey(ws), JSON.stringify(p)); } catch { /* private mode: positions last the visit */ }
}

/** The reason the server gave for refusing a wiring, if it gave one. */
function wireReason(e: unknown): string | undefined {
  if (e instanceof ApiError) {
    const r = (e.details as { reason?: unknown } | undefined)?.reason;
    return typeof r === 'string' ? r : undefined;
  }
  return undefined;
}

/**
 * Akış, the home page (owner request 2026-12-11): the whole screen is the map of the modules,
 * a canvas to drag and zoom on a phone or a desk. Each arrow carries what really went along it
 * in the last 7 days; feedback back to past results can be shown or hidden; a person who manages
 * the modules takes a link off or puts one on; a module opens its own screen.
 */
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
  const [pick, setPick] = useState<Pick>(null);
  const [showAll, setShowAll] = useState(false);
  const [feedback, setFeedback] = useState(true);
  const [creating, setCreating] = useState(false);
  const [linking, setLinking] = useState<false | { from: string | null }>(false);
  const [askKind, setAskKind] = useState<{ from: string; to: string; kinds: string[] } | null>(null);
  const [overview, setOverview] = useState(false);
  const sideOpenRef = useRef(false);
  const [pos, setPos] = useState<Pos>(() => readPos(workspaceId));
  const [view, setView] = useState<View>({ x: 24, y: 24, k: 1 });
  const fitted = useRef(false);
  const box = useRef<HTMLDivElement>(null);
  const [vertical, setVertical] = useState(() => typeof window !== 'undefined' && window.innerWidth < 768);
  useEffect(() => {
    const el = box.current;
    if (!el || typeof ResizeObserver === 'undefined') return;
    const ro = new ResizeObserver(() => setVertical(el.clientWidth < 768));
    ro.observe(el);
    return () => ro.disconnect();
  }, [graph.data]);

  const refresh = async (v: string | null | undefined) => {
    await Promise.all([client.invalidateQueries({ queryKey: modulesKey(v) }), client.invalidateQueries({ queryKey: flowKey(v) })]);
  };
  const install = useMutation({ mutationFn: (id: string) => installModule(id), onSuccess: () => refresh(workspaceId) });
  const remove = useMutation({ mutationFn: (id: string) => removeModule(id), onSuccess: () => { setPick(null); return refresh(workspaceId); } });
  const wire = useMutation({
    mutationFn: (input: WireInput) => wireFlow(input),
    onSuccess: (g) => { client.setQueryData(flowKey(workspaceId), g); setAskKind(null); void refresh(workspaceId); },
  });

  const g = graph.data;
  const drawn = useMemo(() => {
    if (!g) return null;
    const nodes = g.nodes.filter(n => n.installed || showAll);
    const edges = grouped(g.edges);
    if (showAll) for (const ghost of g.nodes.filter(n => !n.installed)) edges.push(...wouldConnect(g, ghost));
    // The chain is laid out without its feedback: past results stand at the start, as a source.
    const l = layout(nodes.map(n => n.id), edges.filter(e => !e.feedback));
    const colRows = new Map<number, number>();
    for (const id of Object.keys(l.at)) colRows.set(l.at[id].col, Math.max(colRows.get(l.at[id].col) ?? 0, l.at[id].row + 1));
    const base: Pos = {};
    if (vertical) {
      const wide = l.rows * (W + V_ROW_GAP);
      for (const n of nodes) {
        const at = l.at[n.id];
        const rows = colRows.get(at.col) ?? 1;
        const left = (wide - rows * (W + V_ROW_GAP)) / 2;
        base[n.id] = { x: left + at.row * (W + V_ROW_GAP), y: at.col * (H + V_COL_GAP) };
      }
    } else {
      const tall = l.rows * (H + ROW_GAP);
      for (const n of nodes) {
        const at = l.at[n.id];
        const rows = colRows.get(at.col) ?? 1;
        const top = (tall - rows * (H + ROW_GAP)) / 2;
        base[n.id] = { x: at.col * (W + COL_GAP), y: top + at.row * (H + ROW_GAP) };
      }
    }
    return { nodes, edges, base };
  }, [g, showAll, vertical]);
  // A person's own placement is kept per orientation.
  const placed = useCallback((id: string) => pos[vertical ? `v:${id}` : id], [pos, vertical]);
  const at = useCallback((id: string) => placed(id) ?? drawn?.base[id] ?? { x: 0, y: 0 }, [placed, drawn]);

  // Fit the map to the screen the first time it is drawn, and on demand.
  const fit = useCallback(() => {
    if (!drawn || !box.current || drawn.nodes.length === 0) return;
    const xs = drawn.nodes.map(n => at(n.id));
    const minX = Math.min(...xs.map(p => p.x)), maxX = Math.max(...xs.map(p => p.x)) + W;
    const minY = Math.min(...xs.map(p => p.y)), maxY = Math.max(...xs.map(p => p.y)) + H + 70;
    const { clientWidth: cw, clientHeight: ch } = box.current;
    const wide = cw >= 768;
    const top = wide ? 72 : 64;
    const room = { w: Math.max(200, cw - (wide && sideOpenRef.current ? 360 : 24)), h: Math.max(200, ch - top - 16) };
    // On a phone the map fills the width and scrolls down by dragging.
    const k = vertical
      ? Math.min(1.1, Math.max(0.45, room.w / (maxX - minX + 60)))
      : Math.min(1.2, Math.max(0.3, Math.min(room.w / (maxX - minX), room.h / (maxY - minY))));
    const x = 12 + (room.w - (maxX - minX + (vertical ? 60 : 0)) * k) / 2 - minX * k;
    const y = vertical ? top - minY * k : top + (room.h - (maxY - minY) * k) / 2 - minY * k;
    setView({ k, x, y });
  }, [drawn, at]);
  const fittedFor = useRef<boolean | null>(null);
  useEffect(() => {
    if (drawn && fittedFor.current !== vertical && box.current?.clientWidth) { fittedFor.current = vertical; fitted.current = true; fit(); }
  }, [drawn, fit, vertical]);

  // Panning, pinching, wheel zoom and node dragging, one pointer model for mouse and touch.
  const pointers = useRef(new Map<number, { x: number; y: number }>());
  const gesture = useRef<{ kind: 'pan' | 'pinch' | 'node'; id?: string; start: View; startPos?: { x: number; y: number }; origin: { x: number; y: number }; dist?: number; moved: boolean } | null>(null);
  const zoomAt = (factor: number, cx: number, cy: number) => setView(v => {
    const k = Math.min(2.5, Math.max(0.25, v.k * factor));
    return { k, x: cx - (cx - v.x) * (k / v.k), y: cy - (cy - v.y) * (k / v.k) };
  });
  const local = (e: { clientX: number; clientY: number }) => {
    const r = box.current!.getBoundingClientRect();
    return { x: e.clientX - r.left, y: e.clientY - r.top };
  };
  const onDown = (e: React.PointerEvent, node?: string) => {
    if (e.button !== 0 && e.pointerType === 'mouse') return;
    (e.currentTarget as Element).setPointerCapture?.(e.pointerId);
    pointers.current.set(e.pointerId, local(e));
    if (pointers.current.size === 2) {
      const [a, b] = [...pointers.current.values()];
      gesture.current = { kind: 'pinch', start: view, origin: { x: (a.x + b.x) / 2, y: (a.y + b.y) / 2 }, dist: Math.hypot(a.x - b.x, a.y - b.y), moved: true };
    } else {
      gesture.current = node
        ? { kind: 'node', id: node, start: view, startPos: at(node), origin: local(e), moved: false }
        : { kind: 'pan', start: view, origin: local(e), moved: false };
    }
    e.stopPropagation();
  };
  const onMove = (e: React.PointerEvent) => {
    if (!pointers.current.has(e.pointerId) || !gesture.current) return;
    const p = local(e);
    pointers.current.set(e.pointerId, p);
    const g0 = gesture.current;
    if (g0.kind === 'pinch' && pointers.current.size >= 2) {
      const [a, b] = [...pointers.current.values()];
      const dist = Math.hypot(a.x - b.x, a.y - b.y);
      const k = Math.min(2.5, Math.max(0.25, g0.start.k * (dist / (g0.dist || 1))));
      const c = { x: (a.x + b.x) / 2, y: (a.y + b.y) / 2 };
      setView({ k, x: c.x - (g0.origin.x - g0.start.x) * (k / g0.start.k), y: c.y - (g0.origin.y - g0.start.y) * (k / g0.start.k) });
      return;
    }
    const dx = p.x - g0.origin.x, dy = p.y - g0.origin.y;
    if (!g0.moved && Math.hypot(dx, dy) < 5) return;
    g0.moved = true;
    if (g0.kind === 'pan') setView({ ...g0.start, x: g0.start.x + dx, y: g0.start.y + dy });
    else if (g0.kind === 'node' && g0.id && g0.startPos) {
      const id = g0.id, sp = g0.startPos;
      setPos(prev => ({ ...prev, [vertical ? `v:${id}` : id]: { x: sp.x + dx / view.k, y: sp.y + dy / view.k } }));
    }
  };
  const onUp = (e: React.PointerEvent) => {
    pointers.current.delete(e.pointerId);
    const g0 = gesture.current;
    if (!g0) return;
    if (pointers.current.size > 0) return;
    gesture.current = null;
    if (g0.kind === 'node' && g0.id) {
      if (g0.moved) setPos(prev => { writePos(workspaceId, prev); return prev; });
      else choose(g0.id);
    } else if (g0.kind === 'pan' && !g0.moved) {
      setPick(null);
      if (linking) setLinking({ from: null });
    }
  };
  useEffect(() => {
    const el = box.current;
    if (!el) return;
    const wheel = (e: WheelEvent) => {
      e.preventDefault();
      const r = el.getBoundingClientRect();
      zoomAt(Math.exp(-e.deltaY * 0.0015), e.clientX - r.left, e.clientY - r.top);
    };
    el.addEventListener('wheel', wheel, { passive: false });
    return () => el.removeEventListener('wheel', wheel);
  }, [g]);

  const node = g && pick && 'node' in pick ? g.nodes.find(n => n.id === pick.node) ?? null : null;
  const edge = drawn && pick && 'edge' in pick ? drawn.edges.find(e => edgeKey(e) === pick.edge) ?? null : null;
  const nameOf = (id: string) => g?.nodes.find(n => n.id === id)?.name ?? id;
  const unfed = (id: string) => g?.loose.filter(l => l.module === id && l.side === 'input').map(l => l.kind) ?? [];
  const untaken = (id: string) => g?.loose.filter(l => l.module === id && l.side === 'output').map(l => l.kind) ?? [];
  const open = (n: FlowNode) => navigate(n.installed ? modulePath({ id: n.id, builtin: n.builtin, name: n.name, description: n.description, version: '', requirements: [], workflow: [] }) : moduleSettingsPath(n.id));

  function choose(id: string) {
    if (linking && g) {
      const target = g.nodes.find(n => n.id === id);
      if (!linking.from) { setLinking({ from: id }); return; }
      if (linking.from === id || !target?.installed) return;
      const from = linking.from;
      setLinking({ from: null });
      wire.mutate({ from, to: id, connected: true }, {
        onError: (e) => {
          if (wireReason(e) !== 'kind_needed') return;
          const a = g.nodes.find(n => n.id === from)!;
          const kinds = !target.builtin ? a.produces : target.consumes;
          wire.reset();
          setAskKind({ from, to: id, kinds });
        },
      });
      return;
    }
    setPick({ node: id });
  }

  const reasonText = (e: unknown) => {
    switch (wireReason(e)) {
      case 'builtin_path': return copy('cutRefused');
      case 'builtin_kinds': return copy('linkRefused');
      case 'no_link': return copy('noLink');
      default: return undefined;
    }
  };
  const stalled = g?.edges.filter(e => e.moved === 0 && !e.feedback) ?? [];
  const cuts = g?.cuts ?? [];

  // The side: what is picked, or the state of the whole map.
  const side = !g ? null : node ? <>
    <div className="flex items-start gap-2">
      <div className="min-w-0 flex-1">
        <div className="flex flex-wrap items-center gap-2"><h2 className="text-lg font-semibold">{node.name}</h2>{!node.builtin && <Badge tone="primary" size="sm">{copy('own')}</Badge>}{!node.installed && <Badge size="sm">{copy('notInstalled')}</Badge>}</div>
        {node.description && <p className="mt-1 text-sm text-muted-foreground">{node.description}</p>}
      </div>
      <button type="button" aria-label={copy('close')} className="rounded p-1 text-muted-foreground hover:text-foreground" onClick={() => setPick(null)}><X className="h-4 w-4" aria-hidden="true" /></button>
    </div>
    <div className="flex flex-wrap gap-2">
      {node.installed ? <Button size="sm" onClick={() => open(node)}>{copy('openScreen')}<ArrowRight className="h-4 w-4" aria-hidden="true" /></Button>
        : manage && <Button size="sm" loading={install.isPending} onClick={() => install.mutate(node.id)}><Plus className="h-4 w-4" aria-hidden="true" />{copy('install')}</Button>}
      {node.installed && <Button asChild size="sm" variant="ghost"><Link to={moduleSettingsPath(node.id)}><Settings2 className="h-4 w-4" aria-hidden="true" />{copy('settings')}</Link></Button>}
      {node.installed && manage && !node.required && <Button size="sm" variant="ghost" loading={remove.isPending} onClick={() => remove.mutate(node.id)}><X className="h-4 w-4" aria-hidden="true" />{copy('removeModule')}</Button>}
    </div>
    <ErrorCallout error={install.error ?? remove.error} />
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
  </> : edge ? <>
    <div className="flex items-start gap-2">
      <h2 className="min-w-0 flex-1 text-lg font-semibold">{copy('linkTitle', nameOf(edge.from), nameOf(edge.to))}</h2>
      <button type="button" aria-label={copy('close')} className="rounded p-1 text-muted-foreground hover:text-foreground" onClick={() => setPick(null)}><X className="h-4 w-4" aria-hidden="true" /></button>
    </div>
    <p className="text-sm">{copy('carries', edge.kinds.map(words.name).join(', '))}</p>
    <p className="text-sm text-muted-foreground">{edge.moved === null ? copy('notCounted') : copy('movedN', edge.moved)}{edge.waiting ? ` · ${copy('waitingN', edge.waiting)}` : ''}</p>
    {edge.feedback && <p className="text-sm text-muted-foreground">{copy('feedbackNote')}</p>}
    {edge.approval && <p className="text-sm text-muted-foreground">{copy('approvalNote')}</p>}
    {manage && !edge.maybe && (edge.cuttable
      ? <Button size="sm" variant="outline" className="self-start" loading={wire.isPending} onClick={() => wire.mutate({ from: edge.from, to: edge.to, connected: false }, { onSuccess: () => setPick(null) })}><Scissors className="h-4 w-4" aria-hidden="true" />{copy('cut')}</Button>
      : <p className="text-sm text-muted-foreground">{copy('cutRefused')}</p>)}
    {wire.error != null && <ErrorCallout error={wire.error} />}
  </> : <>
    <h2 className="text-base font-semibold">{linking ? copy('linkingTitle') : copy('pickTitle')}</h2>
    <p className="text-sm text-muted-foreground">{linking ? (linking.from ? copy('linkingTo', nameOf(linking.from)) : copy('linkingFrom')) : copy('pickBody')}</p>
    {askKind && <div className="flex flex-col gap-2 rounded-md border border-border p-3">
      <p className="text-sm">{copy('pickKind', nameOf(askKind.from), nameOf(askKind.to))}</p>
      <div className="flex flex-wrap gap-2">{askKind.kinds.map(k => <Button key={k} size="sm" variant="outline" onClick={() => wire.mutate({ ...askKind, connected: true, kind: k })}>{words.name(k)}</Button>)}</div>
      {askKind.kinds.length === 0 && <p className="text-sm text-muted-foreground">{copy('linkRefused')}</p>}
    </div>}
    {wire.error != null && (reasonText(wire.error) ? <p role="alert" className="text-sm text-danger">{reasonText(wire.error)}</p> : <ErrorCallout error={wire.error} />)}
    {cuts.length > 0 && <div className="flex flex-col gap-2">
      <h3 className="text-sm font-medium">{copy('cutsTitle')}</h3>
      <ul className="space-y-1 text-sm">{cuts.map(c => <li key={`${c.from}>${c.to}`} className="flex items-center gap-2">
        <span className="min-w-0 flex-1">{nameOf(c.from)} → {nameOf(c.to)}</span>
        {manage && <Button size="sm" variant="ghost" onClick={() => wire.mutate({ from: c.from, to: c.to, connected: true })}><RotateCcw className="h-4 w-4" aria-hidden="true" />{copy('restore')}</Button>}
      </li>)}</ul>
    </div>}
    {stalled.length > 0 && <div className="flex flex-col gap-2">
      <h3 className="text-sm font-medium">{copy('stalledTitle')}</h3>
      <ul className="space-y-1 text-sm">{stalled.map(e => <li key={`${e.from}-${e.to}-${e.kind}`} className="flex gap-2"><AlertTriangle className="mt-0.5 h-4 w-4 shrink-0 text-danger" aria-hidden="true" /><button type="button" className="text-left underline-offset-2 hover:underline" onClick={() => setPick({ node: e.from })}>{copy('stalledLine', nameOf(e.from), nameOf(e.to), words.name(e.kind))}</button></li>)}</ul>
    </div>}
    {g.loose.some(l => l.side === 'input') && <div className="flex flex-col gap-2">
      <h3 className="text-sm font-medium">{copy('brokenTitle')}</h3>
      <ul className="space-y-1 text-sm">{g.loose.filter(l => l.side === 'input').map(l => <li key={`${l.module}-${l.kind}`} className="flex gap-2"><AlertTriangle className="mt-0.5 h-4 w-4 shrink-0 text-danger" aria-hidden="true" /><button type="button" className="text-left underline-offset-2 hover:underline" onClick={() => setPick({ node: l.module })}>{copy('unfedLine', nameOf(l.module), words.name(l.kind))}</button></li>)}</ul>
    </div>}
    <p className="text-xs text-muted-foreground">{copy('legendHow')}</p>
  </>;

  const sideOpen = !!pick || overview || !!linking || !!askKind;
  sideOpenRef.current = sideOpen;
  const maxY = drawn ? Math.max(0, ...drawn.nodes.map(n => at(n.id).y)) + H : 0;
  const maxX = drawn ? Math.max(0, ...drawn.nodes.map(n => at(n.id).x)) + W : 0;

  return <div ref={box} className="relative h-[calc(100dvh-3.75rem)] min-h-[420px] w-full overflow-hidden bg-surface-muted/30">
    <TourHere tour="flow" {...pageShown(graph)} />
    <QueryState query={graph}>{g && drawn && <>
      <svg data-tour="flow-map" className="absolute inset-0 h-full w-full touch-none select-none" role="group" aria-label={copy('mapLabel')}
        onPointerDown={e => onDown(e)} onPointerMove={onMove} onPointerUp={onUp} onPointerCancel={onUp}>
        <defs>
          <marker id="flow-arrow" viewBox="0 0 10 10" refX="9" refY="5" markerWidth="7" markerHeight="7" orient="auto-start-reverse"><path d="M0,0 L10,5 L0,10 z" className="fill-muted-foreground" /></marker>
          <marker id="flow-arrow-hot" viewBox="0 0 10 10" refX="9" refY="5" markerWidth="7" markerHeight="7" orient="auto-start-reverse"><path d="M0,0 L10,5 L0,10 z" className="fill-primary" /></marker>
        </defs>
        <g transform={`translate(${view.x},${view.y}) scale(${view.k})`}>
          {drawn.edges.filter(e => feedback || !e.feedback).map((e, i) => {
            const a = at(e.from), b = at(e.to);
            if (!drawn.base[e.from] || !drawn.base[e.to]) return null;
            let d: string; let lx: number; let ly: number;
            if (vertical && (e.feedback || b.y <= a.y)) {
              // Back along the right side, each loop a little further out.
              const out = maxX + 28 + (i % 4) * 14;
              d = `M${a.x + W},${a.y + H / 2} L${out},${a.y + H / 2} L${out},${b.y + H / 2} L${b.x + W + 2},${b.y + H / 2}`;
              lx = out + 10; ly = (a.y + b.y + H) / 2;
            } else if (vertical) {
              const sx = a.x + W / 2, sy = a.y + H, ex = b.x + W / 2, ey = b.y - 2, m = (sy + ey) / 2;
              d = `M${sx},${sy} C${sx},${m} ${ex},${m} ${ex},${ey}`;
              lx = (sx + ex) / 2 + 12; ly = m + 4;
            } else if (e.feedback || b.x <= a.x) {
              // Back along the bottom: a loop under the chain, each one a little lower.
              const low = maxY + 36 + (i % 4) * 14;
              d = `M${a.x + W / 2},${a.y + H} L${a.x + W / 2},${low} L${b.x + W / 2},${low} L${b.x + W / 2},${b.y + H + 2}`;
              lx = (a.x + b.x + W) / 2; ly = low - 6;
            } else {
              const sx = a.x + W, sy = a.y + H / 2, ex = b.x - 2, ey = b.y + H / 2, m = (sx + ex) / 2;
              d = `M${sx},${sy} C${m},${sy} ${m},${ey} ${ex},${ey}`;
              lx = m; ly = (sy + ey) / 2 - 8;
            }
            const key = edgeKey(e);
            const on = !!pick && (('edge' in pick && pick.edge === key) || ('node' in pick && (pick.node === e.from || pick.node === e.to)));
            const dim = !!pick && !on;
            const stalledLine = !e.maybe && e.moved === 0;
            const label = e.moved === null ? '' : String(e.moved);
            return <g key={`${key}${e.maybe ? '?' : ''}`} opacity={dim ? 0.3 : 1}>
              <path d={d} fill="none" strokeWidth={on ? 2.5 : 1.75} strokeOpacity={e.feedback && !on ? 0.6 : 1} strokeDasharray={e.maybe ? '5 5' : e.approval ? '6 4' : stalledLine ? '2 4' : undefined}
                className={on ? 'stroke-primary' : stalledLine ? 'stroke-danger' : 'stroke-muted-foreground'} markerEnd={`url(#${on ? 'flow-arrow-hot' : 'flow-arrow'})`} />
              {!e.maybe && <path d={d} fill="none" stroke="transparent" strokeWidth={16} className="cursor-pointer" role="button" tabIndex={-1}
                aria-label={copy('linkTitle', nameOf(e.from), nameOf(e.to))}
                onPointerDown={ev => ev.stopPropagation()} onClick={ev => { ev.stopPropagation(); setPick({ edge: key }); }} />}
              {label && <text x={lx} y={ly} textAnchor="middle" className={cn('pointer-events-none text-[13px] font-semibold', stalledLine ? 'fill-danger' : 'fill-foreground')} style={{ paintOrder: 'stroke', stroke: 'var(--color-background, #fff)', strokeWidth: 4 }}>{label}</text>}
              {!!e.waiting && <g className="pointer-events-none"><rect x={lx - 15} y={ly + 5} width={30} height={18} rx={9} className="fill-warning" /><text x={lx} y={ly + 18} textAnchor="middle" className="fill-white text-[11px] font-semibold">{e.waiting}</text></g>}
            </g>;
          })}
          {drawn.nodes.map(n => {
            const p = at(n.id), on = !!pick && 'node' in pick && pick.node === n.id;
            const from = linking && linking.from === n.id;
            const waiting = waitingAt(n), missing = unfed(n.id).length;
            const sub = !n.installed ? copy('notInstalled') : waiting ? copy('waitingN', waiting) : n.work ? copy('workN', n.work) : !n.ready ? copy('needsConnection') : '';
            return <g key={n.id} role="button" tabIndex={0} aria-pressed={on} aria-label={sub ? `${n.name}: ${sub}` : n.name} className="cursor-pointer focus:outline-none"
              onPointerDown={e => onDown(e, n.id)} onDoubleClick={() => open(n)}
              onKeyDown={ev => { if (ev.key === 'Enter' || ev.key === ' ') { ev.preventDefault(); if (on) open(n); else choose(n.id); } }}>
              <rect x={p.x} y={p.y} width={W} height={H} rx={12} strokeWidth={on || from ? 2.5 : 1.5} strokeDasharray={n.installed ? (from ? '4 3' : undefined) : '5 4'}
                className={cn(on || from ? 'stroke-primary' : 'stroke-border-strong', n.installed ? 'fill-background' : 'fill-surface')} opacity={n.installed ? 1 : 0.7} />
              <text x={p.x + W / 2} y={sub ? p.y + 28 : p.y + H / 2 + 5} textAnchor="middle" className={cn('pointer-events-none text-[14px] font-semibold', n.installed ? 'fill-foreground' : 'fill-muted-foreground')}>{clip(n.name, 22)}</text>
              {sub && <text x={p.x + W / 2} y={p.y + 48} textAnchor="middle" className={cn('pointer-events-none text-[12px]', waiting || n.work ? 'fill-warning' : 'fill-muted-foreground')}>{clip(sub, 26)}</text>}
              {n.installed && missing > 0 && <g className="pointer-events-none"><circle cx={p.x} cy={p.y + H / 2} r={7} className="fill-danger" /><text x={p.x} y={p.y + H / 2 + 4} textAnchor="middle" className="fill-white text-[10px] font-bold">!</text></g>}
              {!n.builtin && <text x={p.x + W - 10} y={p.y + 15} textAnchor="end" className="pointer-events-none fill-primary text-[10px] font-semibold">{copy('ownShort')}</text>}
            </g>;
          })}
        </g>
      </svg>

      <div className="pointer-events-none absolute inset-x-3 top-3 flex items-center gap-2">
        <h1 className="pointer-events-auto shrink-0 rounded-md bg-background/90 px-3 py-1.5 text-lg font-semibold shadow-xs">{copy('title')}</h1>
        <div data-tour="flow-add" className="pointer-events-auto flex min-w-0 gap-2 overflow-x-auto pb-1 [scrollbar-width:none] [&>*]:shrink-0">
          <Button size="sm" variant={feedback ? 'secondary' : 'outline'} aria-pressed={feedback} onClick={() => setFeedback(v => !v)}>{copy('feedbackToggle')}</Button>
          {manage && <Button size="sm" variant={linking ? 'secondary' : 'outline'} aria-pressed={!!linking} onClick={() => { setLinking(v => (v ? false : { from: null })); setPick(null); setAskKind(null); wire.reset(); }}><Link2 className="h-4 w-4" aria-hidden="true" />{linking ? copy('linkingDone') : copy('linkStart')}</Button>}
          <Button size="sm" variant="outline" aria-pressed={showAll} onClick={() => setShowAll(v => !v)}>{showAll ? copy('hideOthers') : copy('showOthers')}</Button>
          {manage && <Button size="sm" variant="outline" onClick={() => setCreating(true)}><Plus className="h-4 w-4" aria-hidden="true" />{copy('newModule')}</Button>}
          <Button size="sm" variant={overview ? 'secondary' : 'outline'} aria-pressed={overview} onClick={() => { setPick(null); setOverview(v => !v); }}>{copy('stateButton')}{(stalled.length + (g?.loose.filter(l => l.side === 'input').length ?? 0)) > 0 && <span className="ml-1 rounded-full bg-destructive px-1.5 text-xs text-white">{stalled.length + (g?.loose.filter(l => l.side === 'input').length ?? 0)}</span>}</Button>
        </div>
      </div>
      <div className="absolute bottom-3 left-3 flex flex-col gap-1 rounded-md border border-border bg-background/95 p-1 shadow-xs">
        <Button size="sm" variant="ghost" className="h-9 w-9 px-0" aria-label={copy('zoomIn')} onClick={() => zoomAt(1.2, (box.current?.clientWidth ?? 0) / 2, (box.current?.clientHeight ?? 0) / 2)}><Plus className="h-4 w-4" aria-hidden="true" /></Button>
        <Button size="sm" variant="ghost" className="h-9 w-9 px-0" aria-label={copy('zoomOut')} onClick={() => zoomAt(1 / 1.2, (box.current?.clientWidth ?? 0) / 2, (box.current?.clientHeight ?? 0) / 2)}><Minus className="h-4 w-4" aria-hidden="true" /></Button>
        <Button size="sm" variant="ghost" className="h-9 w-9 px-0" aria-label={copy('fit')} onClick={fit}><Maximize2 className="h-4 w-4" aria-hidden="true" /></Button>
        {Object.keys(pos).length > 0 && <Button size="sm" variant="ghost" className="h-9 w-9 px-0" aria-label={copy('resetLayout')} title={copy('resetLayout')} onClick={() => { setPos({}); writePos(workspaceId, {}); }}><RotateCcw className="h-4 w-4" aria-hidden="true" /></Button>}
      </div>
      <aside data-tour="flow-side" aria-live="polite" className={cn(
        'absolute flex min-w-0 flex-col gap-4 overflow-y-auto border border-border bg-background/95 p-4 shadow-md backdrop-blur [overflow-wrap:anywhere]',
        'inset-x-0 bottom-0 max-h-[55%] rounded-t-xl md:inset-x-auto md:bottom-3 md:right-3 md:top-16 md:max-h-none md:w-80 md:rounded-xl',
        !sideOpen && 'hidden',
      )}>{side}</aside>
    </>}</QueryState>
    {manage && <BlueprintDialog open={creating} onClose={() => setCreating(false)} />}
  </div>;
}
