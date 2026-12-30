import { useState, type ReactNode } from 'react';
import { useNavigate } from 'react-router-dom';
import { useTranslation } from 'react-i18next';
import { Layers, ChevronDown, X, type LucideIcon } from 'lucide-react';
import { wireFlow, type FlowNode } from '@/api/flow';
import { installModule } from '@/api/modules';
import { PopoverClose, PopoverContent, Spinner, cn } from '@/components/ui';
import { ErrorCallout } from '@/components/ErrorCallout';
import { Maker, fittingAt, itemPage, useAddable } from '@/pages/showcase/items';
import { useDeal } from '@/pages/showcase/shared';
import { useFlowCopy } from './copy';

/** An installed module a line could join to this end. */
export interface NextModule { id: string; name: string; text: string; Icon: LucideIcon; /** It gives what the other takes. */ fits: boolean; run: () => void }
/** Where else something new comes from. */
export interface NextWay { label: string; icon: LucideIcon; run: () => void }

/** How many modules to add an end names before the rest is asked for. */
const FEW = 4;

/** Adds a module at one end of another, and joins the two. */
export function useAddAt(node: string, side: 'in' | 'out', onAdded: (id: string) => void) {
  const { t } = useTranslation();
  return useDeal(async (id: string) => {
    await installModule(id);
    // Most lines are there by themselves; this also puts back one that was taken off before.
    await wireFlow({ ...(side === 'out' ? { from: node, to: id } : { from: id, to: node }), connected: true });
    return id;
  }, () => t('showcase.added'), onAdded);
}

/**
 * What can stand at one end of a module: the modules that fit there, connected when they run
 * already and added when they do not, then where else to look. What fits is read from the kinds
 * each module gives and takes, never from which module it is.
 */
export function NextCard({ node, side, kinds, installed, ways, onAdded, onClose }: {
  node: FlowNode; side: 'in' | 'out'; /** What this end gives or takes. */ kinds: string[];
  installed: NextModule[]; ways: NextWay[]; onAdded: (id: string) => void; onClose: () => void;
}) {
  const copy = useFlowCopy();
  const { t } = useTranslation();
  const navigate = useNavigate();
  const add = useAddAt(node.id, side, (id) => { onClose(); onAdded(id); });
  const addable = useAddable();
  const [every, setEvery] = useState(false);
  const fitting = fittingAt(addable.items, side, kinds);
  const row = 'flex min-h-11 w-full items-center gap-3 rounded-md px-3 py-2 text-left hover:bg-surface-muted focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring disabled:opacity-60';
  const module = (id: string, name: string, text: ReactNode, Icon: LucideIcon, act: string, run: () => void) => <li key={id}>
    <button type="button" aria-label={`${act}: ${name}`} disabled={add.isPending} onClick={run} className={row}>
      <Icon className="h-5 w-5 shrink-0 text-primary" aria-hidden="true" />
      <span className="min-w-0 flex-1"><span className="block truncate text-sm font-medium">{name}</span>{typeof text === 'string' ? <span className="block truncate text-xs text-muted-foreground">{text}</span> : text}</span>
      <span className="shrink-0 text-xs font-medium text-primary">{act}</span>
    </button>
  </li>;
  const connect = (fits: boolean) => installed.filter(m => m.fits === fits).map(m => module(m.id, m.name, m.text, m.Icon, copy('linkStart'), () => { onClose(); m.run(); }));
  const rows = [
    ...connect(true),
    // What another business offers is read before it is taken.
    ...(every ? fitting : fitting.slice(0, FEW)).map(m => module(`+${m.id}`, m.name, m.own ? m.text : <Maker item={m} />, m.Icon, t(m.offer ? 'showcase.look' : 'showcase.add'), () => (m.offer ? navigate(itemPage(m.id)) : add.mutate(m.id)))),
  ];
  const others = connect(false);
  const [all, setAll] = useState(false);
  const title = copy(side === 'out' ? 'after' : 'before', node.name);
  return <PopoverContent aria-label={title} align="center" collisionPadding={12} className="flex max-h-[var(--radix-popover-content-available-height)] w-[min(20rem,calc(100vw-1.5rem))] flex-col overflow-y-auto p-1.5">
    <div className="flex items-center gap-2 px-3 py-1">
      <h2 className="min-w-0 flex-1 truncate text-sm font-semibold">{title}</h2>
      <PopoverClose aria-label={copy('close')} className="-me-2 flex h-9 w-9 items-center justify-center rounded-md text-muted-foreground hover:text-foreground focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"><X className="h-4 w-4" aria-hidden="true" /></PopoverClose>
    </div>
    {rows.length > 0 && <ul className="mb-1.5 border-b border-border pb-1.5">{rows}
      {!every && fitting.length > FEW && <li><button type="button" onClick={() => setEvery(true)} className={cn(row, 'text-sm text-primary')}>{copy('moreWork', fitting.length - FEW)}</button></li>}
    </ul>}
    {addable.loading && <div className="flex justify-center p-3"><Spinner className="h-5 w-5" /></div>}
    <ErrorCallout error={addable.error} />
    <ul>{ways.map(w => <li key={w.label}><button type="button" onClick={() => { onClose(); w.run(); }} className={row}><w.icon className="h-5 w-5 shrink-0 text-muted-foreground" aria-hidden="true" /><span className="text-sm">{w.label}</span></button></li>)}
      {others.length > 0 && <li><button type="button" aria-expanded={all} onClick={() => setAll(v => !v)} className={row}><Layers className="h-5 w-5 shrink-0 text-muted-foreground" aria-hidden="true" /><span className="flex-1 text-sm">{copy('otherModule')}</span><ChevronDown className={cn('h-4 w-4 text-muted-foreground', all && 'rotate-180')} aria-hidden="true" /></button></li>}
    </ul>
    {all && <ul>{others}</ul>}
  </PopoverContent>;
}
