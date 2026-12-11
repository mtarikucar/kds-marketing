import { useState, type FormEvent } from 'react';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { Check, ExternalLink, Send, SkipForward, Workflow } from 'lucide-react';
import { Link } from 'react-router-dom';
import { ackFlowRecords, emitFlowRecord, getFlowRecords, setFlowRunner, type FlowRecord, type RecordsView } from '@/api/flow';
import { listCapabilities } from '@/api/capabilities';
import { installModule, type WorkspaceModule } from '@/api/modules';
import { useSession } from '@/auth/useSession';
import { ErrorCallout } from '@/components/ErrorCallout';
import { QueryState } from '@/components/QueryState';
import { Badge, Button, Callout, Checkbox, Input, Textarea, cn, toast } from '@/components/ui';
import { flowKey, useFlowGraph, useKindWords } from '@/lib/flow';
import { modulesKey, useModules } from '@/lib/modules';
import { can, currentMembership } from '@/lib/roles';
import { FormField } from '@/pages/modules/FormField';
import { KindPicker } from './KindPicker';
import { useFlowCopy } from './copy';

const recordsKey = (workspaceId: string | null | undefined, moduleId: string, view: RecordsView) => ['flow-records', workspaceId, moduleId, view] as const;
const selectClass = 'h-10 w-full rounded-md border border-input bg-background px-3 text-sm focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring';

function RecordLink({ link, label }: { link: string; label: string }) {
  if (link.startsWith('/')) return <Button asChild variant="ghost" size="sm"><Link to={link}>{label}<ExternalLink className="h-3.5 w-3.5" aria-hidden="true" /></Link></Button>;
  return <Button asChild variant="ghost" size="sm"><a href={link} target="_blank" rel="noreferrer noopener">{label}<ExternalLink className="h-3.5 w-3.5" aria-hidden="true" /></a></Button>;
}

function RecordRow({ record, view, moduleId, canWork, nameOf }: { record: FlowRecord; view: RecordsView; moduleId: string; canWork: boolean; nameOf: (id: string) => string }) {
  const copy = useFlowCopy();
  const words = useKindWords();
  const workspaceId = useSession().data?.current_workspace;
  const client = useQueryClient();
  const ack = useMutation({
    mutationFn: (outcome: 'used' | 'skipped') => ackFlowRecords(moduleId, [record.id], outcome),
    onSuccess: async () => {
      toast.success(copy('marked'));
      await Promise.all([
        client.invalidateQueries({ queryKey: ['flow-records', workspaceId, moduleId] }),
        client.invalidateQueries({ queryKey: flowKey(workspaceId) }),
      ]);
    },
  });
  const when = new Date(record.created_at).toLocaleString(words.tr ? 'tr-TR' : 'en-GB', { dateStyle: 'medium', timeStyle: 'short' });
  return <li className="flex min-w-0 flex-col gap-2 py-4">
    <div className="flex flex-wrap items-center gap-2 text-xs text-muted-foreground">
      <Badge tone="primary" size="sm">{words.name(record.kind)}</Badge>
      {view !== 'produced' && <span>{copy('from', nameOf(record.producer))}</span>}
      <time dateTime={record.created_at}>{when}</time>
      {record.receipt && <Badge tone={record.receipt.outcome === 'used' ? 'success' : 'neutral'} size="sm">{record.receipt.outcome === 'used' ? copy('used') : copy('skipped')}</Badge>}
    </div>
    <p className="break-words text-sm font-medium [overflow-wrap:anywhere]">{record.title}</p>
    {record.summary && <p className="whitespace-pre-wrap break-words text-sm leading-6 text-muted-foreground [overflow-wrap:anywhere]">{record.summary}</p>}
    <div className="flex flex-wrap items-center gap-2">
      {record.link && <RecordLink link={record.link} label={copy('open')} />}
      {view === 'inbox' && canWork && <>
        <Button size="sm" variant="outline" loading={ack.isPending && ack.variables === 'used'} disabled={ack.isPending} onClick={() => ack.mutate('used')}><Check className="h-4 w-4" aria-hidden="true" />{copy('use')}</Button>
        <Button size="sm" variant="ghost" loading={ack.isPending && ack.variables === 'skipped'} disabled={ack.isPending} onClick={() => ack.mutate('skipped')}><SkipForward className="h-4 w-4" aria-hidden="true" />{copy('skip')}</Button>
      </>}
    </div>
    <ErrorCallout error={ack.error} />
  </li>;
}

