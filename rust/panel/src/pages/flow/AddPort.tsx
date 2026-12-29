import { useState } from 'react';
import { useMutation, useQueryClient } from '@tanstack/react-query';
import { ArrowRight, Plus, X } from 'lucide-react';
import { saveFlowTopic, setFlowPort, type FormatField } from '@/api/flow';
import { can } from '@/lib/roles';
import { useSession } from '@/auth/useSession';
import { ErrorCallout } from '@/components/ErrorCallout';
import { Button, Checkbox, cn, Dialog, DialogContent, DialogTitle, Input, Label } from '@/components/ui';
import { fieldLabel, flowKey, kindKeyOf, portNode, useFlowGraph, useKindWords } from '@/lib/flow';
import { FormatEditor } from './FormatEditor';
import { useFlowCopy } from './copy';

const OWN = '';

/**
 * Adds an input or output to a module, and takes off what was added: a topic to listen to or to
 * write to, one there is or a new one. Whoever writes to it meets whoever listens by themselves.
 */
export function AddPort({ moduleId, side, className }: { moduleId: string; side: 'input' | 'output'; className?: string }) {
  const copy = useFlowCopy();
  const session = useSession();
  const node = portNode(useFlowGraph().data, moduleId);
  const [open, setOpen] = useState(false);
  if (!node?.installed || !can(session.data, 'capabilities.manage')) return null;
  const label = copy(side === 'input' ? 'addInput' : 'addOutput');
  return <>
    <button type="button" aria-label={label} title={label} onClick={() => setOpen(true)}
      className={cn('inline-flex h-5 w-5 shrink-0 items-center justify-center rounded-full border border-dashed border-border-strong text-muted-foreground hover:border-primary hover:text-primary focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring', className)}>
      <Plus className="h-3 w-3" aria-hidden="true" />
    </button>
    <Dialog open={open} onOpenChange={setOpen}>
      {open && <DialogContent aria-describedby={undefined}><PortForm moduleId={moduleId} side={side} onDone={() => setOpen(false)} /></DialogContent>}
    </Dialog>
  </>;
}

