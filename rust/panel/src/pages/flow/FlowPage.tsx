import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { useMutation, useQueryClient } from '@tanstack/react-query';
import {
  Activity, AlertTriangle, AlignCenterHorizontal, AlignCenterVertical, AlignEndHorizontal, AlignEndVertical, AlignHorizontalSpaceAround,
  AlignStartHorizontal, AlignStartVertical, AlignVerticalSpaceAround, ArrowRight, Bot, Boxes, BoxSelect, Clock,
  ChevronsDownUp, ChevronsUpDown, Eye, EyeOff, Group, Hand, Info, Ungroup,
  Link2, ListChecks, Maximize2, Minus, MousePointer2, Plug, Plus, Radio, Redo2, RotateCcw, Route, Scissors, Server,
  Armchair, Settings2, Store, Sparkles, Spline, Undo2, Workflow, X, type LucideIcon,
} from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { Link, useNavigate, useSearchParams } from 'react-router-dom';
import { wireFlow, saveFlowCanvas, type FlowEdge, type FlowNode, type FlowSource, type FlowWant, type FlowWorker, type GraphOut, type WireInput } from '@/api/flow';
import { installModule, removeModule } from '@/api/modules';
import { ApiError } from '@/api/client';
import { useSession } from '@/auth/useSession';
import { ErrorCallout } from '@/components/ErrorCallout';
import { QueryState } from '@/components/QueryState';
import { Badge, Button, DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuTrigger, Input, Popover, PopoverAnchor, cn } from '@/components/ui';
import { kindLabel } from '@/lib/capabilities';
import { isConnectable } from '@/lib/connectors';
import { useOwnCode } from '@/lib/ownCode';
import { boxOfEnd, endOfBox, flowKey, formatLine, isOutside, portNode, useFlowGraph, useKindWords } from '@/lib/flow';
import { ModuleIdentity } from '@/pages/modules/ModuleIdentity';
import { modulePath, moduleSettingsPath, modulesKey, useModules } from '@/lib/modules';
import { can, currentMembership } from '@/lib/roles';
import { ConnectionDetail } from '@/pages/connections/ConnectionDetail';
import { NewConnection } from '@/pages/connections/NewConnection';
import type { CapabilityOut } from '@/api/types';
import { KindMark } from '@/pages/connect/brands';
import { edgeKey, graphLayout, type Point } from './layout';
import { GROUP_COLORS, addGroup, ancestors, bounds, centroid, dissolve, groupNodeId, height, leaves, visibleId, type MapGroup } from './groups';
import { aligned, bendIndex, cutAt, emptyDoc, midOf, suggestionKey, pathOf, readDoc, readLocal, routePoints, snap, writeLocal, type Align, type CanvasDoc } from './canvas';
import { MODULE_ICONS, PlaceMark, PlaceSummary, waitingIn, waitingWords } from '@/layout/place';
import { useMedia } from '../posts/queries';
import { flowPlan, flowRoutes, type Attachment, type FlowPlan, COL, HW, HH } from './flowLayout';
import { Hub, type HubEnd, type HubTopic } from './Hub';
import { LineMap, ViewForm, ViewStrip, viewKey } from './Views';
import { NextCard, type NextModule } from './Next';
import { Suggestion, placeFor, rectAt, suggestAt, type Rect } from './Suggest';
import { useAddable } from '@/pages/showcase/items';
import { Jobs } from './Jobs';
import { ModuleRunner } from './ModuleRecords';
import { AddPort } from './AddPort';
import { useFlowCopy } from './copy';
import { TourHere, pageShown } from '@/tour/TourProvider';
import { useTabTitle } from '@/lib/tabTitle';

/** The knowledge base: the middle of the map, since nearly everything reads it. */
const CENTER = 'strategy';
const R = 32;
const R_CENTER = 46;
const R_SOURCE = 22;
const R_GROUP = 40;
const R_DOCKED = 16;
/** How far an arrow key moves the picked boxes. */
const GRID_STEP = 10;

/** One line per pair of boxes, with every kind that flows between them. */
export interface DrawnEdge {
  from: string; to: string; kinds: string[]; waiting: number | null; moved: number | null;
  native: boolean; approval: boolean; cuttable: boolean; maybe: boolean; source?: boolean;
  /** The line from what sits in a module's worker place to the module. */
  seat?: boolean;
}

/** The edges a module that is not installed would get, by the same rule the server draws them. */
function wouldConnect(g: GraphOut, ghost: FlowNode): DrawnEdge[] {
  const out: DrawnEdge[] = [];
  const base = { waiting: null, moved: null, native: false, approval: false, cuttable: false, maybe: true };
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
      approval: !!e.approval, cuttable: true, maybe: false,
    };
    d.kinds.push(e.kind);
    if (e.waiting !== null) d.waiting = (d.waiting ?? 0) + e.waiting;
    if (e.moved !== null && e.moved !== undefined) d.moved = (d.moved ?? 0) + e.moved;
    d.native = d.native && e.native;
    d.approval = d.approval || !!e.approval;
    by.set(key, d);
  }
  return [...by.values()];
}

function clip(text: string, max: number) { return text.length > max ? `${text.slice(0, max - 1)}…` : text; }
/** A line whose records wait untaken while its producer put none down in the window: they have waited longer than it. Only this is drawn as trouble; a quiet line is not. */
function stuck(e: { moved?: number | null; waiting?: number | null; feedback?: boolean; maybe?: boolean }) { return !e.maybe && !e.feedback && e.moved === 0 && (e.waiting ?? 0) > 0; }
const srcId = (s: FlowSource) => `src:${s.capability_id}`;
const wantId = (w: FlowWant) => `want:${w.module}:${w.requirement}`;
const wkId = (w: FlowWorker) => `wk:${w.id}`;
/** What the map shows for how often a scheduled agent runs. */
function everyWords(minutes: number) {
  if (minutes % 1440 === 0) return (minutes === 1440 ? 'daily' : `every ${minutes / 1440} days`);
  if (minutes % 60 === 0) return (minutes === 60 ? 'hourly' : `every ${minutes / 60} h`);
  return `every ${minutes} min`;
}

type Pick = { node: string } | { edge: string } | { source: string } | { want: string } | { group: string } | { worker: string } | null;
type Panel = 'state' | 'jobs' | 'addSource' | null;
interface View { x: number; y: number; k: number }
/** One step a person can take back: a change of the arrangement, or a link put on or taken off. */
type Step = { doc: CanvasDoc; after: CanvasDoc } | { wire: WireInput; back: WireInput };
interface Menu { x: number; y: number; target: { node: string } | { edge: string } | null }

/** Whether a key press belongs to a field being typed in, not to the map. */
function typing(e: KeyboardEvent) {
  const el = e.target as HTMLElement | null;
  return !!el && (el.tagName === 'INPUT' || el.tagName === 'TEXTAREA' || el.tagName === 'SELECT' || el.isContentEditable);
}

/** The reason the server gave for refusing a wiring, if it gave one. */
function wireReason(e: unknown): string | undefined {
  if (e instanceof ApiError) {
    const r = (e.details as { reason?: unknown } | undefined)?.reason;
    return typeof r === 'string' ? r : undefined;
  }
  return undefined;
}

/** Kinds that serve whatever a person links them to, not one kind of module's work. */
/** What only feeds or takes, by its group: a tool, another service, a shop. */
const SOURCE_GROUPS = ['tool', 'third_party', 'commerce'];
const GENERIC_SOURCE = ['tool_mcp', 'shop_mcp', 'other'];

/** A round icon button of the map's bar: the icon only, its name as a tooltip. */
/** The longest straight stretch of a line: where its count reads best. */
const longest = (pts: Point[]) => pts.slice(1).map((p, i) => [pts[i], p]).sort((a, b) => Math.hypot(b[1].x - b[0].x, b[1].y - b[0].y) - Math.hypot(a[1].x - a[0].x, a[1].y - a[0].y))[0] ?? pts;
/** A square line with its corners eased. */
function roundPath(pts: Point[], r = 6) {
  let d = `M${pts[0].x},${pts[0].y}`;
  for (let i = 1; i < pts.length - 1; i++) {
    const p = pts[i], a = pts[i - 1], b = pts[i + 1];
    const la = Math.hypot(a.x - p.x, a.y - p.y) || 1, lb = Math.hypot(b.x - p.x, b.y - p.y) || 1, q = Math.min(r, la / 2, lb / 2);
    d += ` L${p.x + (a.x - p.x) * q / la},${p.y + (a.y - p.y) * q / la} Q${p.x},${p.y} ${p.x + (b.x - p.x) * q / lb},${p.y + (b.y - p.y) * q / lb}`;
  }
  const e = pts[pts.length - 1];
  return `${d} L${e.x},${e.y}`;
}

/** One tool of the map, in the bar at its foot. */
function Tool({ label, icon: I, pressed, badge = 0, disabled, onClick }: { label: string; icon: LucideIcon; pressed?: boolean; badge?: number; disabled?: boolean; onClick: () => void }) {
  return <Button size="sm" variant="ghost" className={cn('relative h-10 w-10 rounded-md px-0 md:h-8 md:w-8', pressed && 'bg-surface-muted text-primary')} aria-label={label} title={label} aria-pressed={pressed} disabled={disabled} onClick={onClick}>
    <I className="h-4 w-4" aria-hidden="true" />
    {badge > 0 && <span aria-hidden="true" className="absolute -right-1 -top-1 min-w-4 rounded-full bg-primary px-1 text-center text-xs font-semibold leading-4 text-primary-foreground">{badge}</span>}
  </Button>;
}

export { sourceKey } from '@/pages/connections/OwnSourceForm';

/**
 * Akış, the home page (owner requests 2026-12-11): the whole screen is a graph of everything the
 * workspace runs, the knowledge base in the middle. Modules and sources (connected accounts, MCP
 * tools, and what a module still needs connected) are boxes a person drags, links are put on and
 * taken off right here, and a module opens its own screen.
 */