function EmitForm({ module, onSent }: { module: WorkspaceModule; onSent: () => void }) {
  const copy = useFlowCopy();
  const words = useKindWords();
  const workspaceId = useSession().data?.current_workspace;
  const client = useQueryClient();
  const kinds = module.blueprint.produces ?? [];
  const [kind, setKind] = useState(kinds[0] ?? '');
  const [title, setTitle] = useState('');
  const [summary, setSummary] = useState('');
  const [link, setLink] = useState('');
  const emit = useMutation({
    mutationFn: () => emitFlowRecord({ module_id: module.blueprint.id, kind, title: title.trim(), summary: summary.trim(), link: link.trim() || null, request_key: crypto.randomUUID() }),
    onSuccess: async result => {
      toast.success(copy('sent', result.consumers.length));
      setTitle(''); setSummary(''); setLink('');
      await Promise.all([
        client.invalidateQueries({ queryKey: ['flow-records', workspaceId] }),
        client.invalidateQueries({ queryKey: flowKey(workspaceId) }),
      ]);
      onSent();
    },
  });
  const submit = (event: FormEvent) => { event.preventDefault(); if (kind && title.trim()) emit.mutate(); };
  return <form onSubmit={submit} className="flex min-w-0 flex-col gap-4 rounded-lg border border-border p-4">
    <div><h3 className="text-sm font-medium">{copy('emit')}</h3><p className="text-xs text-muted-foreground">{copy('emitBody')}</p></div>
    <FormField label={copy('kind')} htmlFor="flow-emit-kind"><select id="flow-emit-kind" className={selectClass} value={kind} onChange={event => setKind(event.target.value)}>{kinds.map(k => <option key={k} value={k}>{words.name(k)}</option>)}</select></FormField>
    <FormField label={copy('recordTitle')} htmlFor="flow-emit-title"><Input id="flow-emit-title" value={title} onChange={event => setTitle(event.target.value)} required maxLength={200} autoComplete="off" /></FormField>
    <FormField label={copy('summary')} htmlFor="flow-emit-summary"><Textarea id="flow-emit-summary" value={summary} onChange={event => setSummary(event.target.value)} maxLength={4000} rows={3} /></FormField>
    <FormField label={copy('link')} htmlFor="flow-emit-link" hint={copy('linkHint')}><Input id="flow-emit-link" value={link} onChange={event => setLink(event.target.value)} maxLength={2000} autoComplete="off" placeholder="/content" /></FormField>
    <ErrorCallout error={emit.error} />
    <Button type="submit" size="sm" className="self-start" loading={emit.isPending} disabled={!title.trim()}><Send className="h-4 w-4" aria-hidden="true" />{copy('send')}</Button>
  </form>;
}

/** A module's records: what waits for it, what it handled, what it produced; its own module may send one. */
export function ModuleRecords({ module }: { module: WorkspaceModule }) {
  const copy = useFlowCopy();
  const session = useSession();
  const workspaceId = session.data?.current_workspace;
  const canWork = currentMembership(session.data)?.workspace_status === 'active' && can(session.data, 'flow.work');
  const consumes = module.blueprint.consumes ?? [];
  const produces = module.blueprint.produces ?? [];
  const views: RecordsView[] = [...(consumes.length ? ['inbox', 'received'] as const : []), ...(produces.length ? ['produced'] as const : [])];
  const [view, setView] = useState<RecordsView>(views[0] ?? 'inbox');
  const registry = useModules();
  const nameOf = (id: string) => registry.data?.catalog.find(b => b.id === id)?.name ?? id;
  const id = module.blueprint.id;
  const records = useQuery({ queryKey: recordsKey(workspaceId, id, view), queryFn: () => getFlowRecords(id, view), enabled: !!workspaceId && views.length > 0, refetchInterval: 30_000 });
  const empty = view === 'inbox' ? copy('emptyInbox') : view === 'received' ? copy('emptyReceived') : copy('emptyProduced');
  const label = (v: RecordsView) => v === 'inbox' ? copy('inbox') : v === 'received' ? copy('received') : copy('producedTab');
  return <div className="grid min-w-0 gap-8 lg:grid-cols-[minmax(0,1fr)_320px]">
    <section className="flex min-w-0 flex-col gap-4">
      <div className="flex flex-wrap items-center justify-between gap-2"><p className="text-sm text-muted-foreground">{copy('tabBody')}</p><Button asChild variant="ghost" size="sm"><Link to="/flow"><Workflow className="h-4 w-4" aria-hidden="true" />{copy('viewOnMap')}</Link></Button></div>
      {!consumes.length && <Callout tone="info">{copy('noConsumes')}</Callout>}
      {views.length > 0 && <>
        <div role="group" aria-label={copy('tab')} className="flex gap-4 border-b border-border">{views.map(v => <button type="button" key={v} aria-pressed={view === v} onClick={() => setView(v)} className={cn('min-h-10 border-b-2 px-1 text-sm focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring', view === v ? 'border-primary font-medium' : 'border-transparent text-muted-foreground')}>{label(v)}</button>)}</div>
        <QueryState query={records}>{records.data && (records.data.records.length
          ? <ul className="divide-y divide-border">{records.data.records.map(r => <RecordRow key={r.id} record={r} view={view} moduleId={id} canWork={canWork} nameOf={nameOf} />)}</ul>
          : <p className="py-6 text-sm text-muted-foreground">{empty}</p>)}</QueryState>
      </>}
    </section>
    <aside className="flex min-w-0 flex-col gap-4">
      {!produces.length ? <Callout tone="info">{copy('noProduces')}</Callout>
        : canWork ? <EmitForm module={module} onSent={() => setView('produced')} />
        : <Callout tone="info">{copy('noPermission')}</Callout>}
      {consumes.length > 0 && <ModuleRunner module={module} />}
    </aside>
  </div>;
}

