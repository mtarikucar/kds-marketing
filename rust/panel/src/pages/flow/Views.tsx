import { useEffect, useLayoutEffect, useMemo, useRef, useState, type FormEvent } from 'react';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { Boxes, Check, Pencil, Plus, Trash2, type LucideIcon } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { getFlowPieces, saveFlowView, type FlowNode, type FlowView } from '@/api/flow';
import { useSession } from '@/auth/useSession';
import { ErrorCallout } from '@/components/ErrorCallout';
import { Button, Checkbox, Dialog, DialogContent, DialogFooter, DialogHeader, DialogTitle, Input, cn, filterChip } from '@/components/ui';
import { flowKey, useKindWords } from '@/lib/flow';
import { MODULE_ICONS, waitingWords } from '@/layout/place';
import { FormField } from '@/pages/modules/FormField';
import { useFlowCopy } from './copy';
import { Pieces, reachOf, wentAlong } from './Pieces';
import { BOX_H, BOX_W, viewPlan, type ViewLink } from './viewLayout';
import { SCREEN_REFRESH_MS } from '@/lib/refresh';

/** A view's name in the address: a found one goes by its first module, so a saved one may share its name. */
export const viewKey = (v: FlowView) => (v.saved ? v.name : `~${v.module_ids[0] ?? ''}`);

/** The whole flow, the lines of work found in it, those somebody saved, and a new one. */
export function ViewStrip({ views, value, manage, onPick, onNew, onEdit }: {
  views: FlowView[]; value: string | null; manage: boolean; onPick: (key: string | null) => void; onNew: () => void; onEdit: () => void;
}) {
  const copy = useFlowCopy();
  const strip = useRef<HTMLDivElement>(null);
  // The one shown is never out of sight, however many stand before it.
  useEffect(() => { strip.current?.querySelector('[aria-pressed="true"]')?.parentElement?.scrollIntoView?.({ block: 'nearest', inline: 'nearest' }); }, [value]);
  const square = 'inline-flex h-10 w-10 md:h-8 md:w-8 shrink-0 items-center justify-center rounded-md text-muted-foreground hover:text-primary focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring';
  return <div ref={strip} role="group" aria-label={copy('views')} className="absolute inset-x-0 top-16 z-[4] flex h-[3.25rem] items-center gap-1.5 strip border-b border-border bg-surface px-3 md:px-6">
    <button type="button" aria-pressed={value === null} onClick={() => onPick(null)} className={filterChip(value === null)}>{copy('wholeFlow')}</button>
    {views.map(v => {
      const key = viewKey(v), on = value === key;
      return <span key={key} className="flex shrink-0 items-center"><button type="button" aria-pressed={on} onClick={() => onPick(key)} className={filterChip(on)}>{v.name}</button>
        {on && manage && <button type="button" aria-label={copy('editView', v.name)} title={copy('editView', v.name)} onClick={onEdit} className={square}><Pencil className="h-3.5 w-3.5" aria-hidden="true" /></button>}</span>;
    })}
    {manage && <button type="button" aria-label={copy('newView')} title={copy('newView')} onClick={onNew} className={cn(square, 'border border-dashed border-border-strong hover:border-primary')}><Plus className="h-4 w-4" aria-hidden="true" /></button>}
  </div>;
}

