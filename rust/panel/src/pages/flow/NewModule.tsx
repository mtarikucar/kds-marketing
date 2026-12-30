import { useState, type FormEvent } from 'react';
import { useMutation, useQueryClient } from '@tanstack/react-query';
import { installModule } from '@/api/modules';
import { useSession } from '@/auth/useSession';
import { ErrorCallout } from '@/components/ErrorCallout';
import { Button, Input, Textarea } from '@/components/ui';
import { FLOW_KINDS, flowKey, kindKeyOf, useFlowGraph } from '@/lib/flow';
import type { FormatField } from '@/api/flow';
import { FormatEditor } from './FormatEditor';
import { modulesKey } from '@/lib/modules';
import { FormField } from '@/pages/modules/FormField';
import { KindPicker } from './KindPicker';
import { useFlowCopy } from './copy';

/** A new module's id from its name: the name's letters, then a short random tail so two never meet. */
export function moduleIdOf(name: string, tail = Math.random().toString(36).slice(2, 6)): string {
  const base = (kindKeyOf(name) ?? 'module').replace(/_/g, '-').slice(0, 40);
  return `${base}-${tail.replace(/[^a-z0-9]/g, '') || 'x'}`;
}

/**
 * A person's own module, made on the map: a name, its job (one step a line, what whoever sits in
 * it reads), what it takes in and what it puts out. Any agent, tool or source may then sit in it.
 */
export function NewModule({ onCreated, gives }: { onCreated: (id: string) => void; /** What it puts out, when that is known already. */ gives?: string }) {
  const copy = useFlowCopy();
  const workspaceId = useSession().data?.current_workspace;
  const client = useQueryClient();
  const [name, setName] = useState('');
  const [job, setJob] = useState('');
  const [consumes, setConsumes] = useState<string[]>([]);
  const [produces, setProduces] = useState<string[]>(gives ? [gives] : []);
  const [formats, setFormats] = useState<Record<string, FormatField[]>>({});
  const graph = useFlowGraph();
  // A kind it brings that has no format yet gets one here: Jeeta's and the formatted ones have theirs.
  const formatted = new Set([...FLOW_KINDS, ...(graph.data?.kinds ?? []).filter(k => k.fields?.length).map(k => k.key)]);
  const brought = [...new Set([...produces, ...consumes])].filter(k => !formatted.has(k));
  const create = useMutation({
    mutationFn: () => {
      const steps = job.split('\n').map(s => s.trim()).filter(Boolean).slice(0, 50);
      const id = moduleIdOf(name);
      return installModule(id, {
        id, name: name.trim(), description: steps[0] ?? '', version: '1', requirements: [],
        workflow: steps, builtin: false, consumes, produces,
        formats: brought.map(kind => ({ kind, fields: (formats[kind] ?? []).filter(f => f.name) })).filter(f => f.fields.length),
      }).then(() => id);
    },
    onSuccess: async id => {
      await Promise.all([client.invalidateQueries({ queryKey: modulesKey(workspaceId) }), client.invalidateQueries({ queryKey: flowKey(workspaceId) })]);
      onCreated(id);
    },
  });
  const submit = (event: FormEvent) => { event.preventDefault(); if (name.trim()) create.mutate(); };
  return <form onSubmit={submit} className="flex flex-col gap-3" aria-label={copy('createModule')}>
    <FormField label={copy('moduleName')} htmlFor="new-module-name"><Input id="new-module-name" value={name} onChange={e => setName(e.target.value)} required maxLength={120} autoComplete="off" /></FormField>
    <FormField label={copy('moduleJob')} htmlFor="new-module-job" hint={copy('moduleJobHint')}><Textarea id="new-module-job" value={job} onChange={e => setJob(e.target.value)} rows={3} maxLength={4000} /></FormField>
    <KindPicker label={copy('consumesHint')} value={consumes} onChange={setConsumes} disabled={create.isPending} />
    <KindPicker label={copy('producesHint')} value={produces} onChange={setProduces} disabled={create.isPending} />
    {brought.map(kind => <FormatEditor key={kind} kind={kind} value={formats[kind] ?? []} onChange={fields => setFormats(f => ({ ...f, [kind]: fields }))} disabled={create.isPending} />)}
    <ErrorCallout error={create.error} />
    <Button type="submit" size="sm" loading={create.isPending} disabled={!name.trim()}>{copy('create')}</Button>
  </form>;
}