/** Where a module sits in the graph; the workspace's own module can change it in place. */
export function ModulePlace({ module }: { module: WorkspaceModule }) {
  const copy = useFlowCopy();
  const words = useKindWords();
  const session = useSession();
  const workspaceId = session.data?.current_workspace;
  const canManage = currentMembership(session.data)?.workspace_status === 'active' && can(session.data, 'capabilities.manage');
  const editable = !module.blueprint.builtin && canManage;
  const [consumes, setConsumes] = useState<string[]>(module.blueprint.consumes ?? []);
  const [produces, setProduces] = useState<string[]>(module.blueprint.produces ?? []);
  const [editing, setEditing] = useState(false);
  const client = useQueryClient();
  const save = useMutation({
    mutationFn: () => {
      return installModule(module.blueprint.id, { ...module.blueprint, consumes, produces });
    },
    onSuccess: async () => {
      setEditing(false);
      await Promise.all([client.invalidateQueries({ queryKey: modulesKey(workspaceId) }), client.invalidateQueries({ queryKey: flowKey(workspaceId) })]);
    },
  });
  const list = (kinds: string[] | undefined) => kinds?.length ? kinds.map(words.name).join(', ') : copy('none');
  return <section className="flex flex-col gap-2">
    <div className="flex items-center justify-between gap-2"><h2 className="text-sm font-medium">{copy('declares')}</h2>{editable && !editing && <Button variant="ghost" size="sm" onClick={() => setEditing(true)}>{copy('edit')}</Button>}</div>
    {editing ? <div className="flex flex-col gap-3">
      <KindPicker label={copy('consumesHint')} value={consumes} onChange={setConsumes} disabled={save.isPending} />
      <KindPicker label={copy('producesHint')} value={produces} onChange={setProduces} disabled={save.isPending} />
      <ErrorCallout error={save.error} />
      <div className="flex gap-2"><Button size="sm" loading={save.isPending} onClick={() => save.mutate()}>{copy('save')}</Button><Button size="sm" variant="ghost" disabled={save.isPending} onClick={() => { setEditing(false); setConsumes(module.blueprint.consumes ?? []); setProduces(module.blueprint.produces ?? []); }}>{copy('cancel')}</Button></div>
    </div> : <dl className="space-y-2 text-sm">
      <div><dt className="text-xs text-muted-foreground">{copy('consumesKinds')}</dt><dd>{list(module.blueprint.consumes)}</dd></div>
      <div><dt className="text-xs text-muted-foreground">{copy('producesKinds')}</dt><dd>{list(module.blueprint.produces)}</dd></div>
    </dl>}
  </section>;
}