/** Names a line of work and picks its modules; a saved one is taken away here too. */
export function ViewForm({ view, views, modules, onClose, onSaved }: { /** None: a new one. */ view: FlowView | null; views: FlowView[]; modules: FlowNode[]; onClose: () => void; onSaved: (key: string | null) => void }) {
  const copy = useFlowCopy();
  const client = useQueryClient();
  const workspaceId = useSession().data?.current_workspace;
  const [name, setName] = useState(view?.name ?? '');
  const [ids, setIds] = useState<string[]>(view?.module_ids ?? []);
  const kept = name.trim();
  const taken = views.some(v => v.saved && v.name === kept && v.name !== (view?.saved ? view.name : null));
  // Sent only when changed: the server keeps a module that is not installed now, for when it is again.
  const same = !!view?.saved && ids.length === view.module_ids.length && ids.every(id => view.module_ids.includes(id));
  const ready = !!kept && !taken && (same || ids.length > 0);
  const save = useMutation({
    mutationFn: (remove: boolean) => {
      if (!view?.saved) return saveFlowView({ name: kept, module_ids: ids });
      return saveFlowView(remove ? { name: view.name, remove } : { name: view.name, new_name: kept, ...(same ? {} : { module_ids: ids }) });
    },
    onSuccess: (g, remove) => { client.setQueryData(flowKey(workspaceId), g); onSaved(remove ? null : kept); },
  });
  const submit = (e: FormEvent) => { e.preventDefault(); if (ready) save.mutate(false); };
  return <Dialog open onOpenChange={o => { if (!o) onClose(); }}>
    <DialogContent aria-describedby={undefined}>
      <DialogHeader><DialogTitle>{view ? copy('editView', view.name) : copy('newView')}</DialogTitle></DialogHeader>
      <form onSubmit={submit} className="flex flex-col gap-4">
        <FormField label={copy('viewName')} htmlFor="view-name"><Input id="view-name" aria-invalid={taken || undefined} aria-describedby={taken ? 'view-taken' : undefined} value={name} onChange={e => setName(e.target.value)} required maxLength={60} autoComplete="off" />
          {taken && <p id="view-taken" role="alert" className="mt-1 text-sm text-danger">{copy('viewTaken')}</p>}</FormField>
        <fieldset className="min-w-0">
          <legend className="mb-1.5 text-sm font-medium">{copy('modulesGroup')}</legend>
          <ul className="grid max-h-64 gap-x-3 overflow-y-auto sm:grid-cols-2">{modules.map(n => {
            const Icon = MODULE_ICONS[n.id] ?? Boxes;
            return <li key={n.id}><label className="flex min-h-10 cursor-pointer items-center gap-2.5 rounded-md px-2 text-sm hover:bg-surface-muted">
              <Checkbox checked={ids.includes(n.id)} onCheckedChange={on => setIds(v => (on === true ? [...v, n.id] : v.filter(x => x !== n.id)))} />
              <Icon className="h-4 w-4 shrink-0 text-primary" aria-hidden="true" /><span className="min-w-0 truncate">{n.name}</span></label></li>;
          })}</ul>
        </fieldset>
        <ErrorCallout error={save.error} />
        <DialogFooter>
          {view?.saved && <Button type="button" variant="ghost" className="mr-auto text-danger" disabled={save.isPending} onClick={() => save.mutate(true)}><Trash2 className="h-4 w-4" aria-hidden="true" />{copy('removeView')}</Button>}
          <Button type="submit" loading={save.isPending} disabled={!ready}>{copy('save')}</Button>
        </DialogFooter>
      </form>
    </DialogContent>
  </Dialog>;
}

/** What is in the modules of a view now, and the one `record` belongs to: in the list, or asked for by itself. */
function usePieces(modules: string[], record: string | null) {
  const workspaceId = useSession().data?.current_workspace;
  const key = ['flow-pieces', workspaceId] as const, enabled = !!workspaceId, refetchInterval = SCREEN_REFRESH_MS;
  const all = useQuery({ queryKey: [...key, modules], queryFn: () => getFlowPieces({ modules }), enabled: enabled && modules.length > 0, refetchInterval });
  const pieces = all.data?.pieces;
  const listed = pieces?.find(p => p.steps.some(s => s.record_id === record));
  const one = useQuery({ queryKey: [...key, 'record', record], queryFn: () => getFlowPieces({ record: record! }), enabled: enabled && !!record && !!pieces && !listed, refetchInterval });
  const picked = record ? listed ?? one.data?.pieces[0] ?? null : null;
  return { pieces: pieces && picked && !listed ? [picked, ...pieces] : pieces, picked, error: all.error ?? one.error };
}