export function FlowPage() {
  const copy = useFlowCopy();
  useTabTitle(copy('title'));
  const { t } = useTranslation();
  const words = useKindWords();
  const graph = useFlowGraph();
  const session = useSession();
  const workspaceId = session.data?.current_workspace;
  const active = currentMembership(session.data)?.workspace_status === 'active';
  const manage = active && can(session.data, 'capabilities.manage');
  const navigate = useNavigate();
  const client = useQueryClient();
  const [pick, setPick] = useState<Pick>(null);
  const [sel, setSel] = useState<string[]>([]);
  // `?add=source&to=<module>` (a module page's "Kaynak ekle") opens the sources that module can use.
  const [params, setParams] = useSearchParams();
  const [panel, setPanel] = useState<Panel>(() => (params.get('add') === 'source' ? 'addSource' : null));
  useEffect(() => {
    // The old "Modül ekle" links: modules are added in the showcase now.
    if (params.get('add') === 'module') navigate('/showcase', { replace: true });
    else if (params.has('add') || params.has('to')) setParams((p) => { const n = new URLSearchParams(p); n.delete('add'); n.delete('to'); return n; }, { replace: true });
  }, [params, setParams, navigate]);
  const registry = useModules();
  const shelf = registry.data?.shelf;
  const closed = useOwnCode().data?.closed;
  const [showAll, setShowAll] = useState(false);
  const phone = useMedia('(max-width: 767px)');
  const [linking, setLinking] = useState<false | { from: string | null; seat?: boolean }>(false);
  const [askKind, setAskKind] = useState<{ from: string; to: string; kinds: string[] } | null>(null);
  // The module whose details a person asked for; they close with it.
  const [details, setDetails] = useState<string | null>(null);
  useEffect(() => { if (!pick) setDetails(null); }, [pick]);
  // A connection begun in a module's view goes on on the map.
  const linkOnMap = useRef(false);
  // The module opened from the map: only it and what touches it. In the address, so back returns to the map.
  const hubId = params.get('module');
  // One line of work instead of the whole map, in the address too.
  const viewParam = params.get('view');
  const setLine = (key: string | null, replace = false) => setParams(p => { const n = new URLSearchParams(p); if (key) n.set('view', key); else n.delete('view'); n.delete('piece'); return n; }, { replace });
  /** A piece followed on the line of work, by one of its records. */
  const setPiece = (id: string | null) => setParams(p => { const n = new URLSearchParams(p); if (id) n.set('piece', id); else n.delete('piece'); return n; }, { replace: true });
  const [naming, setNaming] = useState<false | 'new' | 'edit'>(false);
  const setHub = (id: string | null) => setParams(p => { const n = new URLSearchParams(p); if (id) n.set('module', id); else n.delete('module'); return n; });
  // Another view, by a button or by the browser's own back: what was open over the last one closes.
  const shownNow = `${hubId ?? ''}|${viewParam ?? ''}`;
  const viewed = useRef(shownNow);
  useEffect(() => {
    if (viewed.current === shownNow) return;
    viewed.current = shownNow;
    if (linkOnMap.current) { linkOnMap.current = false; return; }
    setSel([]); setPick(null); setPanel(null); setLinking(false); setAskKind(null);
  }, [shownNow]);
  const [view, setView] = useState<View>({ x: 0, y: 0, k: 1 });
  const [tool, setTool] = useState<'select' | 'hand'>(() => (typeof window !== 'undefined' && window.matchMedia?.('(pointer: coarse)').matches ? 'hand' : 'select'));
  const [menu, setMenu] = useState<Menu | null>(null);
  // A source added from a module: only what that module can use is offered.
  const [scope, setScope] = useState<string | null>(() => (params.get('add') === 'source' ? params.get('to') : null));
  /** Where on that module: a topic of it, or the accounts it acts through; null: wherever it fits. */
  const [slot, setSlot] = useState<{ kind: string; side: 'input' | 'output' } | 'account' | null>(null);
  const topicSlot = slot === 'account' ? null : slot;
  useEffect(() => { if (panel !== 'addSource') { setScope(null); setSlot(null); } }, [panel]);
  const [marquee, setMarquee] = useState<{ a: Point; b: Point } | null>(null);
  const box = useRef<HTMLDivElement>(null);
  const sideOpenRef = useRef(false);
  const stripRef = useRef(false);
  const addable = useAddable(manage);
  /** The suggestions drawn beside the ends: the map is fitted with them. */
  const besideRef = useRef<Rect[]>([]);
  const space = useRef(false);

  // The arrangement: kept on the device at once and on the server shortly after, every change a step back.
  const [docRaw, setDocState] = useState<CanvasDoc>(() => readLocal(workspaceId) ?? emptyDoc());
  const docRef = useRef(docRaw);
  docRef.current = docRaw;
  /** The work lays the map out unless a person chose to place the boxes themselves. */
  const flowMode = docRaw.mode !== 'free';
  const dirty = useRef(false);
  const past = useRef<Step[]>([]);
  const future = useRef<Step[]>([]);
  const [, bump] = useState(0);
  const live = (next: CanvasDoc) => { dirty.current = true; docRef.current = next; setDocState(next); };
  const change = (next: CanvasDoc, before: CanvasDoc = docRef.current) => {
    live(next);
    past.current.push({ doc: before, after: next });
    if (past.current.length > 100) past.current.shift();
    future.current = [];
    bump(n => n + 1);
  };
  const edit = (f: (d: CanvasDoc) => CanvasDoc) => change(f(docRef.current));
  const loaded = useRef(false);
  // Changes not yet on the server: while there are any, what the server says never overwrites them.
  const pending = useRef(0);
  const adopt = (d: CanvasDoc) => {
    if (JSON.stringify(d) === JSON.stringify(docRef.current)) return;
    docRef.current = d;
    setDocState(d);
  };
  useEffect(() => {
    if (!graph.data) return;
    const first = !loaded.current;
    loaded.current = true;
    if (first && dirty.current) return;
    // The same map everywhere (owner 2026-12-11): what another device or tab kept shows here too.
    if (graph.data.canvas) { if (!pending.current && !gesture.current) adopt(readDoc(graph.data.canvas)); return; }
    if (!first) return;
    // Nothing kept on the server yet: this device's arrangement becomes everyone's.
    const local = readLocal(workspaceId);
    if (local) live(local);
  }, [graph.data, workspaceId]);
  // Saved shortly after the last change, and at once when the map is left.
  const unsaved = useRef<CanvasDoc | null>(null);
  const saveTimer = useRef<number | undefined>(undefined);
  const flush = () => {
    window.clearTimeout(saveTimer.current);
    const sent = unsaved.current;
    if (!sent) return;
    unsaved.current = null;
    void saveFlowCanvas(sent as unknown as Record<string, unknown>)
      .then(() => {
        client.setQueryData<GraphOut>(flowKey(workspaceId), old => (old ? { ...old, canvas: sent as unknown as Record<string, unknown> } : old));
        tell();
      })
      .catch(() => undefined)
      .finally(() => { pending.current = Math.max(0, pending.current - 1); });
  };
  const flushRef = useRef(flush);
  flushRef.current = flush;
  useEffect(() => () => flushRef.current(), []);
  useEffect(() => {
    if (!dirty.current) return;
    dirty.current = false;
    writeLocal(workspaceId, docRaw);
    if (!manage) return;
    if (!unsaved.current) pending.current += 1;
    unsaved.current = docRaw;
    window.clearTimeout(saveTimer.current);
    saveTimer.current = window.setTimeout(() => flushRef.current(), 600);
  }, [docRaw, workspaceId, manage]);
  // Other tabs in this browser hear of a change at once; other devices on the next refresh.
  const channel = useRef<BroadcastChannel | null>(null);
  const tell = () => { try { channel.current?.postMessage('changed'); } catch { /* closed */ } };
  useEffect(() => {
    if (typeof BroadcastChannel === 'undefined') return;
    const ch = new BroadcastChannel(`jeeta.flow.${workspaceId ?? 'none'}`);
    channel.current = ch;
    ch.onmessage = () => { void client.invalidateQueries({ queryKey: flowKey(workspaceId) }); };
    return () => { ch.close(); channel.current = null; };
  }, [workspaceId, client]);

  const refresh = async (v: string | null | undefined) => {
    await Promise.all([client.invalidateQueries({ queryKey: modulesKey(v) }), client.invalidateQueries({ queryKey: flowKey(v) })]);
    tell();
  };
  const install = useMutation({ mutationFn: (id: string) => installModule(id), onSuccess: () => refresh(workspaceId) });
  const remove = useMutation({ mutationFn: (id: string) => removeModule(id), onSuccess: () => { setPick(null); return refresh(workspaceId); } });
  const wire = useMutation({
    mutationFn: (input: WireInput) => wireFlow(input),
    onSuccess: (g) => { client.setQueryData(flowKey(workspaceId), g); setAskKind(null); void refresh(workspaceId); },
  });
  /** A link put on or taken off, as a step that can be taken back. */
  const wireStep = (input: WireInput, back: WireInput, opts?: { onSuccess?: () => void; onError?: (e: unknown) => void }) =>
    wire.mutate(input, {
      onSuccess: () => { past.current.push({ wire: input, back }); future.current = []; bump(n => n + 1); opts?.onSuccess?.(); },
      onError: opts?.onError,
    });
  const undo = () => {
    const s = past.current.pop();
    if (!s) return;
    if ('doc' in s) live(s.doc); else wire.mutate(s.back);
    future.current.push(s);
    bump(n => n + 1);
  };
  const redo = () => {
    const s = future.current.pop();
    if (!s) return;
    if ('doc' in s) live(s.after); else wire.mutate(s.wire);
    past.current.push(s);
    bump(n => n + 1);
  };

  // An agent or a tool on a topic by itself is the end of a line like a module: the line meets its box.
  const g = useMemo(() => graph.data && {
    ...graph.data,
    edges: graph.data.edges.map(e => ({ ...e, from: boxOfEnd(e.from), to: boxOfEnd(e.to) })),
    cuts: graph.data.cuts?.map(c => ({ ...c, from: boxOfEnd(c.from), to: boxOfEnd(c.to) })),
  }, [graph.data]);
  const byItself = useMemo(() => new Set((g?.outside ?? []).map(o => boxOfEnd(o.id))), [g]);
  const gone = useMemo(() => new Set(docRaw.hidden), [docRaw.hidden]);
  const modelReply = copy('modelReply'), modelDraft = copy('modelDraft');
  const drawn = useMemo(() => {
    if (!g) return null;
    const nodes = g.nodes.filter(n => n.installed || (showAll && !closed?.includes(n.id) && !shelf?.includes(n.id)));
    const edges = grouped(g.edges);
    if (showAll) for (const ghost of nodes.filter(n => !n.installed)) edges.push(...wouldConnect(g, ghost));
    const shown = new Set(nodes.map(n => n.id));
    const sources = (g.sources ?? []).filter(s => s.status !== 'retired');
    const wants = (g.wants ?? []).filter(w => shown.has(w.module));
    const links: DrawnEdge[] = [];
    const base = { kinds: [], waiting: null, moved: null, native: false, approval: false, cuttable: false, maybe: false, source: true };
    for (const s of sources) {
      const seats = (s.seats ?? []).filter(f => shown.has(f));
      for (const m of seats) links.push({ ...base, seat: true, from: srcId(s), to: m });
      for (const m of s.feeds.filter(f => shown.has(f) && !seats.includes(f))) links.push({ ...base, from: srcId(s), to: m });
    }
    for (const w of wants) links.push({ ...base, maybe: true, from: wantId(w), to: w.module });
    // A model is named by the job it does here; two jobs may run the same model.
    const roles: Record<string, string> = { 'model:reply': modelReply, 'model:draft': modelDraft };
    const workers = (g.workers ?? []).map(w => (w.kind === 'model' && roles[w.id] ? { ...w, name: `${roles[w.id]} · ${w.model ?? w.name}` } : w));
    for (const w of workers) {
      const seats = (w.seats ?? []).filter(f => shown.has(f));
      for (const m of seats) links.push({ ...base, seat: true, from: wkId(w), to: m });
      for (const m of w.feeds.filter(f => shown.has(f) && !seats.includes(f))) links.push({ ...base, from: wkId(w), to: m });
    }
    const ids = [...nodes.map(n => n.id), ...sources.map(srcId), ...wants.map(wantId), ...workers.map(wkId)];
    const small = new Set([...sources.map(srcId), ...wants.map(wantId), ...workers.map(wkId)]);
    // What serves a module stands under it: a source under the modules it is used by or sits in, a
    // model under the module that asks it, an agent under the module it sits in (or the one module
    // it works in). An agent that only called tools here and there has no place in the work yet.
    const shownIds = new Set(nodes.map(n => n.id));
    const attachments: Attachment[] = [
      ...sources.map(s => ({ id: srcId(s), homes: [...new Set([...(s.seats ?? []), ...s.feeds])].filter(m => shownIds.has(m)) })),
      ...wants.map(w => ({ id: wantId(w), homes: [w.module] })),
      ...workers.map(w => {
        const seats = (w.seats ?? []).filter(m => shownIds.has(m));
        const feeds = w.feeds.filter(m => shownIds.has(m));
        return { id: wkId(w), homes: w.kind === 'model' ? feeds : seats.length ? seats : feeds.length === 1 ? feeds : [] };
      }),
    ].filter(a => !byItself.has(a.id));
    const flowLinks = [...g.edges.map(e => ({ from: e.from, to: e.to, feedback: !!e.feedback })), ...edges.filter(e => e.maybe).map(e => ({ from: e.from, to: e.to }))];
    const plan: FlowPlan = flowPlan([...nodes.map(n => n.id), ...ids.filter(id => byItself.has(id))], flowLinks, attachments, phone);
    const base0 = flowMode ? plan.pos : graphLayout(ids, [...edges, ...links], CENTER, small);
    return { nodes, edges, sources, wants, workers, links, base: base0, plan };
  }, [g, byItself, showAll, closed, shelf, flowMode, modelReply, modelDraft, phone]);
  /** The arrangement drawn: in flow layout the plan's places, no person's groups or bends. */
  const doc = useMemo<CanvasDoc>(() => (flowMode && drawn ? { ...docRaw, pos: drawn.plan.pos, groups: [], bends: {} } : docRaw), [flowMode, drawn, docRaw]);
  const plan = flowMode ? drawn?.plan ?? null : null;
  /** Every module link routed at once, each on its own lanes. */
  const routes = useMemo(() => (plan && drawn ? flowRoutes(plan, drawn.edges.filter(e => !gone.has(e.from) && !gone.has(e.to))) : null), [plan, drawn, gone]);
  const plain = useCallback((id: string) => doc.pos[id] ?? drawn?.base[id] ?? { x: 0, y: 0 }, [doc.pos, drawn]);
  // What is on the map (not taken off it), and where a folded group's boxes are drawn: as the group's one box.
  const onMap = useMemo(() => new Set(drawn ? Object.keys(drawn.base).filter(id => !gone.has(id)) : []), [drawn, gone]);
  const vis = useMemo(() => visibleId(doc.groups, onMap), [doc.groups, onMap]);
  const membersOn = useCallback((grp: MapGroup) => leaves(doc.groups, grp).filter(m => onMap.has(m)), [doc.groups, onMap]);
  const at = useCallback((id: string): Point => {
    if (id.startsWith('grp:')) {
      const grp = doc.groups.find(x => groupNodeId(x) === id);
      return grp ? centroid(membersOn(grp).map(plain)) : { x: 0, y: 0 };
    }
    return plain(id);
  }, [doc.groups, membersOn, plain]);
  /** Under a module in the flow layout, what serves it is drawn small, beside its fellows. */
  const docked = (id: string) => !!plan && !!plan.home[id];
  const radius = (id: string) => (id === CENTER && !plan ? R_CENTER : id.startsWith('grp:') ? R_GROUP : docked(id) ? R_DOCKED : byItself.has(id) ? R : id.startsWith('src:') || id.startsWith('want:') || id.startsWith('wk:') ? R_SOURCE : R);
  /** The boxes drawn now: each box on the map, or the folded group that holds it. */
  const shownIds = useMemo(() => [...new Set([...onMap].map(vis))], [onMap, vis]);
  /** The boxes a selected item moves: a group moves its members. */
  const members = useCallback((id: string) => {
    if (!id.startsWith('grp:')) return [id];
    const grp = doc.groups.find(x => groupNodeId(x) === id);
    return grp ? membersOn(grp) : [];
  }, [doc.groups, membersOn]);
  const expand = (ids: string[]) => [...new Set(ids.flatMap(members))];

  // Fit the map to the screen the first time it is drawn, and on demand.
  const fitTo = useRef<View | null>(null);
  const fit = useCallback(() => {
    const show = (v: View) => { fitTo.current = v; setView(v); };
    if (!drawn || !box.current) return;
    const ids = shownIds;
    if (ids.length === 0) return;
    const ps = ids.map(id => at(id));
    const pad = plan?.upright ? HW + 14 : HW + 58;
    // In the flow layout the ends where the work stops stick out to the right of the last modules.
    const minX = Math.min(...ps.map(p => p.x)) - pad, maxX = Math.max(...ps.map(p => p.x + pad), ...besideRef.current.map(r => r.right + 14));
    const minY = Math.min(...ps.map(p => p.y)) - pad, maxY = Math.max(...ps.map(p => p.y + pad + 20), ...besideRef.current.map(r => r.bottom + 14));
    const { clientWidth: cw, clientHeight: ch } = box.current;
    const wide = cw >= 768;
    const top = stripRef.current ? 112 : 60;
    const room = { w: Math.max(200, cw - (wide && sideOpenRef.current ? 360 : 16)), h: Math.max(200, ch - top - 12) };
    // Down a phone the map is as wide as the screen and read by scrolling, from its first step.
    if (plan?.upright) {
      // The lines that run beside the cards count too, so none is cut off at the edge.
      const xs = [minX, maxX, ...plan.islands.flatMap(i => [i.left, i.right]), ...[...(routes?.values() ?? [])].flat().flatMap(p => [p.x - 12, p.x + 12])];
      const left = Math.min(...xs), right = Math.max(...xs);
      const k = Math.min(1.1, Math.max(0.25, room.w / (right - left)));
      const tall = (maxY - minY) * k;
      show({ k, x: 8 + (room.w - (right - left) * k) / 2 - left * k, y: top + Math.max(0, (room.h - tall) / 2) - minY * k });
      return;
    }
    const k = Math.min(1.25, Math.max(0.25, Math.min(room.w / (maxX - minX), room.h / (maxY - minY))));
    show({ k, x: 8 + (room.w - (maxX - minX) * k) / 2 - minX * k, y: top + (room.h - (maxY - minY) * k) / 2 - minY * k });
  }, [drawn, at, shownIds, plan, routes]);
  const fitted = useRef(false);
  /** How many modules ran when one was added at an end: once it stands on the map, the whole map is shown again. */
  const grown = useRef<number | null>(null);
  const running = g?.nodes.filter(n => n.installed).length ?? 0;
  useEffect(() => { if (grown.current !== null && running > grown.current) { grown.current = null; fit(); } }, [running, fit]);
  /** The module whose end is being added to. */
  const [endId, setEndId] = useState<string | null>(null);
  // A new layout is fitted to the screen at once.
  const lastMode = useRef(`${flowMode}${phone}`);
  useEffect(() => { if (lastMode.current !== `${flowMode}${phone}`) { lastMode.current = `${flowMode}${phone}`; window.setTimeout(fit, 0); } }, [flowMode, phone, fit]);
  const setMode = (mode: 'flow' | 'free') => { edit(d => ({ ...d, mode: mode === 'free' ? 'free' : undefined })); clearSel(); };
  useEffect(() => {
    if (drawn && !fitted.current && box.current?.clientWidth) { fitted.current = true; fit(); }
  }, [drawn, fit]);

  // Selecting: a tap picks one box, shift (or ctrl/cmd) adds and takes away, a drag on the empty map draws a frame.
  const pickOf = (id: string): Pick => (id.startsWith('src:') ? { source: id } : id.startsWith('wk:') ? { worker: id } : id.startsWith('want:') ? { want: id } : id.startsWith('grp:') ? { group: id.slice(4) } : { node: id });
  const selectOnly = (id: string) => { setSel([id]); setPanel(null); setPick(pickOf(id)); };
  const toggle = (id: string) => {
    const next = sel.includes(id) ? sel.filter(x => x !== id) : [...sel, id];
    setSel(next);
    setPanel(null);
    setPick(next.length === 1 ? pickOf(next[0]) : null);
  };
  const clearSel = () => { setSel([]); setPick(null); };
  const selectAll = () => { setSel(shownIds); setPick(null); setPanel(null); };

  const groupSel = () => {
    // Boxes and whole groups both go in: a group picked with others becomes a group inside the new one.
    const ids = [...new Set(sel)].filter(id => !id.startsWith('grp:') || docRef.current.groups.some(x => groupNodeId(x) === id));
    if (ids.length === 0) return;
    const id = `${Date.now().toString(36)}${Math.random().toString(36).slice(2, 6)}`;
    const n = docRef.current.groups.length;
    edit(d => ({ ...d, groups: addGroup(d.groups, { id, name: `${copy('groupNoun')} ${n + 1}`, color: GROUP_COLORS[n % GROUP_COLORS.length].hex, members: ids, collapsed: false }) }));
    setSel([`grp:${id}`]);
    setPanel(null);
    setPick({ group: id });
  };
  const ungroupSel = () => {
    const ids = new Set(sel);
    const hit = (grp: MapGroup) => ids.has(groupNodeId(grp)) || grp.members.some(m => ids.has(m));
    const gone = docRef.current.groups.filter(hit).map(groupNodeId);
    if (!gone.length) return;
    edit(d => ({ ...d, groups: dissolve(d.groups, new Set(gone)) }));
    clearSel();
  };
  const updateGroup = (id: string, patch: Partial<MapGroup>) => edit(d => ({ ...d, groups: d.groups.map(x => (x.id === id ? { ...x, ...patch } : x)) }));
  const alignSel = (how: Align) => {
    const out = aligned(expand(sel), plain, how);
    if (Object.keys(out).length) edit(d => ({ ...d, pos: { ...d.pos, ...out } }));
  };
  const nudge = (dx: number, dy: number) => {
    const ids = expand(sel);
    if (!ids.length) return;
    edit(d => ({ ...d, pos: { ...d.pos, ...Object.fromEntries(ids.map(m => { const p = plain(m); return [m, { x: p.x + dx, y: p.y + dy }]; })) } }));
  };
  const bendsOf = (key: string) => doc.bends[key] ?? [];
  const clearBends = (key: string) => edit(d => { const bends = { ...d.bends }; delete bends[key]; return { ...d, bends }; });
  const toggleRoute = () => edit(d => ({ ...d, route: d.route === 'square' ? 'straight' : 'square' }));
  const restoreHidden = () => edit(d => ({ ...d, hidden: [] }));

  /** Takes a drawn line off, undone in one step. */
  const cutEdge = (e: DrawnEdge) => {
    const ends = { from: endOfBox(e.from), to: endOfBox(e.to) };
    wireStep({ ...ends, connected: false }, { ...ends, connected: true, ...(e.kinds.length === 1 ? { kind: e.kinds[0] } : {}) }, { onSuccess: () => setPick(null) });
  };
  /** Del: a picked link is taken off (when it may be); picked boxes leave the map, a picked group comes apart. */
  const removeSel = () => {
    if (pick && 'edge' in pick && drawn) {
      const e = drawn.edges.find(x => edgeKey(x) === pick.edge);
      if (e && manage && e.cuttable && !e.maybe) {
        cutEdge(e);
      }
      return;
    }
    if (!sel.length) return;
    const groupIds = sel.filter(id => id.startsWith('grp:'));
    const boxes = sel.filter(id => !id.startsWith('grp:'));
    edit(d => ({ ...d, groups: dissolve(d.groups, new Set(groupIds)), hidden: [...new Set([...d.hidden, ...boxes])] }));
    clearSel();
  };

  // Panning, pinching, wheel zoom, framing, dragging boxes and bending lines: one pointer model for mouse and touch.
  const pointers = useRef(new Map<number, Point>());
  const gesture = useRef<{
    kind: 'pan' | 'pinch' | 'marquee' | 'move' | 'edge' | 'bend'; id?: string; start: View; origin: Point; dist?: number; moved: boolean;
    additive?: boolean; starts?: Record<string, Point>; before?: CanvasDoc; edge?: { key: string; from: string; to: string }; index?: number; base?: string[]; timer?: number;
  } | null>(null);
  const zoomAt = (factor: number, cx: number, cy: number) => setView(v => {
    const k = Math.min(2.5, Math.max(0.2, v.k * factor));
    return { k, x: cx - (cx - v.x) * (k / v.k), y: cy - (cy - v.y) * (k / v.k) };
  });
  const zoomMid = (factor: number) => zoomAt(factor, (box.current?.clientWidth ?? 0) / 2, (box.current?.clientHeight ?? 0) / 2);
  const local = (e: { clientX: number; clientY: number }) => {
    const r = box.current!.getBoundingClientRect();
    return { x: e.clientX - r.left, y: e.clientY - r.top };
  };
  const world = (p: Point) => ({ x: (p.x - view.x) / view.k, y: (p.y - view.y) / view.k });
  const openMenu = (p: Point, target: Menu['target']) => setMenu({ x: p.x, y: p.y, target });
  type Target = { box: string } | { edge: DrawnEdge } | { bend: [string, number] };
  const onDown = (e: React.PointerEvent, target?: Target) => {
    if (e.pointerType === 'mouse' && e.button === 2) return;
    (e.currentTarget as Element).setPointerCapture?.(e.pointerId);
    pointers.current.set(e.pointerId, local(e));
    setMenu(null);
    e.stopPropagation();
    if (pointers.current.size === 2) {
      if (gesture.current?.timer) window.clearTimeout(gesture.current.timer);
      const [a, b] = [...pointers.current.values()];
      gesture.current = { kind: 'pinch', start: view, origin: { x: (a.x + b.x) / 2, y: (a.y + b.y) / 2 }, dist: Math.hypot(a.x - b.x, a.y - b.y), moved: true };
      return;
    }
    const origin = local(e);
    const additive = e.shiftKey || e.ctrlKey || e.metaKey;
    const panLike = (e.pointerType === 'mouse' && e.button === 1) || space.current || tool === 'hand' || (flowMode && !!target && !('bend' in target));
    if (target && 'box' in target && !panLike) {
      const id = target.box;
      const moving = sel.includes(id) ? sel : [id];
      const starts = Object.fromEntries(expand(moving).map(m => [m, plain(m)]));
      gesture.current = { kind: 'move', id, start: view, origin, moved: false, additive, starts, before: docRef.current };
    } else if (target && 'box' in target) {
      gesture.current = { kind: 'pan', id: target.box, start: view, origin, moved: false, additive };
    } else if (target && 'edge' in target && flowMode) {
      gesture.current = { kind: 'pan', start: view, origin, moved: false, edge: { key: edgeKey(target.edge), from: target.edge.from, to: target.edge.to } };
    } else if (target && 'edge' in target) {
      gesture.current = { kind: 'edge', start: view, origin, moved: false, before: docRef.current, edge: { key: edgeKey(target.edge), from: target.edge.from, to: target.edge.to } };
    } else if (target && 'bend' in target) {
      gesture.current = { kind: 'bend', start: view, origin, moved: false, before: docRef.current, edge: { key: target.bend[0], from: '', to: '' }, index: target.bend[1] };
    } else if (e.pointerType === 'mouse' && e.button === 0 && !panLike) {
      gesture.current = { kind: 'marquee', start: view, origin, moved: false, base: additive ? sel : [] };
    } else {
      gesture.current = { kind: 'pan', start: view, origin, moved: false };
    }
    // A long press on a touch screen opens the same menu a right click does.
    if (e.pointerType !== 'mouse') {
      const g0 = gesture.current;
      g0.timer = window.setTimeout(() => {
        if (gesture.current !== g0 || g0.moved) return;
        gesture.current = null;
        pointers.current.clear();
        const id = target && 'box' in target ? target.box : undefined;
        if (id && !sel.includes(id)) selectOnly(id);
        openMenu(origin, id ? { node: id } : target && 'edge' in target ? { edge: edgeKey(target.edge) } : null);
      }, 550);
    }
  };
  const onMove = (e: React.PointerEvent) => {
    if (!pointers.current.has(e.pointerId) || !gesture.current) return;
    const p = local(e);
    pointers.current.set(e.pointerId, p);
    const g0 = gesture.current;
    if (g0.kind === 'pinch' && pointers.current.size >= 2) {
      const [a, b] = [...pointers.current.values()];
      const dist = Math.hypot(a.x - b.x, a.y - b.y);
      const k = Math.min(2.5, Math.max(0.2, g0.start.k * (dist / (g0.dist || 1))));
      const c = { x: (a.x + b.x) / 2, y: (a.y + b.y) / 2 };
      setView({ k, x: c.x - (g0.origin.x - g0.start.x) * (k / g0.start.k), y: c.y - (g0.origin.y - g0.start.y) * (k / g0.start.k) });
      return;
    }
    const dx = p.x - g0.origin.x, dy = p.y - g0.origin.y;
    if (!g0.moved && Math.hypot(dx, dy) < 6) return;
    if (!g0.moved && g0.timer) window.clearTimeout(g0.timer);
    g0.moved = true;
    const free = e.altKey;
    const put = (q: Point) => (free ? q : { x: snap(q.x), y: snap(q.y) });
    if (g0.kind === 'pan') setView({ ...g0.start, x: g0.start.x + dx, y: g0.start.y + dy });
    else if (g0.kind === 'marquee') {
      setMarquee({ a: g0.origin, b: p });
      const a = world(g0.origin), b = world(p);
      const [x0, x1] = [Math.min(a.x, b.x), Math.max(a.x, b.x)], [y0, y1] = [Math.min(a.y, b.y), Math.max(a.y, b.y)];
      const inside = shownIds.filter(id => { const q = at(id); return q.x >= x0 && q.x <= x1 && q.y >= y0 && q.y <= y1; });
      const next = [...new Set([...(g0.base ?? []), ...inside])];
      setSel(next);
      setPick(next.length === 1 ? pickOf(next[0]) : null);
    } else if (g0.kind === 'move' && g0.starts && g0.before) {
      if (!sel.includes(g0.id!) && !g0.additive) { setSel([g0.id!]); setPick(null); }
      const pos = { ...g0.before.pos };
      for (const [m, sp] of Object.entries(g0.starts)) pos[m] = put({ x: sp.x + dx / view.k, y: sp.y + dy / view.k });
      live({ ...g0.before, pos });
    } else if (g0.kind === 'edge' && g0.edge && g0.before) {
      // Dragging a line bends it: a new bend where it was taken, then moved like any bend.
      const { key, from, to } = g0.edge;
      const bends = [...(g0.before.bends[key] ?? [])];
      const index = bendIndex(at(from), at(to), bends, world(g0.origin));
      bends.splice(index, 0, put(world(p)));
      gesture.current = { ...g0, kind: 'bend', index };
      live({ ...g0.before, bends: { ...g0.before.bends, [key]: bends } });
      setSel([]);
      setPick({ edge: key });
    } else if (g0.kind === 'bend' && g0.edge && g0.before && g0.index !== undefined) {
      const key = g0.edge.key;
      const cur = docRef.current.bends[key] ?? [];
      const bends = cur.map((q, i) => (i === g0.index ? put(world(p)) : q));
      live({ ...docRef.current, bends: { ...docRef.current.bends, [key]: bends } });
    }
  };
  const onUp = (e: React.PointerEvent) => {
    pointers.current.delete(e.pointerId);
    const g0 = gesture.current;
    if (!g0 || pointers.current.size > 0) return;
    if (g0.timer) window.clearTimeout(g0.timer);
    gesture.current = null;
    if (g0.kind === 'marquee') { setMarquee(null); if (!g0.moved && !linking) { clearSel(); setPanel(null); } return; }
    if ((g0.kind === 'move' || g0.kind === 'bend' || g0.kind === 'edge') && g0.moved && g0.before) { change(docRef.current, g0.before); return; }
    if (g0.kind === 'move' && g0.id) { if (g0.additive && !linking) toggle(g0.id); else choose(g0.id); return; }
    if (g0.kind === 'pan' && g0.id && !g0.moved) { if (g0.additive && !linking) toggle(g0.id); else choose(g0.id); return; }
    if (g0.kind === 'pan' && g0.edge && !g0.moved && !linking) { setSel([]); setPanel(null); setPick({ edge: g0.edge.key }); return; }
    if (g0.kind === 'edge' && g0.edge && !linking) { setSel([]); setPanel(null); setPick({ edge: g0.edge.key }); return; }
    if (g0.kind === 'pan' && !g0.moved && !linking) { clearSel(); setPanel(null); }
  };
  useEffect(() => {
    const el = box.current;
    if (!el) return;
    const wheel = (e: WheelEvent) => {
      // What lies over the map scrolls by itself.
      if (!(e.target as Element).closest('svg[data-tour="flow-map"]')) return;
      e.preventDefault();
      const r = el.getBoundingClientRect();
      zoomAt(Math.exp(-e.deltaY * 0.0015), e.clientX - r.left, e.clientY - r.top);
    };
    el.addEventListener('wheel', wheel, { passive: false });
    return () => el.removeEventListener('wheel', wheel);
  }, [g]);

  // The keyboard of a design tool. Read through a ref so the listener always sees this render.
  const keys = useRef<(e: KeyboardEvent) => void>(() => undefined);
  keys.current = (e: KeyboardEvent) => {
    if (typing(e)) return;
    const mod = e.ctrlKey || e.metaKey;
    const k = e.key.toLowerCase();
    // In a module's view the map's own keys rest: Escape closes what is open, then the view.
    if (over && !(mod && (k === 'z' || k === 'y'))) {
      if (e.key !== 'Escape' || e.defaultPrevented) return;
      if (linking) stopLink(); else if (panel || pick) { clearSel(); setPanel(null); } else if (hub) setHub(null); else setLine(null);
      return;
    }
    let done = true;
    if (e.key === ' ') space.current = true;
    else if (e.key === 'Escape') { setMenu(null); if (linking) stopLink(); else { clearSel(); setPanel(null); } }
    else if (mod && k === 'z' && !e.shiftKey) undo();
    else if ((mod && k === 'z' && e.shiftKey) || (mod && k === 'y')) redo();
    else if (mod && k === 'a') selectAll();
    else if (mod && k === 'g' && e.shiftKey && docRef.current.mode === 'free') ungroupSel();
    else if (mod && k === 'g' && docRef.current.mode === 'free') groupSel();
    else if (e.key === 'Delete' || e.key === 'Backspace') removeSel();
    else if (e.key.startsWith('Arrow') && sel.length && docRef.current.mode === 'free') {
      const step = e.shiftKey ? GRID_STEP * 5 : GRID_STEP;
      nudge(e.key === 'ArrowLeft' ? -step : e.key === 'ArrowRight' ? step : 0, e.key === 'ArrowUp' ? -step : e.key === 'ArrowDown' ? step : 0);
    } else if (!mod && (e.key === '+' || e.key === '=')) zoomMid(1.2);
    else if (!mod && e.key === '-') zoomMid(1 / 1.2);
    else if (!mod && (e.key === '!' || (e.shiftKey && e.code === 'Digit1') || k === 'f')) fit();
    else if (!mod && k === 'v') setTool('select');
    else if (!mod && k === 'h') setTool('hand');
    else done = false;
    if (done && e.key !== ' ') e.preventDefault();
  };
  useEffect(() => {
    const down = (e: KeyboardEvent) => keys.current(e);
    const up = (e: KeyboardEvent) => { if (e.key === ' ') space.current = false; };
    window.addEventListener('keydown', down);
    window.addEventListener('keyup', up);
    return () => { window.removeEventListener('keydown', down); window.removeEventListener('keyup', up); };
  }, []);

  const node = g && pick && 'node' in pick ? g.nodes.find(n => n.id === pick.node) ?? null : null;
  const edge = drawn && pick && 'edge' in pick ? drawn.edges.find(e => edgeKey(e) === pick.edge) ?? null : null;
  const source = drawn && pick && 'source' in pick ? drawn.sources.find(s => srcId(s) === pick.source) ?? null : null;
  const want = drawn && pick && 'want' in pick ? drawn.wants.find(w => wantId(w) === pick.want) ?? null : null;
  const worker = drawn && pick && 'worker' in pick ? drawn.workers.find(w => wkId(w) === pick.worker) ?? null : null;
  const scoped = scope ? g?.nodes.find(n => n.id === scope) ?? null : null;
  const group = pick && 'group' in pick ? doc.groups.find(x => x.id === pick.group) ?? null : null;
  const nameOfAny = (id: string) => (id.startsWith('src:') ? drawn?.sources.find(x => srcId(x) === id)?.name : id.startsWith('wk:') ? drawn?.workers.find(x => wkId(x) === id)?.name : id.startsWith('want:') ? copy('connectShort') : undefined) ?? g?.nodes.find(n => n.id === id)?.name ?? (isOutside(endOfBox(id)) ? copy('goneOutside') : id);
  const nameOf = (id: string) => nameOfAny(boxOfEnd(id));
  const untaken = (id: string) => g?.loose.filter(l => l.module === id && l.side === 'output').map(l => l.kind) ?? [];
  const unfed = (id: string) => g?.loose.filter(l => l.module === id && l.side === 'input').map(l => l.kind) ?? [];
  const screenOf = (n: FlowNode) => (n.installed ? modulePath({ id: n.id, builtin: n.builtin, name: n.name, description: n.description, version: '', requirements: [], workflow: [] }) : moduleSettingsPath(n.id));
  const open = (n: FlowNode) => navigate(screenOf(n));
  const installedModules = g?.nodes.filter(n => n.installed) ?? [];

  /** A connection the picker opens (one that needs attention), or one just saved: its own panel. */
  const openSource = (capabilityId: string) => { setPanel(null); setSel([]); setPick({ source: `src:${capabilityId}` }); };
  const connected = (out: CapabilityOut) => {
    const id = out.capability.id;
    if (topicSlot && scope) wire.mutate({ from: `src:${id}`, to: scope, connected: true, ...topicSlot });
    else void client.invalidateQueries({ queryKey: flowKey(workspaceId) });
    openSource(id);
  };
  const startLink = (from: string | null, seat = false) => { setSel([]); setLinking({ from, seat }); setPick(null); setPanel(null); setAskKind(null); wire.reset(); if (over) { linkOnMap.current = true; setParams(p => { const n = new URLSearchParams(p); n.delete('module'); n.delete('view'); n.delete('piece'); return n; }); } };
  /** What a box sits as in a module's worker place: `agent:<key id>` or `src:<capability id>`; null when it cannot sit. */
  const holderOf = (box: string) => (box.startsWith('wk:agent:') ? box.slice(3) : box.startsWith('src:') ? box : null);
  /** A tool sits in the module and nothing tells it what to do there yet: the runner form opens beside it. */
  const seatedTool = (n: FlowNode) => (n.consumes?.length ?? 0) > 0 && (n.seat ?? []).some(h => {
    const s = g?.sources?.find(x => `src:${x.capability_id}` === h);
    return s?.kind_key === 'tool_mcp' && !g?.runners?.some(r => r.capability_id === s.capability_id && r.runner.module_id === n.id && r.runner.enabled);
  });
  /** Puts `box` in module `to`'s worker place, or takes it out. */
  const seatStep = (box: string, to: string, connected: boolean, done?: () => void) => {
    const from = holderOf(box);
    if (!from) return;
    const seat = from.startsWith('src:');
    wire.reset();
    wireStep({ from, to, connected, seat }, { from, to, connected: !connected, seat }, done ? { onSuccess: done } : undefined);
  };
  const stopLink = () => { setLinking(false); setAskKind(null); };

  function choose(id: string) {
    if (id.startsWith('grp:')) { if (!linking) selectOnly(id); return; }
    if (id.startsWith('src:') && linking && !linking.from) { setLinking({ from: id }); return; }
    if (id.startsWith('wk:agent:') && linking && !linking.from) { setLinking({ from: id, seat: true }); return; }
    if (id.startsWith('src:') || id.startsWith('want:') || id.startsWith('wk:')) { if (!linking) selectOnly(id); return; }
    if (linking && g) {
      const target = g.nodes.find(n => n.id === id);
      if (!target?.installed) return;
      if (!linking.from) { setLinking({ from: id }); return; }
      if (linking.from === id) { setLinking({ from: null }); return; }
      const from = linking.from;
      // An agent, or a source picked to sit there, takes the module's worker place.
      if (linking.seat || from.startsWith('wk:')) { seatStep(from, id, true, stopLink); return; }
      // A source goes to any module, as many as a person likes.
      if (from.startsWith('src:')) { wire.reset(); wireStep({ from, to: id, connected: true }, { from, to: id, connected: false }, { onSuccess: () => stopLink() }); return; }
      connect(g.nodes.find(n => n.id === from)!, target);
      return;
    }
    if (g?.nodes.find(n => n.id === id)?.installed) { setHub(id); return; }
    selectOnly(id);
  }
  /** Puts back on the map what a person took off it: a new line is seen. */
  const shown = (ids: string[]) => { if (docRef.current.hidden.some(h => ids.includes(h))) edit(d => ({ ...d, hidden: d.hidden.filter(h => !ids.includes(h)) })); };
  /** A module added at an end is on the map, and the map is fitted to it. */
  const added = (id: string) => { shown([id]); grown.current = installedModules.length; };
  /** Feeds `b` from `a`; what the line carries is asked when both could mean more than one thing. */
  function connect(a: FlowNode, b: FlowNode) {
    const from = a.id, to = b.id;
    wire.reset();
    shown([from, to]);
    wireStep({ from, to, connected: true }, { from, to, connected: false }, {
      onSuccess: () => stopLink(),
      onError: (e) => {
        if (wireReason(e) !== 'kind_needed') return;
        wire.reset();
        setLinking({ from });
        setAskKind({ from, to, kinds: [...new Set([...a.produces, ...(!a.builtin ? b.consumes : [])])] });
      },
    });
  }

  const hub = g?.nodes.find(n => n.id === hubId && n.installed) ?? null;
  const views = g?.views ?? [];
  /** The line of work shown alone; the map while there is none by that name. */
  const alone = views.find(v => viewKey(v) === viewParam) ?? null;
  /** What stands over the map: a module, or one line of work. */
  const over = !!hub || !!alone;
  const lineLinks = useMemo(() => (g ? grouped(g.edges).map(e => ({ from: e.from, to: e.to, kinds: e.kinds, moved: e.moved, waiting: e.waiting, feedback: g.edges.some(x => x.from === e.from && x.to === e.to && x.feedback) })) : []), [g]);
  // A line of work alone says something once there is one, or enough modules to pick from.
  const strip = !!g && !hub && !linking && (views.length > 0 || (manage && installedModules.length > 2));
  stripRef.current = strip;
  /** Who sits in a module, or worked in it last. */
  const whoOf = (n: FlowNode) => {
    const [seat] = n.seat ?? [];
    if (seat) return nameOfAny(seat.startsWith('agent:') ? `wk:${seat}` : seat);
    const last = (w: FlowWorker) => w.worked?.find(x => x.module === n.id)?.at ?? '';
    return drawn?.workers.filter(last).sort((a, b) => last(b).localeCompare(last(a)))[0]?.name ?? '';
  };
  /** What a source is to a module; on a server older than the panel every one is an account. */
  const standOf = (s: FlowSource, module: string) => s.stands ? s.stands.find(x => x.module === module) : s.feeds.includes(module) ? { module, role: 'connection' as const } : undefined;
  /** The module's topics on one side with whoever stands on each: modules, agents and the sources put there. */
  const topicsOf = (n: FlowNode, side: 'in' | 'out'): HubTopic[] => {
    if (!g || !drawn) return [];
    const input = side === 'in', way = input ? 'input' as const : 'output' as const;
    const lines = g.edges.filter(e => (input ? e.to : e.from) === n.id);
    const placed = drawn.sources.flatMap(s => { const at = standOf(s, n.id); return at?.role === 'source' && at.topic && at.side === way ? [{ s, topic: at.topic }] : []; });
    const own = (input ? n.consumes : n.produces) ?? [];
    // What only the accounts bring or take stands on their line above, not as an open need here.
    const byAccounts = new Set([...(n.connection?.brings ?? []), ...(n.connection?.carries ?? [])].map(c => c.kind));
    return [...new Set([...own, ...placed.map(p => p.topic)])].map(kind => {
      const mine = lines.filter(e => e.kind === kind), counts = mine.map(e => e.moved).filter((m): m is number => typeof m === 'number');
      const ends: HubEnd[] = [...mine.map(e => {
        const id = input ? e.from : e.to, box = boxOfEnd(id), module = g.nodes.some(x => x.id === id), Mark = module ? MODULE_ICONS[id] ?? Boxes : box.startsWith('src:') ? Plug : Bot;
        const line = drawn.edges.find(d => !d.maybe && d.from === boxOfEnd(e.from) && d.to === boxOfEnd(e.to));
        return { id, name: nameOfAny(box), mark: <Mark className="h-4 w-4 shrink-0 text-primary" aria-hidden="true" />, open: () => (module ? setHub(id) : (setPanel(null), setPick(pickOf(box)))), cut: line?.cuttable ? () => wireStep({ from: e.from, to: e.to, connected: false, kind }, { from: e.from, to: e.to, connected: true, kind }) : undefined };
      }), ...placed.filter(p => p.topic === kind).map(({ s }) => {
        const from = srcId(s), wire = { from, to: n.id };
        return { id: from, name: s.name, mark: <KindMark kind={s.kind_key} size="sm" />, open: () => { setPanel(null); setPick({ source: from }); }, cut: s.linked?.includes(n.id) ? () => wireStep({ ...wire, connected: false }, { ...wire, connected: true, kind, side: way }) : undefined };
      })];
      const there = new Set(ends.map(e => e.id));
      const offers: NextModule[] = [
        // Any module can be made to take a topic; one of the workspace's own also to give it.
        ...installedModules.filter(x => x.id !== n.id && !there.has(x.id) && (!input || !x.builtin || x.produces.includes(kind))).map(x => {
          const wire = input ? { from: x.id, to: n.id, kind } : { from: n.id, to: x.id, kind };
          return { id: x.id, name: x.name, text: x.description ?? '', Icon: MODULE_ICONS[x.id] ?? Boxes, fits: (input ? x.produces : x.consumes).includes(kind), run: () => { shown([n.id, x.id]); wireStep({ ...wire, connected: true }, { ...wire, connected: false }); } };
        }).sort((a, b) => Number(b.fits) - Number(a.fits)),
        ...drawn.sources.filter(s => !there.has(srcId(s)) && !['connection', 'worker'].includes(standOf(s, n.id)?.role ?? '') && isSource(s)).map(s => {
          const wire = { from: srcId(s), to: n.id }, before = standOf(s, n.id);
          return { id: srcId(s), name: s.name, text: '', Icon: Plug, fits: true, run: () => wireStep({ ...wire, connected: true, kind, side: way }, before ? { ...wire, connected: true, kind: before.topic, side: before.side } : { ...wire, connected: false }) };
        }),
      ];
      // One producer's count is the same on every line out of it; what comes in adds up.
      return { kind, moved: !counts.length ? null : input ? counts.reduce((a, b) => a + b, 0) : Math.max(...counts), ends, offers, addSource: () => { setPick(null); setScope(n.id); setSlot({ kind, side: way }); setPanel('addSource'); } };
    }).filter(x => x.ends.length > 0 || !byAccounts.has(x.kind)).sort((a, b) => Number(!!b.ends.length) - Number(!!a.ends.length));
  };
  /** A connected thing that is nobody's account to act through: it may feed a topic or sit in a module. */
  const isSource = (s: FlowSource) => SOURCE_GROUPS.includes(s.group ?? '') || GENERIC_SOURCE.includes(s.kind_key);
  /** Whoever sits in the module's place, and the tools that run its waiting records. */
  const sittersOf = (n: FlowNode) => {
    const seated = (n.seat ?? []).map(h => ({ id: h.startsWith('agent:') ? `wk:${h}` : h, seated: true }));
    const runs = (drawn?.sources ?? []).filter(s => standOf(s, n.id)?.role === 'worker').map(s => ({ id: srcId(s), seated: false }));
    return [...seated, ...runs.filter(r => !seated.some(s => s.id === r.id))];
  };
  /** The installed modules a line could join to it; those that give what the other takes come first. */
  const joinable = (n: FlowNode, side: 'in' | 'out'): NextModule[] => installedModules.filter(x => x.id !== n.id && !drawn?.edges.some(e => (side === 'in' ? e.from === x.id && e.to === n.id : e.from === n.id && e.to === x.id))).map(x => {
    const [a, b] = side === 'in' ? [x, n] : [n, x];
    return { x, a, b, common: a.produces.filter(k => b.consumes.includes(k)).length, can: a.produces.length > 0 || (!a.builtin && b.consumes.length > 0) };
  }).filter(o => o.can).sort((p, q) => q.common - p.common)
    .map(({ x, a, b, common }) => ({ id: x.id, name: x.name, text: x.description ?? '', Icon: MODULE_ICONS[x.id] ?? Boxes, fits: common > 0, run: () => connect(a, b) }));

  /** What a line carries: each kind with its format's fields. */
  const formatOfKinds = (kinds: string[], sep: string) => kinds.map(k => `${words.name(k)}: ${formatLine(g?.kinds.find(x => x.key === k)?.fields) || '—'}`).join(sep);
  const reasonText = (e: unknown) => {
    switch (wireReason(e)) {
      case 'builtin_kinds': return copy('linkRefused');
      case 'no_link': return copy('noLink');
      case 'same_module': return copy('sameModule');
      default: return undefined;
    }
  };
  const wireProblem = wire.error != null && (reasonText(wire.error) ? <p role="alert" className="text-sm text-danger">{reasonText(wire.error)}</p> : <ErrorCallout error={wire.error} />);
  const stalled = g?.edges.filter(e => stuck(e)) ?? [];
  const cuts = g?.cuts ?? [];
  const togglePanel = (p: Panel) => { setPick(null); stopLink(); setPanel(now => (now === p ? null : p)); };
  const ways = [
    { label: copy('fromShowcase'), hint: copy('fromShowcaseHint'), icon: Store, run: () => navigate('/showcase') },
    { label: copy('ownModule'), hint: copy('ownModuleHint'), icon: Boxes, run: () => navigate('/showcase?tab=own') },
    { label: copy('accountOrAgent'), hint: copy('accountOrAgentHint'), icon: Plug, run: () => { setPick(null); stopLink(); setPanel('addSource'); } },
  ];
  const openCalls = (g?.services ?? []).reduce((n, s) => n + s.open, 0);
  const problems = stalled.length + (drawn?.wants.length ?? 0);
  const closeButton = <button type="button" aria-label={copy('close')} className="rounded p-1 text-muted-foreground hover:text-foreground" onClick={() => { setPick(null); setPanel(null); }}><X className="h-4 w-4" aria-hidden="true" /></button>;

  /** What an agent or a tool listens to and writes to by itself, in its panel. */
  const ownPorts = (box: string) => {
    const id = endOfBox(box), own = portNode(graph.data, id);
    return own && (['input', 'output'] as const).map(side => <section key={side}>
      <h3 className="mb-2 flex items-center gap-2 text-sm font-medium">{copy(side === 'input' ? 'consumes' : 'produces')}<AddPort moduleId={id} side={side} className="h-6 w-6" /></h3>
      <ul className="space-y-2">{(side === 'input' ? own.consumes : own.produces).map(k => {
        const ends = g?.edges.filter(e => e.kind === k && (side === 'input' ? e.to : e.from) === box).map(e => nameOf(side === 'input' ? e.from : e.to)) ?? [];
        return <li key={k} className="text-sm"><span className="font-medium">{words.name(k)}</span>
          <p className="text-xs text-muted-foreground">{ends.length ? copy(side === 'input' ? 'fedBy' : 'goesTo', ends.join(', ')) : copy(side === 'input' ? 'nobodyMakes' : 'nobodyTakes')}</p></li>;
      })}</ul>
    </section>);
  };
  const side = !g ? null : node && node.installed && details !== node.id ? null : group ? <>
    <div className="flex items-center gap-2">
      <span className="h-4 w-4 shrink-0 rounded-full" style={{ background: group.color }} aria-hidden="true" />
      <Input aria-label={copy('groupName')} value={group.name} onChange={e => updateGroup(group.id, { name: e.target.value })} className="h-9 min-w-0 flex-1 font-semibold" />
      {closeButton}
    </div>
    <div className="flex flex-wrap items-center gap-2">
      {GROUP_COLORS.map(c => <button key={c.key} type="button" aria-label={copy('groupColor', c.key)} aria-pressed={group.color === c.hex} onClick={() => updateGroup(group.id, { color: c.hex })}
        className={cn('h-7 w-7 rounded-full border-2', group.color === c.hex ? 'border-foreground' : 'border-transparent')} style={{ background: c.hex }} />)}
      <span className="flex-1" />
      <Button size="sm" variant="outline" className="h-9 w-9 px-0" aria-label={group.collapsed ? copy('expand') : copy('collapse')} title={group.collapsed ? copy('expand') : copy('collapse')} onClick={() => updateGroup(group.id, { collapsed: !group.collapsed })}>
        {group.collapsed ? <ChevronsUpDown className="h-4 w-4" aria-hidden="true" /> : <ChevronsDownUp className="h-4 w-4" aria-hidden="true" />}</Button>
      <Button size="sm" variant="outline" className="h-9 w-9 px-0" aria-label={copy('ungroup')} title={copy('ungroup')} onClick={() => { edit(d => ({ ...d, groups: d.groups.filter(x => x.id !== group.id) })); clearSel(); }}><Ungroup className="h-4 w-4" aria-hidden="true" /></Button>
    </div>
    <ul aria-label={copy('groupMembers')} className="flex flex-wrap gap-2">{membersOn(group).map(m => {
      const n = g.nodes.find(x => x.id === m);
      const Icon = n ? MODULE_ICONS[n.id] ?? Boxes : m.startsWith('want:') ? Plug : Server;
      return <li key={m}><button type="button" onClick={() => { if (group.collapsed) updateGroup(group.id, { collapsed: false }); choose(m); }}
        className="inline-flex items-center gap-1.5 rounded-full border border-border px-2.5 py-1 text-sm hover:bg-surface-muted"><Icon className="h-3.5 w-3.5" aria-hidden="true" />{clip(nameOfAny(m), 22)}</button></li>;
    })}</ul>
  </> : node ? <>
    <div className="flex items-start gap-2">
      <div className="min-w-0 flex-1">
        <div className="flex flex-wrap items-center gap-2"><h2 className="text-lg font-semibold">{node.name}</h2>{!node.builtin && <Badge tone="primary" size="sm">{copy('own')}</Badge>}{!node.installed && <Badge size="sm">{copy('notInstalled')}</Badge>}</div>
        {node.description && <p className="mt-1 text-sm text-muted-foreground">{node.description}</p>}
      </div>
      {closeButton}
    </div>
    <div className="flex flex-wrap gap-2">
      {!node.installed && manage && <Button size="sm" loading={install.isPending} onClick={() => install.mutate(node.id)}><Plus className="h-4 w-4" aria-hidden="true" />{copy('install')}</Button>}
      {node.installed && manage && !node.required && <Button size="sm" variant="ghost" loading={remove.isPending} onClick={() => remove.mutate(node.id)}><X className="h-4 w-4" aria-hidden="true" />{copy('removeModule')}</Button>}
    </div>
    <ErrorCallout error={install.error ?? remove.error} />
    <section>
      <h3 className="mb-2 flex items-center gap-2 text-sm font-medium">{copy('consumes')}<AddPort moduleId={node.id} side="input" className="h-6 w-6" /></h3>
      {node.consumes.length === 0 ? <p className="text-sm text-muted-foreground">{copy('source')}</p> : <ul className="space-y-2">{node.consumes.map(k => {
        const input = node.inputs.find(i => i.kind === k);
        const from = input?.from ?? [];
        return <li key={k} className="text-sm">
          <div className="flex flex-wrap items-center gap-2"><span className="font-medium">{words.name(k)}</span>{!!input?.waiting && <Badge tone="neutral" size="sm">{copy('waitingN', input.waiting)}</Badge>}</div>
          <p className={cn('text-xs', 'text-muted-foreground')}>{from.length ? copy('fedBy', from.map(nameOf).join(', ')) : node.installed ? copy('nobodyMakes') : words.hint(k)}</p>
        </li>;
      })}</ul>}
    </section>
    <section>
      <h3 className="mb-2 flex items-center gap-2 text-sm font-medium">{copy('produces')}<AddPort moduleId={node.id} side="output" className="h-6 w-6" /></h3>
      {node.produces.length === 0 ? <p className="text-sm text-muted-foreground">{copy('sink')}</p> : <ul className="space-y-2">{node.produces.map(k => {
        const out = g.edges.filter(e => e.from === node.id && e.kind === k);
        const to = out.map(e => nameOf(e.to));
        const moved = out.find(e => e.moved !== null && e.moved !== undefined)?.moved;
        return <li key={k} className="text-sm"><div className="flex flex-wrap items-center gap-2"><span className="font-medium">{words.name(k)}</span>{moved !== undefined && moved !== null && <Badge tone={moved ? 'success' : 'danger'} size="sm">{copy('movedN', moved)}</Badge>}</div>
          <p className="text-xs text-muted-foreground">{to.length ? copy('goesTo', to.join(', ')) : node.installed && untaken(node.id).includes(k) ? copy('nobodyTakes') : words.hint(k)}</p></li>;
      })}</ul>}
    </section>
    {(() => {
      const mine = drawn?.sources.filter(s => s.feeds.includes(node.id)) ?? [];
      const needs = drawn?.wants.filter(w => w.module === node.id) ?? [];
      if (!mine.length && !needs.length) return null;
      return <section>
        <h3 className="mb-2 text-sm font-medium">{copy('sourcesTitle')}</h3>
        <ul className="space-y-1 text-sm">
          {mine.map(s => <li key={s.capability_id}><button type="button" className="tap flex items-center gap-2 underline-offset-2 hover:underline" onClick={() => setPick({ source: srcId(s) })}><KindMark kind={s.kind_key} size="sm" />{s.name}</button></li>)}
          {needs.map(w => <li key={w.requirement}><button type="button" className="tap flex items-center gap-2 text-danger underline-offset-2 hover:underline" onClick={() => setPick({ want: wantId(w) })}><Plug className="h-4 w-4" aria-hidden="true" />{copy('wantLine', w.kinds.slice(0, 3).map(k => kindLabel(t, k)).join(', '))}</button></li>)}
        </ul>
      </section>;
    })()}
    {node.installed && <dl className="grid grid-cols-2 gap-2 text-sm">
      <div><dt className="text-xs text-muted-foreground">{copy('workLabel')}</dt><dd className="font-semibold">{node.work}</dd></div>
      <div><dt className="text-xs text-muted-foreground">{copy('seatLabel')}</dt><dd className="font-semibold">{node.seat?.length
        ? node.seat.map(h => nameOfAny(h.startsWith('agent:') ? `wk:${h}` : h)).join(', ')
        : node.agents || copy('anyAgent')}</dd></div>
    </dl>}
    {node.installed && (() => { const m = registry.data?.modules.find(x => x.blueprint.id === node.id); return m && <ModuleIdentity config={m.config} />; })()}
    {manage && seatedTool(node) && (() => { const m = registry.data?.modules.find(x => x.blueprint.id === node.id); return m && <ModuleRunner key={node.id} id={node.id} outputs={m.blueprint.produces ?? []} />; })()}
  </> : edge ? <>
    <div className="flex items-start gap-2">
      <h2 className="min-w-0 flex-1 text-lg font-semibold">{copy('linkTitle', nameOf(edge.from), nameOf(edge.to))}</h2>
      {closeButton}
    </div>
    <p className="text-sm">{copy('linkCarries', edge.kinds.map(words.name).join(', '))}</p>
    <p className="text-sm text-muted-foreground">{edge.moved === null ? copy('notCounted') : copy('movedN', edge.moved)}{edge.waiting ? ` · ${copy('waitingN', edge.waiting)}` : ''}</p>
    {edge.approval && <p className="text-sm text-muted-foreground">{copy('approvalNote')}</p>}
    {manage && !edge.maybe && edge.cuttable
      && <Button size="sm" variant="outline" className="self-start" loading={wire.isPending} onClick={() => cutEdge(edge)}><Scissors className="h-4 w-4" aria-hidden="true" />{copy('cut')}</Button>}
    {wireProblem}
  </> : source ? <>
    <div className="flex justify-end">{closeButton}</div>
    <ConnectionDetail key={source.capability_id} capabilityId={source.capability_id} onRetired={() => setPick(null)} extra={
      <>{source.kind_key === 'tool_mcp' && <>{ownPorts(srcId(source))}{(() => {
        // What it hears by itself waits until it is told which of its tools answers.
        const own = portNode(graph.data, endOfBox(srcId(source)));
        return !!own?.consumes?.length && <ModuleRunner key={own.id} id={own.id} outputs={own.produces ?? []} own={source.capability_id} />;
      })()}</>}<section><h3 className="mb-2 text-sm font-medium">{copy('feedsTitle')}</h3>
        <ul className="flex flex-wrap gap-2">
          {source.feeds.map(m => {
            const mine = source.linked?.includes(m) ?? false;
            return <li key={m} className="inline-flex items-center gap-1 rounded-full border border-border py-0.5 pl-2.5 pr-1 text-sm">
              <span>{nameOf(m)}</span>
              {manage && mine && <button type="button" aria-label={copy('unlinkFrom', nameOf(m))} title={copy('unlinkFrom', nameOf(m))} className="rounded-full p-1 text-muted-foreground hover:bg-surface-muted hover:text-danger"
                onClick={() => { const from = srcId(source); wireStep({ from, to: m, connected: false }, { from, to: m, connected: true }); }}><Scissors className="h-3.5 w-3.5" aria-hidden="true" /></button>}
            </li>;
          })}
          {manage && <li><button type="button" aria-label={copy('linkFromHere')} title={copy('linkFromHere')} onClick={() => startLink(srcId(source))}
            className="inline-flex h-7 w-7 items-center justify-center rounded-full border border-dashed border-border-strong text-muted-foreground hover:text-foreground"><Plus className="h-4 w-4" aria-hidden="true" /></button></li>}
        </ul>
        {wire.error != null && <ErrorCallout error={wire.error} />}
      </section></>} />
  </> : worker ? <>
    <div className="flex items-start gap-2">
      <span className="inline-flex h-9 w-9 shrink-0 items-center justify-center rounded-full bg-surface-muted">{worker.kind === 'model' ? <Sparkles className="h-5 w-5" aria-hidden="true" /> : worker.every_minutes ? <Clock className="h-5 w-5" aria-hidden="true" /> : <Bot className="h-5 w-5" aria-hidden="true" />}</span>
      <div className="min-w-0 flex-1"><h2 className="text-lg font-semibold">{worker.name}</h2>
        <p className="text-sm text-muted-foreground">{worker.kind === 'model' ? copy('workerModel') : worker.every_minutes ? `${copy('workerScheduled')} · ${everyWords(worker.every_minutes)}` : copy('workerAgent')}</p></div>
      {closeButton}
    </div>
    <dl className="grid grid-cols-2 gap-2 text-sm">
      {worker.kind === 'agent' && <div><dt className="text-xs text-muted-foreground">{copy('workerCalls')}</dt><dd className="font-semibold">{worker.calls}</dd></div>}
      {worker.last_seen_at && <div><dt className="text-xs text-muted-foreground">{copy('workerSeen')}</dt><dd className="font-semibold">{new Date(worker.last_seen_at).toLocaleString('en-GB', { day: 'numeric', month: 'short', hour: '2-digit', minute: '2-digit' })}</dd></div>}
    </dl>
    {worker.kind === 'agent' && ownPorts(wkId(worker))}
    {worker.kind === 'agent' && <section><h3 className="mb-2 text-sm font-medium">{copy('seatsTitle')}</h3>
      <ul className="flex flex-wrap items-center gap-2">
        {(worker.seats ?? []).map(m => <li key={m} className="inline-flex items-center gap-1 rounded-full border border-primary bg-primary/5 px-2.5 py-0.5 text-sm">
          <Armchair className="h-3.5 w-3.5 text-primary" aria-hidden="true" />
          <button type="button" onClick={() => setHub(m)} className="tap hover:underline">{nameOf(m)}</button>
          {manage && <button type="button" aria-label={copy('unseat', nameOf(m))} title={copy('unseat', nameOf(m))} className="text-muted-foreground hover:text-danger"
            onClick={() => seatStep(wkId(worker), m, false)}><X className="h-3.5 w-3.5" aria-hidden="true" /></button>}
        </li>)}
        {manage && <li><button type="button" aria-label={copy('seatIn')} title={copy('seatIn')} onClick={() => startLink(wkId(worker), true)}
          className="inline-flex h-7 w-7 items-center justify-center rounded-full border border-dashed border-border-strong text-muted-foreground hover:text-foreground"><Plus className="h-4 w-4" aria-hidden="true" /></button></li>}
      </ul>
      {wire.error != null && <ErrorCallout error={wire.error} />}
    </section>}
    {worker.feeds.some(m => !(worker.seats ?? []).includes(m)) && <section><h3 className="mb-2 text-sm font-medium">{copy('workerFeeds')}</h3>
      <ul className="flex flex-wrap gap-2">{worker.feeds.filter(m => !(worker.seats ?? []).includes(m)).map(m => <li key={m}><button type="button" onClick={() => setHub(m)} className="rounded-full border border-border px-2.5 py-0.5 text-sm hover:bg-surface-muted">{nameOf(m)}</button></li>)}</ul>
    </section>}
  </> : want ? <>
    <div className="flex items-start gap-2">
      <h2 className="min-w-0 flex-1 text-lg font-semibold">{copy('wantTitle', nameOf(want.module))}</h2>
      {closeButton}
    </div>
    <p className="text-sm text-muted-foreground">{copy('wantBody')}</p>
    {manage ? <NewConnection compact kinds={want.kinds} onOpen={openSource} onDone={connected} /> : <p className="text-sm text-muted-foreground">{copy('noManage')}</p>}
  </> : panel === 'addSource' && scoped ? <>
    <div className="flex items-start gap-2"><h2 className="min-w-0 flex-1 text-lg font-semibold">{topicSlot ? copy('sourceFor', scoped.name, words.name(topicSlot.kind)) : slot ? copy('connectionFor', scoped.name) : copy('addSourceTo', scoped.name)}</h2>{closeButton}</div>
    {(() => {
      const fits = (s: FlowSource) => !s.feeds.includes(scoped.id) && ((!topicSlot && (scoped.accepts ?? []).includes(s.kind_key)) || (slot !== 'account' && isSource(s)));
      const ready = drawn?.sources.filter(fits) ?? [];
      return ready.length > 0 && <ul aria-label={copy('connectedSources')} className="grid grid-cols-1 gap-2">{ready.map(s => <li key={s.capability_id}>
        <button type="button" onClick={() => { const from = srcId(s); wireStep({ from, to: scoped.id, connected: true, ...topicSlot }, { from, to: scoped.id, connected: false }, { onSuccess: () => setPanel(null) }); }}
          className="flex w-full items-center gap-3 rounded-lg border border-border p-2 text-left text-sm hover:bg-surface-muted"><KindMark kind={s.kind_key} size="sm" /><span className="min-w-0 flex-1 font-medium">{s.name}</span><Link2 className="h-4 w-4 text-muted-foreground" aria-hidden="true" /></button>
      </li>)}</ul>;
    })()}
    {wire.error != null && <ErrorCallout error={wire.error} />}
    <NewConnection key={`add-${scoped.id}`} compact own={slot !== 'account'} kinds={topicSlot ? [] : (scoped.accepts ?? []).filter(isConnectable)} modules={installedModules} module={scoped.id} onOpen={openSource} onDone={connected} />
  </> : panel === 'addSource' ? <>
    <div className="flex items-start gap-2"><h2 className="min-w-0 flex-1 text-lg font-semibold">{copy('accountOrAgent')}</h2>{closeButton}</div>
    {active && can(session.data, 'api_keys.manage') && <Button asChild variant="outline"><Link to="/agents?connect=1"><Bot className="h-4 w-4" aria-hidden="true" />{t('onboarding.createKey')}</Link></Button>}
    <NewConnection key="add" compact modules={installedModules} module={scope} onOpen={openSource} onDone={connected} />
  </> : panel === 'jobs' ? <>
    <div className="flex items-start gap-2"><h2 className="min-w-0 flex-1 text-base font-semibold">{copy('jobs')}</h2>{closeButton}</div>
    <Jobs />
  </> : panel === 'state' ? <>
    <div className="flex items-start gap-2"><h2 className="min-w-0 flex-1 text-base font-semibold">{copy('stateButton')}</h2>{closeButton}</div>
    {cuts.length > 0 && <div className="flex flex-col gap-2">
      <h3 className="text-sm font-medium">{copy('cutsTitle')}</h3>
      <ul className="space-y-1 text-sm">{cuts.map(c => <li key={`${c.from}>${c.to}>${c.topic ?? ''}`} className="flex items-center gap-2">
        <span className="min-w-0 flex-1">{nameOf(c.from)} → {nameOf(c.to)}{c.topic && `: ${words.name(c.topic)}`}</span>
        {manage && <Button size="sm" variant="ghost" onClick={() => wire.mutate({ from: endOfBox(c.from), to: endOfBox(c.to), connected: true, ...(c.topic ? { kind: c.topic } : {}) })}><RotateCcw className="h-4 w-4" aria-hidden="true" />{copy('restore')}</Button>}
      </li>)}</ul>
    </div>}
    {drawn && drawn.wants.length > 0 && <div className="flex flex-col gap-2">
      <h3 className="text-sm font-medium">{copy('wantsTitle')}</h3>
      <ul className="space-y-1 text-sm">{drawn.wants.map(w => <li key={wantId(w)} className="flex gap-2"><Plug className="mt-0.5 h-4 w-4 shrink-0 text-danger" aria-hidden="true" /><button type="button" className="min-h-6 touch:min-h-11 text-left underline-offset-2 hover:underline" onClick={() => setPick({ want: wantId(w) })}>{copy('wantTitle', nameOf(w.module))}</button></li>)}</ul>
    </div>}
    {stalled.length > 0 && <div className="flex flex-col gap-2">
      <h3 className="text-sm font-medium">{copy('stalledTitle')}</h3>
      <ul className="space-y-1 text-sm">{stalled.map(e => <li key={`${e.from}-${e.to}-${e.kind}`} className="flex gap-2"><AlertTriangle className="mt-0.5 h-4 w-4 shrink-0 text-danger" aria-hidden="true" /><button type="button" className="min-h-6 touch:min-h-11 text-left underline-offset-2 hover:underline" onClick={() => (g?.nodes.some(n => n.id === e.from) ? setHub(e.from) : selectOnly(e.from))}>{copy('stalledLine', nameOf(e.from), nameOf(e.to), words.name(e.kind))}</button></li>)}</ul>
    </div>}
    {problems === 0 && cuts.length === 0 && <p className="text-sm text-muted-foreground">{copy('allGood')}</p>}
    <p className="text-xs text-muted-foreground">{copy('legendHow')}</p>
  </> : null;

  const sideOpen = side !== null;
  sideOpenRef.current = sideOpen;
  const hot = (id: string) => !!pick && (('node' in pick && pick.node === id) || ('source' in pick && pick.source === id) || ('want' in pick && pick.want === id) || ('group' in pick && groupNodeId({ id: pick.group } as MapGroup) === id));
  const hidden = (id: string) => gone.has(id) || vis(id) !== id;
  /** Where the work stops at a module: what it makes and nobody takes. Whoever manages goes on from there. */
  const ends = !manage || linking || !g || !drawn ? [] : drawn.nodes.filter(n => n.installed && !hidden(n.id) && untaken(n.id).length > 0).map(n => {
    const p = at(n.id), goesOn = drawn.edges.some(e => e.from === n.id && !plan?.rails.includes(n.id));
    // Straight on where nothing leaves the box yet; else on its corner, clear of the lines that do.
    const corner = { x: p.x + HW - 2, y: p.y + HH - 2 };
    if (goesOn) return { n, a: corner, b: corner };
    return plan?.upright ? { n, a: { x: p.x, y: p.y + HH }, b: { x: p.x, y: p.y + HH + 34 } } : { n, a: { x: p.x + HW, y: p.y }, b: { x: p.x + HW + 34, y: p.y } };
  });
  const openEnd = ends.find(e => e.n.id === endId) ?? null;
  // Only the outermost folded group is drawn; open groups inside a folded one are not.
  const top = (x: MapGroup) => vis(groupNodeId(x)) === groupNodeId(x);
  const folded = doc.groups.filter(x => x.collapsed && top(x) && membersOn(x).length > 0);
  const openGroups = doc.groups.filter(x => !x.collapsed && top(x) && membersOn(x).length > 0)
    .map(x => ({ grp: x, depth: ancestors(doc.groups, x).length, inner: height(doc.groups, x) }))
    .sort((a, b) => a.depth - b.depth);
  /** The lines as drawn: a folded group's boxes meet the rest of the map at the group's box. */
  const merge = (list: DrawnEdge[]) => {
    const by = new Map<string, DrawnEdge>();
    for (const e of list) {
      if (gone.has(e.from) || gone.has(e.to)) continue;
      const from = vis(e.from), to = vis(e.to);
      if (from === to) continue;
      if (from === e.from && to === e.to) { by.set(`${edgeKey(e)}${e.maybe ? '?' : ''}${e.source ? 's' : ''}${e.seat ? '!' : ''}`, e); continue; }
      const k = `${from}>${to}${e.source ? 's' : ''}`;
      const d = by.get(k);
      if (!d) { by.set(k, { ...e, from, to, kinds: [...e.kinds], cuttable: false }); continue; }
      d.kinds = [...new Set([...d.kinds, ...e.kinds])];
      if (e.waiting !== null) d.waiting = (d.waiting ?? 0) + e.waiting;
      if (e.moved !== null) d.moved = (d.moved ?? 0) + e.moved;
      d.maybe = d.maybe && e.maybe;
    }
    return [...by.values()];
  };
  const edgesV = drawn ? merge(drawn.edges) : [];
  const linksV = drawn ? merge(drawn.links) : [];
  const keyAct = (f: () => void) => (ev: React.KeyboardEvent) => { if (ev.key === 'Enter' || ev.key === ' ') { ev.preventDefault(); f(); } };
  const picked = (id: string) => sel.includes(id);
  const card = (id: string) => byItself.has(id) || !!drawn?.nodes.some(n => n.id === id);
  // What could go on from there, where the map has room for it: the map itself stays as it is.
  const taken: Rect[] = !drawn || ends.length === 0 ? [] : [
    ...shownIds.map(id => (card(id) ? rectAt(at(id), HW, HH) : rectAt(at(id), radius(id) + 4, radius(id) + 18))),
    // The names of what a module still waits for stand before it.
    ...(plan ? drawn.nodes.filter(n => n.installed && !hidden(n.id) && unfed(n.id).length > 0).map(n => ({ ...rectAt(at(n.id), HW, HH), left: at(n.id).x - HW - 130 })) : []),
    ...ends.map(e => rectAt(e.b, 13, 13)),
    ...[...(routes?.values() ?? [])].flatMap(pts => pts.slice(1).map((q, i) => ({ left: Math.min(q.x, pts[i].x), right: Math.max(q.x, pts[i].x), top: Math.min(q.y, pts[i].y), bottom: Math.max(q.y, pts[i].y) }))),
  ];
  const elsewhere = (id: string) => (plan ? plan.islands.filter((_, i) => i !== plan.islandOf[id]) : []);
  const across = plan?.upright && plan.islands.length ? { left: Math.min(...plan.islands.map(i => i.left)), right: Math.max(...plan.islands.map(i => i.right)) } : undefined;
  const suggested = (addable.loading ? [] : suggestAt(ends, untaken, addable.items, doc.closedSuggestions ?? [])).flatMap(({ end, item }) => {
    const spot = placeFor(end.b, !!plan?.upright, [...taken, ...elsewhere(end.n.id)], across);
    if (!spot) return [];
    taken.push(spot);
    return [{ end, item, spot }];
  });
  besideRef.current = suggested.map(s => s.spot);
  // The first suggestions come after the map: it is fitted again, unless a person moved it meanwhile.
  const besideSeen = useRef(false);
  useEffect(() => {
    if (suggested.length === 0 || besideSeen.current) return;
    besideSeen.current = true;
    if (view === fitTo.current) fit();
  });
  /** A line starts and ends at the edge of a module's card, not under it. */
  const cut = (pts: Point[], from: string, to: string) => {
    const left = card(from) ? cutAt(pts, at(from), HW + 1, HH + 1, 'start') : pts;
    return card(to) ? cutAt(left, at(to), HW + 5, HH + 5, 'end') : left;
  };
  /** A line through its bends, square or straight as the map is set; its count sits halfway along. */
  const line = (from: string, to: string, bendable = true) => {
    if (plan && !from.startsWith('grp:') && !to.startsWith('grp:')) {
      const key = `${from}>${to}`;
      const a = at(from), b = at(to);
      let pts: Point[];
      pts = routes?.get(key) ?? routePoints(a, b, [], 'straight', radius(from) + 3, radius(to) + 5);
      const seg = longest(pts);
      // On a short gap between two cards the count sits near the giver, clear of the lines that run down the gap.
      const short = seg.length === 2 && Math.abs(seg[1].x - seg[0].x) <= COL - HW * 2;
      const mid = short && seg[0].y === seg[1].y ? { x: seg[0].x + 15, y: seg[0].y } : midOf(seg);
      return { key, d: roundPath(routes?.get(key) ? pts : cut(pts, from, to)), mx: mid.x, my: mid.y };
    }
    const key = `${from}>${to}`;
    const pts = cut(routePoints(at(from), at(to), bendable ? bendsOf(key) : [], doc.route, radius(from) + 3, radius(to) + 7), from, to);
    const mid = midOf(pts);
    return { key, d: pathOf(pts), mx: mid.x, my: mid.y };
  };
  // A picked box: a soft halo with a thin edge, as in any drawing app; nothing goes dark.
  const ring = (cx: number, cy: number, r: number) => <circle cx={cx} cy={cy} r={r} fill="var(--primary)" fillOpacity={0.1} stroke="var(--primary)" strokeOpacity={0.7} strokeWidth={1.5} className="pointer-events-none" />;
  /** An agent or a tool on topics by itself: a card like a module's, round-cornered, with who it is. */
  const ownCard = (id: string, name: string, sub: string, Icon: LucideIcon) => {
    const p = at(id), on = hot(id);
    const waiting = (g?.outside ?? []).find(o => boxOfEnd(o.id) === id)?.inputs.reduce((n, i) => n + i.waiting, 0) ?? 0;
    return <g key={id} role="button" tabIndex={0} aria-label={`${name}: ${sub}`} aria-pressed={on} className="cursor-pointer focus:outline-none"
      onPointerDown={e => onDown(e, { box: id })} onContextMenu={e => onMenu(e, { node: id })} onKeyDown={keyAct(() => choose(id))}>
      <title>{`${name} · ${sub}`}</title>
      <rect x={p.x - HW} y={p.y - HH} width={HW * 2} height={HH * 2} rx={HH} strokeWidth={on ? 2 : 1} className={cn('fill-surface', on ? 'stroke-primary' : 'stroke-border-strong')} style={{ filter: 'drop-shadow(0 1px 1px rgb(20 24 31 / .06))' }} />
      <Icon x={p.x - HW + 16} y={p.y - 10} width={20} height={20} className="pointer-events-none text-primary" aria-hidden="true" />
      <text x={p.x - HW + 44} y={p.y - 1} className="pointer-events-none fill-foreground text-[13px] font-semibold">{clip(name, 13)}</text>
      <text x={p.x - HW + 44} y={p.y + 14} className="pointer-events-none fill-muted-foreground text-xs">{waiting ? copy('waitingN', waiting) : clip(sub, 18)}</text>
      {picked(id) && sel.length > 1 && ring(p.x, p.y, HW + 6)}
    </g>;
  };
  const menuTarget = menu?.target ?? null;
  const menuBox = menuTarget && 'node' in menuTarget ? menuTarget.node : null;
  const menuNode = menuBox ? g?.nodes.find(n => n.id === menuBox) ?? null : null;
  const menuEdge = menuTarget && 'edge' in menuTarget ? drawn?.edges.find(e => edgeKey(e) === menuTarget.edge) ?? null : null;
  const menuEdgeKey = menuTarget && 'edge' in menuTarget ? menuTarget.edge : null;
  const inGroup = (id: string) => doc.groups.some(x => groupNodeId(x) === id || x.members.includes(id));
  const ALIGNS: { how: Align; icon: LucideIcon; label: string }[] = [
    { how: 'left', icon: AlignStartVertical, label: copy('alignLeft') }, { how: 'hcenter', icon: AlignCenterVertical, label: copy('alignHCenter') },
    { how: 'right', icon: AlignEndVertical, label: copy('alignRight') }, { how: 'top', icon: AlignStartHorizontal, label: copy('alignTop') },
    { how: 'vcenter', icon: AlignCenterHorizontal, label: copy('alignVCenter') }, { how: 'bottom', icon: AlignEndHorizontal, label: copy('alignBottom') },
    { how: 'hspace', icon: AlignHorizontalSpaceAround, label: copy('spaceH') }, { how: 'vspace', icon: AlignVerticalSpaceAround, label: copy('spaceV') },
  ];
  type Item = { label: string; icon: LucideIcon; run: () => void; danger?: boolean };
  const menuItems: Item[] = !menu ? [] : menuBox ? [
    ...(menuNode?.installed ? [{ label: copy('openScreen'), icon: ArrowRight, run: () => open(menuNode) }] : []),
    ...(menuNode?.installed && manage ? [{ label: copy('linkFromHere'), icon: Link2, run: () => startLink(menuNode.id) }] : []),
    ...(menuNode?.installed && manage ? [{ label: copy('addSourceTo', menuNode.name), icon: Plug, run: () => { clearSel(); setPanel('addSource'); setScope(menuNode.id); } }] : []),
    ...(menuNode?.installed ? [{ label: copy('settings'), icon: Settings2, run: () => navigate(moduleSettingsPath(menuNode.id)) }] : []),
    ...(menuBox.startsWith('src:') && manage ? [{ label: copy('linkFromHere'), icon: Link2, run: () => startLink(menuBox) }] : []),
    ...(holderOf(menuBox) && manage ? [{ label: copy('seatIn'), icon: Armchair, run: () => startLink(menuBox, true) }] : []),
    { label: copy('details'), icon: Info, run: () => { selectOnly(menuBox); setDetails(menuBox); } },
    ...(flowMode ? [] : [{ label: copy('group'), icon: Group, run: groupSel }]),
    ...(!flowMode && sel.some(inGroup) ? [{ label: copy('ungroup'), icon: Ungroup, run: ungroupSel }] : []),
    { label: copy('hide'), icon: EyeOff, run: removeSel, danger: true },
  ] : menuEdgeKey ? [
    ...(menuEdge && manage && menuEdge.cuttable && !menuEdge.maybe ? [{ label: copy('cut'), icon: Scissors, run: () => { setPick({ edge: menuEdgeKey }); cutEdge(menuEdge); }, danger: true }] : []),
    ...(bendsOf(menuEdgeKey).length ? [{ label: copy('removeBends'), icon: Spline, run: () => clearBends(menuEdgeKey) }] : []),
    { label: doc.route === 'square' ? copy('lineStraight') : copy('lineSquare'), icon: doc.route === 'square' ? Spline : Route, run: toggleRoute },
  ] : [
    { label: copy('selectAll'), icon: BoxSelect, run: selectAll },
    { label: copy('fit'), icon: Maximize2, run: fit },
    ...(doc.hidden.length ? [{ label: copy('showHidden', doc.hidden.length), icon: Eye, run: restoreHidden }] : []),
    { label: doc.route === 'square' ? copy('lineStraight') : copy('lineSquare'), icon: doc.route === 'square' ? Spline : Route, run: toggleRoute },
    ...(manage ? [{ label: copy('addSource'), icon: Plug, run: () => { clearSel(); setPanel('addSource'); } }] : []),
    ...(past.current.length ? [{ label: copy('undo'), icon: Undo2, run: undo }] : []),
    ...(future.current.length ? [{ label: copy('redo'), icon: Redo2, run: redo }] : []),
    ...(Object.keys(doc.pos).length || Object.keys(doc.bends).length ? [{ label: copy('resetLayout'), icon: RotateCcw, run: () => edit(d => ({ ...d, pos: {}, bends: {} })) }] : []),
  ];
  const onMenu = (e: React.MouseEvent, target: Menu['target']) => {
    e.preventDefault();
    e.stopPropagation();
    if (target && 'node' in target && !sel.includes(target.node)) selectOnly(target.node);
    if (target && 'edge' in target) { setSel([]); setPick({ edge: target.edge }); }
    openMenu(local(e), target);
  };

  return <div ref={box} className="relative h-dvh min-h-[420px] w-full overflow-hidden bg-background">
    <TourHere tour="flow" {...pageShown(graph)} />
    <QueryState query={graph}>{g && drawn && <>
      {!over && <svg data-tour="flow-map" className="absolute inset-0 h-full w-full touch-none select-none" role="group" aria-label={copy('mapLabel')}
        style={{ cursor: tool === 'hand' ? 'grab' : 'default' }}
        onPointerDown={e => onDown(e)} onPointerMove={onMove} onPointerUp={onUp} onPointerCancel={onUp} onContextMenu={e => onMenu(e, null)}>
        <defs>
          <marker id="flow-arrow" viewBox="0 0 10 10" refX="8" refY="5" markerWidth="7" markerHeight="7" orient="auto-start-reverse"><path d="M0,0 L10,5 L0,10 z" className="fill-[#8b93a0]" /></marker>
          <marker id="flow-arrow-hot" viewBox="0 0 10 10" refX="8" refY="5" markerWidth="7" markerHeight="7" orient="auto-start-reverse"><path d="M0,0 L10,5 L0,10 z" className="fill-primary" /></marker>
        </defs>
        <g transform={`translate(${view.x},${view.y}) scale(${view.k})`}>
          {openGroups.map(({ grp, inner }) => {
            // A group around other groups sits a little wider, so every frame and name stays clear.
            const b = bounds(membersOn(grp).map(m => { const v = vis(m); return { p: at(v), r: radius(v) }; }), 26 + inner * 24, 22 + inner * 10);
            const name = clip(grp.name, 24);
            const chipW = Math.max(70, name.length * 7.6 + 52);
            const on = group?.id === grp.id || picked(groupNodeId(grp));
            return <g key={grp.id}>
              <rect x={b.x} y={b.y} width={b.w} height={b.h} rx={28} fill={grp.color} fillOpacity={0.07} stroke={grp.color} strokeOpacity={on ? 0.9 : 0.45} strokeWidth={on ? 2.5 : 1.5} strokeDasharray="6 5" className="pointer-events-none" />
              <g role="button" tabIndex={0} aria-label={grp.name} aria-pressed={on} className="cursor-grab focus:outline-none" onPointerDown={e => onDown(e, { box: groupNodeId(grp) })} onContextMenu={e => onMenu(e, { node: groupNodeId(grp) })} onKeyDown={keyAct(() => selectOnly(groupNodeId(grp)))}>
                <rect x={b.x + 14} y={b.y - 15} width={chipW} height={30} rx={15} fill={grp.color} />
                <text x={b.x + 28} y={b.y + 5} className="pointer-events-none fill-white text-[13px] font-semibold">{name}</text>
              </g>
              <g role="button" tabIndex={0} aria-label={`${grp.name}: ${copy('collapse')}`} className="cursor-pointer focus:outline-none"
                onPointerDown={e => e.stopPropagation()} onClick={e => { e.stopPropagation(); updateGroup(grp.id, { collapsed: true }); }} onKeyDown={keyAct(() => updateGroup(grp.id, { collapsed: true }))}>
                <circle cx={b.x + 14 + chipW - 16} cy={b.y} r={11} fill="white" fillOpacity={0.25} />
                <ChevronsDownUp x={b.x + 14 + chipW - 24} y={b.y - 8} width={16} height={16} className="pointer-events-none text-white" aria-hidden="true" />
              </g>
            </g>;
          })}
          {plan && (() => {
            // The rail every module reads along the top, the lane what feeds back runs along, the
            // tray of what has no place in a module yet, and the ends where the work stops.
            const railed = drawn.edges.filter(e => plan.rails.includes(e.from) && !hidden(e.to) && (plan.upright ? plan.row[e.to] === 0 : !plan.islandOf[e.to])).map(e => (plan.upright ? at(e.to).y : at(e.to).x));
            const trayed = plan.tray.filter(id => !hidden(id));
            const ty = Math.min(...trayed.map(id => at(id).y), Number.POSITIVE_INFINITY);
            const tx = Math.max(...trayed.map(id => at(id).x), 0);
            return <g className="pointer-events-none">
              {plan.rails.filter(id => !hidden(id)).map(id => {
                const p = at(id);
                return <path key={id} d={plan.upright ? `M${plan.railY},${p.y + HH} L${plan.railY},${Math.max(p.y + HH, ...railed)}` : `M${p.x + HW},${p.y} L${Math.max(p.x + HW, ...railed)},${plan.railY}`} fill="none" strokeWidth={3} strokeLinecap="round" className="stroke-primary" opacity={0.35} />;
              })}
              {plan.islands.length > 1 && plan.islands.map((isl, i) => <rect key={`isl${i}`} x={isl.left} y={isl.top} width={isl.right - isl.left} height={isl.bottom - isl.top} rx={12} fillOpacity={0.55} strokeWidth={1} className="fill-surface-muted stroke-border" />)}
              {trayed.length > 0 && <>
                <rect x={-40} y={ty - 58} width={tx + 80} height={Math.max(...trayed.map(id => at(id).y)) - ty + 118} rx={20} strokeDasharray="5 5" strokeWidth={1.25} fillOpacity={0.6} className="fill-background stroke-border-strong" />
                <Armchair x={-26} y={ty - 50} width={14} height={14} className="text-muted-foreground" aria-hidden="true" />
                <text x={-8} y={ty - 39} className="fill-muted-foreground text-xs font-medium">{copy('tray')}</text>
              </>}
              {drawn.nodes.filter(n => n.installed && !hidden(n.id)).flatMap(n => {
                const p = at(n.id);
                const outs = ends.some(e => e.n.id === n.id) ? [] : untaken(n.id), ins = unfed(n.id);
                return [
                  ...outs.map((k, i) => {
                    const y = p.y + 18 + i * 16, x0 = p.x + HW;
                    return <g key={`${n.id}>${k}`} aria-label={copy('looseOut', words.name(k))}>
                      <path d={`M${x0 + 2},${y} L${x0 + 22},${y}`} strokeWidth={1.5} strokeDasharray="3 3" className="stroke-muted-foreground" fill="none" />
                      <circle cx={x0 + 26} cy={y} r={4} strokeWidth={1.5} className="fill-background stroke-muted-foreground" />
                      <text x={x0 + 34} y={y + 4} className="fill-muted-foreground text-xs">{words.name(k)}</text>
                    </g>;
                  }),
                  ...ins.map((k, i) => {
                    const y = p.y - 18 - i * 16, x0 = p.x - HW;
                    return <g key={`${k}>${n.id}`} aria-label={copy('looseIn', words.name(k))}>
                      <path d={`M${x0 - 22},${y} L${x0 - 4},${y}`} strokeWidth={1.5} strokeDasharray="3 3" className="stroke-muted-foreground" fill="none" markerEnd="url(#flow-arrow)" />
                      <circle cx={x0 - 26} cy={y} r={4} strokeWidth={1.5} className="fill-background stroke-muted-foreground" />
                      <text x={x0 - 34} y={y + 4} textAnchor="end" className="fill-muted-foreground text-xs">{words.name(k)}</text>
                    </g>;
                  }),
                ];
              })}
            </g>;
          })()}
          {linksV.map(e => {
            // In the flow layout a source shows its line to the module it stands under; the others when it is picked.
            if (plan && plan.home[e.from] !== e.to && !(hot(e.from) || hot(e.to))) return null;
            const l = line(e.from, e.to, false);
            const on = hot(e.from) || hot(e.to);
            if (e.seat) return <path key={`${e.from}>${e.to}!`} d={l.d} fill="none" strokeWidth={on ? 3 : 2.25} strokeLinecap="round"
              className="pointer-events-none stroke-primary" opacity={pick && !on ? 0.35 : 1} />;
            return <path key={`${e.from}>${e.to}`} d={l.d} fill="none" strokeWidth={on ? 2 : 1.25} strokeDasharray={e.maybe ? '4 4' : '1 4'} strokeLinecap="round"
              className={cn('pointer-events-none', e.maybe ? 'stroke-danger' : on ? 'stroke-primary' : 'stroke-muted-foreground')} opacity={pick && !on ? 0.3 : 0.9} />;
          })}
          {(g?.services ?? []).flatMap(s => s.askers.map(a => ({ s, from: vis(boxOfEnd(a)), to: vis(boxOfEnd(s.provider?.node ?? '')) })))
            // A question to a service and its answer: one double-headed line, whoever answers now.
            .filter(({ from, to }) => from !== to && [from, to].every(id => !hidden(id) && (drawn.base[id] || id.startsWith('grp:'))))
            .map(({ s, from, to }) => {
              const l = line(from, to, false), name = s.label || s.key.replace(/_/g, ' ');
              // Two ends side by side leave little room: the name keeps to the line, never under a box.
              const at = (l.d.match(/-?[\d.]+/g) ?? []).map(Number), flat = Math.abs(at[1]! - at[at.length - 1]!) < 30;
              const room = flat ? Math.max(5, Math.floor(Math.abs(at[at.length - 2]! - at[0]!) / 7.5)) : 24;
              const tx = flat ? (at[0]! + at[at.length - 2]!) / 2 : l.mx;
              return <g key={`${s.key}:${from}>${to}`} className="pointer-events-none" aria-label={`${nameOfAny(from)} ⇄ ${nameOfAny(to)}: ${name}`} opacity={pick && !hot(from) && !hot(to) ? 0.25 : 1}>
                <path d={l.d} fill="none" strokeWidth={1.75} strokeDasharray="7 3" className="stroke-primary" markerStart="url(#flow-arrow-hot)" markerEnd="url(#flow-arrow-hot)" />
                <text x={tx} y={l.my - 8} textAnchor="middle" className="fill-primary text-[12px] font-medium" style={{ paintOrder: 'stroke', stroke: 'var(--surface-muted)', strokeWidth: 6 }}>{clip(name, Math.min(24, room))}</text>
              </g>;
            })}
          {edgesV.map(e => {
            if (!(drawn.base[e.from] || e.from.startsWith('grp:')) || !(drawn.base[e.to] || e.to.startsWith('grp:'))) return null;
            const viaGroup = e.from.startsWith('grp:') || e.to.startsWith('grp:');
            const l = line(e.from, e.to);
            const key = edgeKey(e);
            const on = !!pick && (('edge' in pick && pick.edge === key) || ('node' in pick && (pick.node === e.from || pick.node === e.to)));
            const dim = !!pick && !on;
            const stalledLine = stuck(e);
            const quiet = !e.maybe && e.moved === 0 && !stalledLine;
            // What every module reads off the rail is no step of the work: drawn light, without counts.
            const railLine = !!plan && plan.rails.includes(e.from);
            const label = e.moved === null || railLine ? '' : String(e.moved);
            const fromLink = linking && linking.from === e.from;
            return <g key={`${key}${e.maybe ? '?' : ''}`} opacity={dim ? 0.25 : railLine && !on ? 0.45 : 1}>
              <path d={l.d} fill="none" strokeLinejoin="round" strokeWidth={on || fromLink ? 2.25 : railLine || quiet ? 1.25 : 1.5} strokeDasharray={e.maybe ? '5 5' : stalledLine || quiet ? '2 4' : e.approval ? '6 4' : undefined}
                className={on ? 'stroke-primary' : stalledLine ? 'stroke-danger' : railLine ? 'stroke-primary' : 'stroke-[#8b93a0]'} markerEnd={`url(#${on ? 'flow-arrow-hot' : 'flow-arrow'})`} />
              {!e.maybe && <path d={l.d} fill="none" stroke="transparent" strokeWidth={18} className={viaGroup ? 'cursor-move' : 'cursor-pointer'} role="button" tabIndex={-1}
                aria-label={copy('linkTitle', nameOfAny(e.from), nameOfAny(e.to))}
                onPointerDown={ev => onDown(ev, { edge: e })} onContextMenu={ev => onMenu(ev, { edge: key })}><title>{formatOfKinds(e.kinds, '\n')}</title></path>}
              {on && 'edge' in (pick ?? {}) && <text x={l.mx} y={l.my - 10} textAnchor="middle" className="pointer-events-none fill-primary text-xs font-semibold" style={{ paintOrder: 'stroke', stroke: 'var(--background)', strokeWidth: 4 }}>{formatOfKinds(e.kinds, ' · ')}</text>}
              {pick && 'edge' in pick && pick.edge === key && bendsOf(key).map((q, i) => <rect key={i} x={q.x - 6} y={q.y - 6} width={12} height={12} rx={2} role="button" tabIndex={-1}
                aria-label={copy('bend')} className="cursor-move fill-background stroke-primary" strokeWidth={2}
                onPointerDown={ev => onDown(ev, { bend: [key, i] })} onDoubleClick={ev => { ev.stopPropagation(); edit(d => ({ ...d, bends: { ...d.bends, [key]: (d.bends[key] ?? []).filter((_, j) => j !== i) } })); }} />)}
              {label && label !== '0' && <text x={l.mx} y={l.my + 4} textAnchor="middle" className="pointer-events-none fill-muted-foreground text-[12px] font-medium" style={{ paintOrder: 'stroke', stroke: 'var(--surface-muted)', strokeWidth: 6 }}>{label}</text>}
              {!!e.waiting && <g className="pointer-events-none"><rect x={l.mx - 14} y={l.my + 8} width={28} height={17} rx={8.5} className="fill-muted stroke-border" /><text x={l.mx} y={l.my + 20} textAnchor="middle" className="fill-muted-foreground text-xs font-semibold">{e.waiting}</text></g>}
            </g>;
          })}
          {drawn.sources.map(s => {
            const id = srcId(s), p = at(id), on = hot(id), R_SOURCE = radius(id), small = docked(id);
            if (hidden(id)) return null;
            if (byItself.has(id)) return ownCard(id, s.name, kindLabel(t, s.kind_key), Plug);
            const ok = s.status === 'verified';
            return <g key={id} role="button" tabIndex={0} aria-label={`${s.name}: ${kindLabel(t, s.kind_key)}`} aria-pressed={on} className="cursor-pointer focus:outline-none"
              onPointerDown={e => onDown(e, { box: id })} onContextMenu={e => onMenu(e, { node: id })} onKeyDown={ev => { if (ev.key === 'Enter' || ev.key === ' ') { ev.preventDefault(); choose(id); } }}>
              <title>{s.name}</title>
              <circle cx={p.x} cy={p.y} r={R_SOURCE + 6} className="fill-transparent" />
              <circle cx={p.x} cy={p.y} r={R_SOURCE + 3} strokeWidth={on ? 2.5 : 1.5} className={cn('fill-background', on ? 'stroke-primary' : ok ? 'stroke-border-strong' : 'stroke-warning')} />
              <foreignObject x={p.x - (small ? 10 : 14)} y={p.y - (small ? 10 : 14)} width={small ? 20 : 28} height={small ? 20 : 28} className="pointer-events-none"><KindMark kind={s.kind_key} size="sm" className={small ? 'h-5 w-5 rounded-md' : undefined} /></foreignObject>
              {!ok && <circle cx={p.x + R_SOURCE} cy={p.y - R_SOURCE + 2} r={5} className="fill-warning" />}
              {picked(id) && ring(p.x, p.y, R_SOURCE + 9)}
              {!small && <text x={p.x} y={p.y + R_SOURCE + 16} textAnchor="middle" className="pointer-events-none fill-muted-foreground text-[13px]" style={{ paintOrder: 'stroke', stroke: 'var(--background)', strokeWidth: 3 }}>{clip(s.name, 20)}</text>}
            </g>;
          })}
          {drawn.wants.map(w => {
            const id = wantId(w), p = at(id), on = hot(id), R_SOURCE = radius(id), small = docked(id);
            if (hidden(id)) return null;
            return <g key={id} role="button" tabIndex={0} aria-label={copy('wantTitle', nameOf(w.module))} aria-pressed={on} className="cursor-pointer focus:outline-none"
              onPointerDown={e => onDown(e, { box: id })} onContextMenu={e => onMenu(e, { node: id })} onKeyDown={ev => { if (ev.key === 'Enter' || ev.key === ' ') { ev.preventDefault(); choose(id); } }}>
              <circle cx={p.x} cy={p.y} r={R_SOURCE + 6} className="fill-transparent" />
              <circle cx={p.x} cy={p.y} r={R_SOURCE} strokeWidth={on ? 2.5 : 1.5} strokeDasharray="4 3" className={cn('fill-background', on ? 'stroke-primary' : 'stroke-danger')} />
              <Plug x={p.x - (small ? 8 : 10)} y={p.y - (small ? 8 : 10)} width={small ? 16 : 20} height={small ? 16 : 20} className="pointer-events-none text-danger" aria-hidden="true" />
              {picked(id) && ring(p.x, p.y, R_SOURCE + 9)}
              {!small && <text x={p.x} y={p.y + R_SOURCE + 15} textAnchor="middle" className="pointer-events-none fill-danger text-[13px]" style={{ paintOrder: 'stroke', stroke: 'var(--background)', strokeWidth: 3 }}>{copy('connectShort')}</text>}
            </g>;
          })}
          {drawn.workers.map(w => {
            const id = wkId(w), p = at(id), on = hot(id), R_SOURCE = radius(id), small = docked(id), sits = (w.seats ?? []).includes(plan?.home[id] ?? '');
            if (hidden(id)) return null;
            const Icon = w.kind === 'model' ? Sparkles : w.every_minutes ? Clock : Bot;
            const sub = w.kind === 'model' ? copy('workerModel') : w.every_minutes ? everyWords(w.every_minutes) : copy('workerAgent');
            if (byItself.has(id)) return ownCard(id, w.name, sub, Icon);
            return <g key={id} role="button" tabIndex={0} aria-label={`${w.name}: ${sub}`} aria-pressed={on} className="cursor-pointer focus:outline-none"
              onPointerDown={e => onDown(e, { box: id })} onContextMenu={e => onMenu(e, { node: id })} onKeyDown={keyAct(() => choose(id))}>
              <title>{`${w.name} · ${sub}`}</title>
              <circle cx={p.x} cy={p.y} r={R_SOURCE + 6} className="fill-transparent" />
              <rect x={p.x - R_SOURCE - 2} y={p.y - R_SOURCE - 2} width={(R_SOURCE + 2) * 2} height={(R_SOURCE + 2) * 2} rx={w.kind === 'model' ? R_SOURCE + 2 : 12} strokeWidth={on ? 2.5 : 1.5}
                className={cn('fill-background', on ? 'stroke-primary' : 'stroke-border-strong')} />
              <Icon x={p.x - (small ? 8 : 11)} y={p.y - (small ? 8 : 11)} width={small ? 16 : 22} height={small ? 16 : 22} className={cn('pointer-events-none', w.kind === 'model' ? 'text-primary' : 'text-foreground')} aria-hidden="true" />
              {picked(id) && ring(p.x, p.y, R_SOURCE + 11)}
              {(!small || sits) && <text x={p.x} y={p.y + R_SOURCE + (small ? 12 : 16)} textAnchor="middle" className={cn('pointer-events-none fill-muted-foreground', small ? 'text-xs' : 'text-[13px]')} style={{ paintOrder: 'stroke', stroke: 'var(--background)', strokeWidth: 3 }}>{clip(w.name, small ? 16 : 22)}</text>}
              {!small && <text x={p.x} y={p.y + R_SOURCE + 30} textAnchor="middle" className="pointer-events-none fill-muted-foreground text-xs" style={{ paintOrder: 'stroke', stroke: 'var(--background)', strokeWidth: 3 }}>{sub}</text>}
            </g>;
          })}
          {drawn.nodes.map(n => {
            if (hidden(n.id)) return null;
            const p = at(n.id), on = hot(n.id);
            const r = radius(n.id);
            const from = !!linking && linking.from === n.id;
            const target = !!linking && !!linking.from && linking.from !== n.id && n.installed;
            const waiting = waitingWords(t, [n]), missing = g.edges.filter(e => e.to === n.id && stuck(e)).length;
            const sub = !n.installed ? copy('notInstalled') : waiting ? t('place.waits', { what: waiting }) : !n.ready ? copy('needsConnection') : '';
            const Icon = MODULE_ICONS[n.id] ?? Boxes;
            return <g key={n.id} role="button" tabIndex={0} aria-pressed={on} aria-label={sub ? `${n.name}: ${sub}` : n.name} className="cursor-pointer focus:outline-none"
              onPointerDown={e => onDown(e, { box: n.id })} onContextMenu={e => onMenu(e, { node: n.id })} onKeyDown={keyAct(() => choose(n.id))}>
              {(target || from) && <rect x={p.x - HW - 5} y={p.y - HH - 5} width={HW * 2 + 10} height={HH * 2 + 10} rx={12} className="fill-none stroke-primary" strokeOpacity={from ? 1 : 0.5} strokeWidth={2} strokeDasharray={from ? undefined : '3 4'} />}
              <rect x={p.x - HW} y={p.y - HH} width={HW * 2} height={HH * 2} rx={8} strokeWidth={on || from ? 2 : 1} strokeDasharray={n.installed ? undefined : '5 4'}
                className={cn('fill-surface', on || from ? 'stroke-primary' : 'stroke-border-strong')} style={{ filter: 'drop-shadow(0 1px 1px rgb(20 24 31 / .06))' }} />
              <Icon x={p.x - HW + 12} y={p.y - HH + 11} width={17} height={17} className="pointer-events-none text-primary" aria-hidden="true" />
              <text x={p.x - HW + 12} y={p.y + HH - 13} className={cn('pointer-events-none text-[14px] font-semibold', n.installed ? 'fill-foreground' : 'fill-muted-foreground')}>{clip(n.name, 18)}</text>
              {waiting && <text x={p.x + HW - 12} y={p.y - HH + 24} textAnchor="end" className="pointer-events-none fill-warning text-[12px] font-semibold">{waiting}</text>}
              {n.installed && missing > 0 && <circle cx={p.x + HW - 2} cy={p.y - HH + 2} r={6} className="pointer-events-none fill-danger" />}
              {!n.builtin && <text x={p.x} y={p.y + r + 31} textAnchor="middle" className="hidden">{copy('ownShort')}</text>}
              {picked(n.id) && sel.length > 1 && <rect x={p.x - HW - 6} y={p.y - HH - 6} width={HW * 2 + 12} height={HH * 2 + 12} rx={12} fill="var(--primary)" fillOpacity={0.1} stroke="var(--primary)" strokeOpacity={0.7} strokeWidth={1.5} className="pointer-events-none" />}
            </g>;
          })}
          {ends.map(({ n, a, b }) => {
            const on = endId === n.id, name = copy('after', n.name), spot = suggested.find(x => x.end.n.id === n.id)?.spot;
            return <g key={`${n.id}+`} role="button" tabIndex={0} aria-label={name} aria-haspopup="dialog" aria-expanded={on} className="group cursor-pointer focus:outline-none"
              onPointerDown={e => e.stopPropagation()} onClick={e => { e.stopPropagation(); clearSel(); setEndId(n.id); }} onKeyDown={keyAct(() => setEndId(n.id))}>
              <title>{untaken(n.id).map(words.name).join(', ')}</title>
              <path d={`M${a.x},${a.y} L${b.x},${b.y}`} strokeWidth={1.5} strokeDasharray="3 3" className="stroke-primary" fill="none" />
              {spot && <path d={spot.left > b.x ? `M${b.x},${b.y} H${(b.x + 13 + spot.left) / 2} V${(spot.top + spot.bottom) / 2} H${spot.left}` : `M${b.x},${b.y} V${spot.top}`} strokeWidth={1.25} strokeDasharray="3 3" className="stroke-primary" opacity={0.5} fill="none" />}
              <circle cx={b.x} cy={b.y} r={22} fill="transparent" />
              <circle cx={b.x} cy={b.y} r={13} strokeWidth={1.5} strokeDasharray={on ? undefined : '3 3'} className={cn('stroke-primary group-hover:fill-primary/10 group-focus-visible:[stroke-dasharray:none]', on ? 'fill-primary/10' : 'fill-background')} />
              <Plus x={b.x - 7} y={b.y - 7} width={14} height={14} className="pointer-events-none text-primary" aria-hidden="true" />
            </g>;
          })}
          {folded.map(grp => {
            const id = groupNodeId(grp), p = at(id), on = hot(id);
            const inside = membersOn(grp);
            const mods = inside.map(m => g.nodes.find(n => n.id === m)).filter((n): n is FlowNode => !!n);
            const { count } = waitingIn(mods);
            const trouble = mods.some(n => n.installed && g.edges.some(e => e.to === n.id && stuck(e))) || inside.some(m => m.startsWith('want:'));
            return <g key={id} role="button" tabIndex={0} aria-pressed={on} aria-label={grp.name} className="cursor-pointer focus:outline-none"
              onPointerDown={e => onDown(e, { box: id })} onContextMenu={e => onMenu(e, { node: id })} onDoubleClick={() => updateGroup(grp.id, { collapsed: false })} onKeyDown={keyAct(() => selectOnly(id))}>
              <rect x={p.x - R_GROUP} y={p.y - R_GROUP} width={R_GROUP * 2} height={R_GROUP * 2} rx={20} fill={grp.color} fillOpacity={0.16} stroke={grp.color} strokeWidth={on ? 3.5 : 2} />
              {mods.slice(0, 4).map((n, i) => {
                const Icon = MODULE_ICONS[n.id] ?? Boxes;
                return <Icon key={n.id} x={p.x - 22 + (i % 2) * 26} y={p.y - 22 + Math.floor(i / 2) * 26} width={18} height={18} className="pointer-events-none text-foreground" aria-hidden="true" />;
              })}
              {mods.length === 0 && <Group x={p.x - 12} y={p.y - 12} width={24} height={24} className="pointer-events-none text-foreground" aria-hidden="true" />}
              <text x={p.x} y={p.y + R_GROUP + 18} textAnchor="middle" className="pointer-events-none fill-foreground text-[15px] font-semibold" style={{ paintOrder: 'stroke', stroke: 'var(--background)', strokeWidth: 4 }}>{clip(grp.name, 22)}</text>
              {inside.length > 4 && <text x={p.x + R_GROUP - 10} y={p.y + R_GROUP - 8} textAnchor="end" className="pointer-events-none fill-muted-foreground text-xs font-semibold">+{inside.length - 4}</text>}
              {!!count && <g className="pointer-events-none"><circle cx={p.x + R_GROUP - 4} cy={p.y - R_GROUP + 4} r={11} className="fill-warning" /><text x={p.x + R_GROUP - 4} y={p.y - R_GROUP + 8} textAnchor="middle" className="fill-warning-foreground text-xs font-bold">{count > 99 ? '99+' : count}</text></g>}
              {trouble && <g className="pointer-events-none"><circle cx={p.x - R_GROUP + 4} cy={p.y - R_GROUP + 4} r={8} className="fill-danger" /><text x={p.x - R_GROUP + 4} y={p.y - R_GROUP + 8} textAnchor="middle" className="fill-white text-xs font-bold">!</text></g>}
            </g>;
          })}
        </g>
        {marquee && <rect x={Math.min(marquee.a.x, marquee.b.x)} y={Math.min(marquee.a.y, marquee.b.y)} width={Math.abs(marquee.a.x - marquee.b.x)} height={Math.abs(marquee.a.y - marquee.b.y)}
          fill="var(--primary)" fillOpacity={0.06} stroke="var(--primary)" strokeOpacity={0.55} strokeWidth={1} rx={2} className="pointer-events-none" />}
      </svg>}
      {!over && suggested.map(({ end, item, spot }) => <Suggestion key={end.n.id} after={end.n} item={item} at={spot} view={view} onAdded={added}
        onClose={() => edit(d => ({ ...d, closedSuggestions: [...(d.closedSuggestions ?? []), suggestionKey(end.n.id, item.id)] }))} />)}
      {!over && openEnd && <Popover open onOpenChange={o => { if (!o) setEndId(null); }}>
        <PopoverAnchor asChild><span aria-hidden="true" className="pointer-events-none absolute" style={{ left: view.x + (openEnd.b.x - 13) * view.k, top: view.y + (openEnd.b.y - 13) * view.k, width: 26 * view.k, height: 26 * view.k }} /></PopoverAnchor>
        <NextCard node={openEnd.n} side="out" kinds={untaken(openEnd.n.id)} installed={joinable(openEnd.n, 'out').filter(m => m.fits)} ways={ways} onAdded={added} onClose={() => setEndId(null)} />
      </Popover>}
      {strip && <ViewStrip views={views} value={alone ? viewKey(alone) : null} manage={manage} onPick={setLine} onNew={() => setNaming('new')} onEdit={() => setNaming('edit')} />}
      {naming && <ViewForm view={naming === 'edit' ? alone : null} views={views} modules={installedModules} onClose={() => setNaming(false)} onSaved={key => { setNaming(false); setLine(key, naming === 'edit'); }} />}
      {alone && !hub && <LineMap view={alone} nodes={g.nodes} links={lineLinks} piece={params.get('piece')} whoOf={whoOf} nameOf={id => nameOfAny(boxOfEnd(id))} onPick={setHub} onPiece={setPiece} />}
      {hub && <Hub key={hub.id} node={hub} Icon={MODULE_ICONS[hub.id] ?? Boxes} manage={manage} ins={topicsOf(hub, 'in')} outs={topicsOf(hub, 'out')} ways={ways} onAdded={id => shown([id])}
        workers={drawn.workers} accounts={drawn.sources.filter(s => { const at = standOf(s, hub.id); return at?.role === 'connection' || (at?.role === 'source' && !at.topic); })} wants={drawn.wants.filter(w => w.module === hub.id)}
        sitters={sittersOf(hub).map(({ id, seated }) => ({ id, name: nameOfAny(id), leave: seated ? () => seatStep(id, hub.id, false) : undefined }))}
        seats={[...drawn.workers.filter(w => w.kind === 'agent').map(w => ({ id: wkId(w), name: w.name, Icon: Bot })), ...drawn.sources.filter(s => isSource(s) && standOf(s, hub.id)?.role !== 'connection').map(s => ({ id: srcId(s), name: s.name, Icon: Plug }))]
          .filter(o => !(hub.seat ?? []).includes(holderOf(o.id) ?? '')).map(o => ({ ...o, run: () => seatStep(o.id, hub.id, true) }))}
        openTo={screenOf(hub)} problem={linking || (sideOpen && details !== hub.id) ? null : wireProblem} backTo={alone?.name ?? copy('wholeFlow')} onBack={() => setHub(null)} onAccount={s => { setPanel(null); setPick({ source: srcId(s) }); }} onWant={w => { setPanel(null); setPick({ want: wantId(w) }); }}
        onAddAccount={() => { setPick(null); setPanel('addSource'); setScope(hub.id); setSlot('account'); }} onDetails={() => { setPanel(null); setPick({ node: hub.id }); setDetails(hub.id); }} />}

      <header className="absolute inset-x-0 top-0 z-10 flex h-16 items-center gap-3 border-b border-border bg-surface pl-14 pr-3 md:px-6">
        <PlaceMark />
        <div className="min-w-0 shrink-0"><h1 className="font-display text-lg font-semibold leading-6">{copy('title')}</h1><PlaceSummary /></div>
        {manage && <div data-tour="flow-add" className="ms-auto">
          <DropdownMenu>
            <DropdownMenuTrigger asChild><Button size="sm"><Plus className="h-4 w-4" aria-hidden="true" />{copy('install')}</Button></DropdownMenuTrigger>
            <DropdownMenuContent align="end" className="min-w-[17rem] p-1.5">
              {ways.map(({ label, hint, icon: I, run }) => <DropdownMenuItem key={label} onSelect={run} className="gap-3 py-2">
                <span className="flex h-9 w-9 shrink-0 items-center justify-center rounded-md bg-primary/10 text-primary"><I className="h-4 w-4" aria-hidden="true" /></span>
                <span><span className="block font-medium">{label}</span><span className="block text-caption text-muted-foreground">{hint}</span></span>
              </DropdownMenuItem>)}
            </DropdownMenuContent>
          </DropdownMenu>
        </div>}
      </header>
      {!hub && !linking && !sideOpen && wireProblem && <div className={cn(strip ? 'top-[7.75rem]' : 'top-[4.5rem]', 'absolute inset-x-3 z-10 mx-auto max-w-md rounded-lg border border-border bg-surface p-3 shadow-md')}>{wireProblem}</div>}
      {linking && <div role="status" className="absolute inset-x-3 top-16 z-10 mx-auto flex max-w-md flex-col gap-2 rounded-lg border border-primary bg-background/95 p-3 shadow-md md:inset-x-auto md:left-1/2 md:w-[28rem] md:-translate-x-1/2">
        <div className="flex items-start gap-2">
          <p className="min-w-0 flex-1 text-sm">{askKind ? copy('pickKind', nameOf(askKind.from), nameOf(askKind.to)) : linking.from ? copy('linkingTo', nameOfAny(linking.from)) : copy('linkingFrom')}</p>
          <button type="button" aria-label={copy('cancel')} className="rounded p-1 text-muted-foreground hover:text-foreground" onClick={stopLink}><X className="h-4 w-4" aria-hidden="true" /></button>
        </div>
        {askKind && (askKind.kinds.length
          ? <div className="flex flex-wrap gap-2">{askKind.kinds.map(k => <Button key={k} size="sm" variant="outline" loading={wire.isPending && wire.variables?.kind === k} onClick={() => wire.mutate({ ...askKind, connected: true, kind: k }, { onSuccess: () => stopLink() })}>{words.name(k)}</Button>)}</div>
          : <p className="text-sm text-muted-foreground">{copy('nothingToGive')}</p>)}
        {wire.isPending && !askKind && <p className="text-sm text-muted-foreground">{copy('linking')}</p>}
        {wireProblem}
      </div>}
      {sel.length > 1 && !linking && <div role="toolbar" aria-label={copy('selection')} className={cn(strip ? 'top-[7.75rem]' : 'top-[4.5rem]', 'absolute left-1/2 z-20 flex max-w-[calc(100%-1.5rem)] -translate-x-1/2 flex-wrap items-center justify-center gap-1 rounded-lg border border-border bg-background/95 p-1.5 shadow-md')}>
        <span role="status" aria-label={copy('groupPicked', sel.length)} className="inline-flex h-8 min-w-8 items-center justify-center rounded-full bg-primary px-2 text-sm font-semibold text-primary-foreground">{sel.length}</span>
        {[...(flowMode ? [] : [{ label: copy('group'), icon: Group, run: groupSel }, ...(sel.some(inGroup) ? [{ label: copy('ungroup'), icon: Ungroup, run: ungroupSel }] : []), ...ALIGNS.map(a => ({ label: a.label, icon: a.icon, run: () => alignSel(a.how) }))]), { label: copy('hide'), icon: EyeOff, run: removeSel }, { label: copy('cancel'), icon: X, run: clearSel }].map(b => {
          const B = b.icon;
          return <button key={b.label} type="button" aria-label={b.label} title={b.label} onClick={b.run} className="inline-flex h-8 w-8 items-center justify-center rounded-full hover:bg-surface-muted focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"><B className="h-4 w-4" aria-hidden="true" /></button>;
        })}
      </div>}
      {menu && menuItems.length > 0 && <div role="menu" aria-label={copy('menu')} onContextMenu={e => e.preventDefault()}
        className="absolute z-30 min-w-[13rem] overflow-hidden rounded-lg border border-border bg-background py-1 shadow-lg"
        style={{ left: Math.min(menu.x, (box.current?.clientWidth ?? 9999) - 220), top: Math.min(menu.y, (box.current?.clientHeight ?? 9999) - 40 * menuItems.length - 60) }}>
        {sel.length > 1 && menuBox && <div className="flex flex-wrap gap-0.5 border-b border-border px-1.5 pb-1">{ALIGNS.map(a => {
          const A = a.icon;
          return <button key={a.how} type="button" role="menuitem" aria-label={a.label} title={a.label} onClick={() => { alignSel(a.how); setMenu(null); }} className="inline-flex h-8 w-8 items-center justify-center rounded-md hover:bg-surface-muted"><A className="h-4 w-4" aria-hidden="true" /></button>;
        })}</div>}
        {menuItems.map(it => {
          const I = it.icon;
          return <button key={it.label} type="button" role="menuitem" onClick={() => { setMenu(null); it.run(); }}
            className={cn('flex w-full items-center gap-2.5 px-3 py-2 text-left text-sm hover:bg-surface-muted focus-visible:bg-surface-muted focus-visible:outline-none', it.danger && 'text-danger')}>
            <I className="h-4 w-4 shrink-0" aria-hidden="true" /><span>{it.label}</span></button>;
        })}
      </div>}
      {!over && <div role="toolbar" aria-label={copy('toolbar')} className="absolute bottom-4 left-4 flex max-w-[calc(100%-2rem)] flex-wrap gap-0.5 rounded-lg border border-border bg-surface p-0.5 shadow-xs">
        {manage && <Tool label={copy('linkStart')} icon={Link2} pressed={!!linking} onClick={() => (linking ? stopLink() : startLink(null))} />}
        <Tool label={copy('toolSelect')} icon={MousePointer2} pressed={tool === 'select'} onClick={() => setTool('select')} />
        <Tool label={copy('toolHand')} icon={Hand} pressed={tool === 'hand'} onClick={() => setTool('hand')} />
        <Tool label={copy('layoutShort')} icon={Workflow} pressed={flowMode} onClick={() => setMode(flowMode ? 'free' : 'flow')} />
        {!flowMode && <Tool label={copy('group')} icon={Group} disabled={sel.length === 0} onClick={groupSel} />}
        {!flowMode && <Tool label={copy('lineSquare')} icon={Route} pressed={doc.route === 'square'} onClick={toggleRoute} />}
        <Tool label={copy('showOthers')} icon={Eye} pressed={showAll} onClick={() => setShowAll(v => !v)} />
        <Tool label={copy('stateButton')} icon={Activity} pressed={panel === 'state'} onClick={() => togglePanel('state')} />
        <Tool label={copy('live')} icon={Radio} onClick={() => navigate('/live')} />
        <Tool label={openCalls > 0 ? `${copy('jobs')}: ${openCalls}` : copy('jobs')} icon={ListChecks} pressed={panel === 'jobs'} badge={openCalls} onClick={() => togglePanel('jobs')} />
        <span aria-hidden="true" className="mx-0.5 hidden w-px self-stretch bg-border md:block" />
        <Tool label={copy('undo')} icon={Undo2} disabled={past.current.length === 0} onClick={undo} />
        <Tool label={copy('redo')} icon={Redo2} disabled={future.current.length === 0} onClick={redo} />
        <Tool label={copy('zoomIn')} icon={Plus} onClick={() => zoomMid(1.2)} />
        <Tool label={copy('zoomOut')} icon={Minus} onClick={() => zoomMid(1 / 1.2)} />
        <Tool label={copy('fit')} icon={Maximize2} onClick={fit} />
        {doc.hidden.length > 0 && <Tool label={copy('showHidden', doc.hidden.length)} icon={RotateCcw} badge={doc.hidden.length} onClick={restoreHidden} />}
      </div>}
      <aside data-tour="flow-side" aria-live="polite" className={cn(
        'absolute z-20 flex min-w-0 flex-col gap-4 overflow-y-auto border border-border bg-background/95 p-4 shadow-md backdrop-blur [overflow-wrap:anywhere]',
        'inset-x-0 bottom-0 max-h-[60%] rounded-t-lg md:inset-x-auto md:bottom-3 md:right-3 md:top-[4.25rem] md:max-h-none md:w-80 md:rounded-lg',
        !sideOpen && 'hidden',
      )}>{side}</aside>
    </>}</QueryState>
  </div>;
}