function PortForm({ moduleId, side, onDone }: { moduleId: string; side: 'input' | 'output'; onDone: () => void }) {
  const copy = useFlowCopy();
  const words = useKindWords();
  const workspaceId = useSession().data?.current_workspace;
  const client = useQueryClient();
  const graph = useFlowGraph().data;
  const [topic, setTopic] = useState<string | null>(null);
  const [typed, setTyped] = useState('');
  const [type, setType] = useState(OWN);
  const [fields, setFields] = useState<FormatField[]>([]);
  const [waiting, setWaiting] = useState(false);
  const node = portNode(graph, moduleId);
  const has = (side === 'input' ? node?.consumes : node?.produces) ?? [];
  const added = (side === 'input' ? node?.added_inputs : node?.added_outputs) ?? [];
  const kinds = graph?.kinds ?? [];
  const typeOf = (key: string) => kinds.find(k => k.key === key)?.type ?? key;
  // The types the module works by itself come first: it takes or writes them with nobody in its place.
  const works = side === 'input' ? node?.works ?? [] : [...new Set((node?.builtin ? has : []).map(typeOf))];
  const itself = (key: string) => works.includes(typeOf(key));
  const open = kinds.filter(k => !has.includes(k.key)).sort((a, b) => Number(itself(b.key)) - Number(itself(a.key)));
  const fresh = kindKeyOf(typed);
  const clash = !topic && !!fresh && kinds.some(k => k.key === fresh);
  const key = topic ?? fresh;
  const shown = topic ? kinds.find(k => k.key === topic) : type !== OWN ? kinds.find(k => k.key === type) : undefined;
  const others = topic ? [
    ...(graph?.nodes ?? []).filter(n => n.installed),
    ...(graph?.outside ?? []).map(o => ({ id: o.id, name: o.name, produces: o.outputs, consumes: o.inputs.map(i => i.kind) })),
  ].filter(n => n.id !== moduleId && (side === 'input' ? n.produces : n.consumes).includes(topic)).map(n => n.name) : [];
  const after = (g: NonNullable<typeof graph>) => {
    client.setQueryData(flowKey(workspaceId), g);
    void client.invalidateQueries({ queryKey: ['module-seat', workspaceId] });
  };
  const add = useMutation({
    mutationFn: async () => {
      if (!topic) await saveFlowTopic({ topic: fresh!, label: typed.trim(), ...(type === OWN ? { fields: fields.filter(f => f.name) } : { type }) });
      return setFlowPort({ module_id: moduleId, topic: key!, side, connected: true, ...(side === 'input' ? { waiting } : {}) });
    },
    onSuccess: g => { after(g); onDone(); },
  });
  const take = useMutation({ mutationFn: (t: string) => setFlowPort({ module_id: moduleId, topic: t, side, connected: false }), onSuccess: after });
  const busy = add.isPending || take.isPending;
  return <form className="flex min-w-0 flex-col gap-4" onSubmit={e => { e.preventDefault(); if (key && !clash) add.mutate(); }}>
    <DialogTitle>{copy(side === 'input' ? 'addInputTo' : 'addOutputTo', node?.name ?? '')}</DialogTitle>
    {added.length > 0 && <ul aria-label={copy('addedPorts')} className="flex flex-wrap gap-2">{added.map(k => <li key={k} className="inline-flex min-h-9 items-center gap-1 rounded-full border border-primary bg-primary/5 ps-3 pe-1 text-sm">
      {words.name(k)}
      <button type="button" aria-label={copy('takeOff', words.name(k))} title={copy('takeOff', words.name(k))} disabled={busy} onClick={() => take.mutate(k)} className="rounded-full p-1.5 text-muted-foreground hover:text-danger"><X className="h-3.5 w-3.5" aria-hidden="true" /></button>
    </li>)}</ul>}
    <div role="radiogroup" aria-label={copy('topics')} className="flex flex-wrap gap-2">{open.map(k => <button key={k.key} type="button" role="radio" aria-checked={topic === k.key} title={words.hint(k.key) || undefined}
      onClick={() => { setTopic(topic === k.key ? null : k.key); setTyped(''); }}
      className={cn('min-h-9 rounded-full border px-3 text-sm transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring',
        topic === k.key ? 'border-primary bg-primary/10 font-medium text-primary' : 'border-border text-muted-foreground hover:text-foreground')}>{words.name(k.key)}</button>)}</div>
    <div className="flex flex-wrap items-center gap-2">
      <Input aria-label={copy('newTopic')} placeholder={copy('newTopic')} value={typed} maxLength={40} className="h-9 min-w-40 flex-1" onChange={e => { setTyped(e.target.value); setTopic(null); }} />
      {fresh && !topic && <select aria-label={copy('topicType')} value={type} onChange={e => setType(e.target.value)} className="h-9 rounded-md border border-border bg-background px-2 text-sm">
        <option value={OWN}>{copy('ownFields')}</option>
        {kinds.filter(k => typeOf(k.key) === k.key).map(k => <option key={k.key} value={k.key}>{copy('sameAs', words.name(k.key))}</option>)}
      </select>}
    </div>
    {clash && <p role="alert" className="text-sm text-danger">{copy('topicThere')}</p>}
    {fresh && !topic && type === OWN && !clash && <FormatEditor kind={typed.trim()} value={fields} onChange={setFields} disabled={busy} />}
    {(shown || others.length > 0) && <div className="flex flex-col gap-2 rounded-lg bg-surface-muted p-3 text-sm">
      {others.length > 0 && <p className="flex flex-wrap items-center gap-1.5 font-medium">{side === 'input' ? <>{others.join(', ')}<ArrowRight className="h-3.5 w-3.5" aria-hidden="true" />{node?.name}</> : <>{node?.name}<ArrowRight className="h-3.5 w-3.5" aria-hidden="true" />{others.join(', ')}</>}</p>}
      {!!shown?.fields?.length && <p className="text-muted-foreground">{shown.fields.map(f => `${fieldLabel(f.name, words.tr)}${f.required ? '*' : ''}`).join(', ')}</p>}
      {node?.builtin && <p className="text-muted-foreground">{copy(works.includes(typeOf(shown?.key ?? '')) ? 'workedItself' : 'workedBySeat')}</p>}
    </div>}
    {side === 'input' && topic && <div className="flex items-center gap-2"><Checkbox id="port-waiting" checked={waiting} onCheckedChange={v => setWaiting(v === true)} /><Label htmlFor="port-waiting">{copy('waitingToo')}</Label></div>}
    <ErrorCallout error={add.error ?? take.error} />
    <Button type="submit" loading={add.isPending} disabled={!key || clash || (!topic && type === OWN && !fields.some(f => f.name))}>{copy('install')}</Button>
  </form>;
}