/** One line of work alone: its modules left to right, what went from one to the next, who works in each on what, and what passes through now. */
export function LineMap({ view, nodes, links, piece, whoOf, nameOf, onPick, onPiece }: {
  view: FlowView; nodes: FlowNode[]; links: ViewLink[]; /** A record of the piece followed. */ piece: string | null;
  /** Who works in a module, '' when nobody does. */ whoOf: (n: FlowNode) => string; nameOf: (id: string) => string; onPick: (id: string) => void; onPiece: (id: string | null) => void;
}) {
  const copy = useFlowCopy();
  const { t } = useTranslation();
  const words = useKindWords();
  const plan = useMemo(() => viewPlan(view.module_ids, links), [view.module_ids, links]);
  const { pieces, picked, error } = usePieces(view.module_ids, piece);
  const room = useRef<HTMLDivElement>(null);
  const [scale, setScale] = useState(1);
  useLayoutEffect(() => {
    const measure = () => { const w = room.current?.clientWidth ?? 0; setScale(w ? Math.min(1, Math.max(0.85, (w - 32) / plan.width)) : 1); };
    measure();
    window.addEventListener('resize', measure);
    return () => window.removeEventListener('resize', measure);
  }, [plan.width]);
  const node = (id: string) => nodes.find(n => n.id === id);
  const said = (l: ViewLink) => l.kinds.map(words.name).join(', ');
  const short = (l: ViewLink) => `${clip(words.name(l.kinds[0] ?? '').split(' / ')[0]!, 13)}${l.kinds.length > 1 ? ` +${l.kinds.length - 1}` : ''}`;
  const card = (id: string) => {
    const n = node(id);
    if (!n) return null;
    const Icon: LucideIcon = MODULE_ICONS[id] ?? Boxes, waits = waitingWords(t, [n]);
    const who = whoOf(n) || copy('nobodyHere'), what = waits ? t('place.waits', { what: waits }) : copy('nothingWaits');
    const reach = picked && reachOf(picked, id);
    return <button type="button" aria-label={`${n.name}: ${who}, ${what}${reach === 'passed' ? `, ${copy('passedHere')}` : reach === 'here' ? `, ${copy('isHere')}` : reach === 'ahead' ? `, ${copy('isAhead')}` : ''}`} aria-current={reach === 'here' ? 'step' : undefined} onClick={() => onPick(id)} style={{ minHeight: BOX_H }} className={cn('relative flex w-full flex-col justify-between rounded-lg border border-border-strong bg-surface p-2.5 text-left hover:border-primary focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring', reach === 'here' && 'border-primary ring-2 ring-primary', reach === 'ahead' && 'opacity-50')}>
      {reach === 'passed' && <span aria-hidden="true" className="absolute -right-2.5 -top-2.5 inline-flex h-5 w-5 items-center justify-center rounded-full bg-primary text-primary-foreground"><Check className="h-3 w-3" /></span>}
      <span className="flex w-full items-center gap-2 text-[13px] font-semibold"><Icon className="h-4 w-4 shrink-0 text-primary" aria-hidden="true" /><span className="truncate">{n.name}</span></span>
      <span className="flex w-full flex-col text-xs"><span className="truncate text-muted-foreground">{who}</span>
        <span className={waits ? 'font-medium text-warning' : 'text-muted-foreground'}>{what}</span></span>
    </button>;
  };
  return <section aria-label={view.name} className="absolute inset-x-0 bottom-0 top-[7.25rem] z-[3] flex flex-col overflow-auto bg-background">
    {view.module_ids.length === 0 && <p className="p-6 text-center text-sm text-muted-foreground">{copy('viewEmpty')}</p>}
    <div ref={room} className="hidden flex-1 items-center p-4 md:flex">
      <div className="mx-auto shrink-0" style={{ width: plan.width * scale, height: plan.height * scale }}>
        <div className="relative origin-top-left" style={{ width: plan.width, height: plan.height, transform: scale === 1 ? undefined : `scale(${scale})` }}>
          <svg className="absolute inset-0 overflow-visible" width={plan.width} height={plan.height} aria-hidden="true">{plan.lines.map(l => {
            const live = (l.moved ?? 0) > 0;
            return <g key={`${l.from}>${l.to}`} opacity={picked && !wentAlong(picked, l.from, l.to, l.kinds) ? 0.35 : undefined}>
              <path d={l.d} fill="none" strokeWidth={live ? 2 : 1.5} strokeDasharray={live ? undefined : '3 4'} className={live ? 'stroke-primary' : 'stroke-border-strong'} />
              <path d={`M${l.end.x - 9},${l.end.y - 5} L${l.end.x - 1},${l.end.y} L${l.end.x - 9},${l.end.y + 5} z`} className={live ? 'fill-primary' : 'fill-border-strong'} />
              <text x={l.label.x} y={l.label.y - 6} textAnchor="middle" className="fill-muted-foreground text-xs">{short(l)}{l.tight && live && <tspan dx={4} className="fill-primary font-semibold">{l.moved}</tspan>}</text>
              {!l.tight && live && <text x={l.label.x} y={l.label.y + 16} textAnchor="middle" className="fill-primary text-[12px] font-semibold">{l.moved}</text>}
            </g>;
          })}</svg>
          <ul className="sr-only">{plan.lines.map(l => <li key={`${l.from}>${l.to}`}>{node(l.from)?.name} → {node(l.to)?.name}: {said(l)} {l.moved ?? ''}</li>)}</ul>
          {plan.boxes.map(b => <div key={b.id} className="absolute" style={{ left: b.x, top: b.y, width: BOX_W }}>{card(b.id)}</div>)}
        </div>
      </div>
    </div>
    {view.module_ids.length > 0 && <div className="order-first md:order-none"><Pieces pieces={pieces} picked={picked} error={error} nameOf={nameOf} onPick={onPiece} /></div>}
    <ol className="flex flex-col p-3 pb-24 md:hidden">{plan.boxes.map((b, i) => {
      const into = plan.lines.filter(l => l.to === b.id && (l.moved ?? 0) > 0);
      return <li key={b.id}>
        {i > 0 && <div className="ml-5 flex min-h-5 flex-col justify-center border-l-2 border-primary py-1.5 pl-3 text-xs text-muted-foreground">{into.map(l => <span key={l.from}>{node(l.from)?.name}: {said(l)} <span className="font-semibold text-primary">{l.moved}</span></span>)}</div>}
        {card(b.id)}</li>;
    })}</ol>
  </section>;
}

const clip = (s: string, n: number) => (s.length > n ? `${s.slice(0, n - 1).trimEnd()}…` : s);
