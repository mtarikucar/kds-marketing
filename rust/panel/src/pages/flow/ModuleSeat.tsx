import { useQuery } from '@tanstack/react-query';
import { ArrowRight, Armchair, Bot, Plug } from 'lucide-react';
import { Link } from 'react-router-dom';
import { getModuleSeat } from '@/api/flow';
import { useMcpUrl } from '@/auth/useMcpUrl';
import { useSession } from '@/auth/useSession';
import { CopyField } from '@/components/CopyField';
import { QueryState } from '@/components/QueryState';
import { Disclosure } from '@/components/ui';
import { isOutside, portNode, useFlowGraph, useKindWords } from '@/lib/flow';
import { useModules } from '@/lib/modules';
import { AddPort } from './AddPort';
import { useFlowCopy } from './copy';
import { SCREEN_REFRESH_MS } from '@/lib/refresh';

/**
 * A module's seat on its own screen: who sits there, what it is fed, what it gives, through what
 * and with which tools: exactly what the agent or tool in the seat reads. No prose: each part a row.
 */
export function ModuleSeat({ moduleId }: { moduleId: string }) {
  const copy = useFlowCopy();
  const words = useKindWords();
  const workspaceId = useSession().data?.current_workspace;
  const mcp = useMcpUrl();
  const registry = useModules();
  const graph = useFlowGraph().data;
  const nameOf = (id: string) => registry.data?.catalog.find(b => b.id === id)?.name ?? portNode(graph, id)?.name ?? (isOutside(id) ? copy('goneOutside') : id);
  const seat = useQuery({ queryKey: ['module-seat', workspaceId, moduleId], queryFn: () => getModuleSeat(moduleId), enabled: !!workspaceId, refetchInterval: SCREEN_REFRESH_MS });
  const chip = 'inline-flex items-center gap-1 rounded-full border border-border px-2.5 py-0.5 text-sm';
  return <section aria-label={copy('seatLabel')} className="flex flex-col gap-3">
    <QueryState query={seat}>{seat.data && <>
      <div className="flex flex-wrap items-center gap-2">
        <Armchair className="h-4 w-4 text-primary" aria-label={copy('seatLabel')} />
        {seat.data.holders.length
          ? seat.data.holders.map(h => <span key={h.id} className={`${chip} border-primary bg-primary/5`}>{h.kind === 'agent' ? <Bot className="h-3.5 w-3.5" aria-hidden="true" /> : <Plug className="h-3.5 w-3.5" aria-hidden="true" />}{h.name}</span>)
          : <Link to="/" className="text-sm text-muted-foreground underline-offset-2 hover:underline">{copy('anyAgent')}</Link>}
        {seat.data.work.length > 0 && <span className="ms-auto rounded-full bg-surface-muted px-2 py-0.5 text-xs font-medium">{copy('workN', seat.data.work.length)}</span>}
      </div>
      <ul aria-label={copy('consumesKinds')} className="flex flex-wrap gap-2">{seat.data.inputs.map(i => <li key={i.kind} className={chip} title={i.from.map(nameOf).join(', ')}>
        <ArrowRight className="h-3.5 w-3.5 text-muted-foreground" aria-hidden="true" />{words.name(i.kind)}{i.waiting > 0 && <span className="font-semibold tabular-nums">{i.waiting}</span>}
      </li>)}<li className="inline-flex items-center"><AddPort moduleId={moduleId} side="input" className="h-7 w-7" /></li></ul>
      <ul aria-label={copy('producesKinds')} className="flex flex-wrap gap-2">{seat.data.outputs.map(o => <li key={o.kind} className={chip} title={o.to.map(nameOf).join(', ')}>
        {words.name(o.kind)}<ArrowRight className="h-3.5 w-3.5 text-muted-foreground" aria-hidden="true" />
      </li>)}<li className="inline-flex items-center"><AddPort moduleId={moduleId} side="output" className="h-7 w-7" /></li></ul>
      {seat.data.sources.length > 0 && <ul aria-label={copy('connectedSources')} className="flex flex-wrap gap-2">{seat.data.sources.map(s => <li key={s.capability_id} className={chip}><Plug className="h-3.5 w-3.5 text-muted-foreground" aria-hidden="true" />{s.name}</li>)}</ul>}
      {seat.data.tools.length > 0 && <Disclosure title={copy('toolsN', seat.data.tools.length)}>
        <ul className="flex flex-wrap gap-1.5">{seat.data.tools.map(t => <li key={t}><code className="rounded bg-surface-muted px-1.5 py-0.5 text-xs">{t}</code></li>)}</ul>
      </Disclosure>}
      <CopyField label={copy('moduleAddress')} value={`${mcp}/m/${moduleId}`} />
    </>}</QueryState>
  </section>;
}