/** The connected MCP tool Jeeta calls with this module's waiting records; a person sets it. */
export function ModuleRunner({ module }: { module: WorkspaceModule }) {
  const copy = useFlowCopy();
  const words = useKindWords();
  const session = useSession();
  const workspaceId = session.data?.current_workspace;
  const canManage = currentMembership(session.data)?.workspace_status === 'active' && can(session.data, 'capabilities.manage');
  const id = module.blueprint.id;
  const graph = useFlowGraph();
  const tools = useQuery({ queryKey: ['capabilities', workspaceId, 'tool_mcp'], queryFn: () => listCapabilities({ kind: 'tool_mcp' }), enabled: !!workspaceId && canManage });
  const current = graph.data?.runners?.find(r => r.runner.module_id === id);
  const live = (tools.data ?? []).filter(c => c.capability.status !== 'retired');
  const [capability, setCapability] = useState(current?.capability_id ?? '');
  const [tool, setTool] = useState(current?.runner.tool ?? '');
  const [produces, setProduces] = useState(current?.runner.produces ?? '');
  const [enabled, setEnabled] = useState(current?.runner.enabled ?? true);
  const [args, setArgs] = useState(current ? JSON.stringify(current.runner.arguments, null, 2) : '');
  const [argsBad, setArgsBad] = useState(false);
  const [editing, setEditing] = useState(false);
  const client = useQueryClient();
  const save = useMutation({
    mutationFn: (parsed: Record<string, unknown> | undefined) => setFlowRunner({ capability_id: capability || live[0]?.capability.id || '', module_id: id, enabled, tool: tool.trim(), arguments: parsed, produces: produces || null }),
    onSuccess: async () => { toast.success(copy('runnerSaved')); setEditing(false); await client.invalidateQueries({ queryKey: flowKey(workspaceId) }); },
  });
  if (!canManage) return null;
  const submit = (event: FormEvent) => {
    event.preventDefault();
    let parsed: Record<string, unknown> | undefined;
    if (args.trim()) {
      try { const v: unknown = JSON.parse(args); if (!v || typeof v !== 'object' || Array.isArray(v)) throw new Error('not an object'); parsed = v as Record<string, unknown>; }
      catch { setArgsBad(true); return; }
    }
    setArgsBad(false);
    save.mutate(parsed);
  };
  const outputs = module.blueprint.produces ?? [];
  return <section className="flex min-w-0 flex-col gap-3 rounded-lg border border-border p-4">
    <div className="flex items-center justify-between gap-2"><h3 className="text-sm font-medium">{copy('runner')}</h3>{current && !editing && <Button variant="ghost" size="sm" onClick={() => setEditing(true)}>{copy('edit')}</Button>}</div>
    <p className="text-xs text-muted-foreground">{copy('runnerBody')}</p>
    {current && !editing ? <p className="text-sm">{current.runner.enabled ? copy('runnerActive', current.runner.tool, current.name) : copy('runnerOff', current.runner.tool)}</p>
      : <QueryState query={tools}>{tools.data && (live.length === 0 ? <Callout tone="info">{copy('runnerNoTool')}</Callout>
        : <form onSubmit={submit} className="flex flex-col gap-3">
          <FormField label={copy('runnerTool')} htmlFor="flow-runner-cap"><select id="flow-runner-cap" className={selectClass} value={capability || live[0]?.capability.id} onChange={event => setCapability(event.target.value)}>{live.map(c => <option key={c.capability.id} value={c.capability.id}>{c.capability.name}</option>)}</select></FormField>
          <FormField label={copy('runnerToolName')} htmlFor="flow-runner-tool"><Input id="flow-runner-tool" value={tool} onChange={event => setTool(event.target.value)} required maxLength={128} autoComplete="off" /></FormField>
          <FormField label={copy('runnerProduces')} htmlFor="flow-runner-produces"><select id="flow-runner-produces" className={selectClass} value={produces} onChange={event => setProduces(event.target.value)}><option value="">{copy('runnerNothing')}</option>{outputs.map(k => <option key={k} value={k}>{words.name(k)}</option>)}</select></FormField>
          <FormField label={copy('runnerArgs')} htmlFor="flow-runner-args" hint={copy('runnerArgsHint')}><Textarea id="flow-runner-args" value={args} onChange={event => setArgs(event.target.value)} rows={4} className="font-mono text-xs" /></FormField>
          {argsBad && <Callout tone="danger">{copy('runnerArgsBad')}</Callout>}
          <label className="flex items-center gap-2 text-sm"><Checkbox checked={enabled} onCheckedChange={v => setEnabled(v === true)} />{copy('runnerOn')}</label>
          <ErrorCallout error={save.error} />
          <div className="flex gap-2"><Button type="submit" size="sm" loading={save.isPending} disabled={!tool.trim()}>{copy('save')}</Button>{current && <Button type="button" size="sm" variant="ghost" onClick={() => setEditing(false)}>{copy('cancel')}</Button>}</div>
        </form>)}</QueryState>}
  </section>;
}
