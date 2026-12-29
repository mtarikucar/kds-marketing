import { useRef, useState, type FormEvent } from 'react';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { ArrowRight, MessageCircleQuestion, Plus, Trash2, X } from 'lucide-react';
import { ApiError } from '@/api/client';
import { askService, cancelFlowJob, getFlowJobs, saveService, setServiceProvider, type FlowJob, type FlowService, type FormatField, type JobState } from '@/api/flow';
import { useSession } from '@/auth/useSession';
import { ErrorCallout } from '@/components/ErrorCallout';
import { QueryState } from '@/components/QueryState';
import { Badge, Button, Checkbox, Input, Label, Progress } from '@/components/ui';
import { fieldLabel, flowKey, kindKeyOf, portNode, useFlowGraph, useKindWords } from '@/lib/flow';
import { can, currentMembership } from '@/lib/roles';
import { Field, valueOf } from './RecordForm';
import { useFlowCopy } from './copy';

const OPEN: JobState[] = ['asked', 'accepted', 'cancelling'];
const TONE: Record<JobState, 'primary' | 'warning' | 'success' | 'danger' | 'neutral'> = {
  asked: 'neutral', accepted: 'primary', cancelling: 'warning', done: 'success', refused: 'danger', failed: 'danger', cancelled: 'neutral', timed_out: 'danger',
};
const selectClass = 'h-9 w-full min-w-0 rounded-md border border-border bg-background px-2 text-sm focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring';
const jobsKey = (workspaceId: string | null | undefined) => ['flow-jobs', workspaceId] as const;

/** Who an end of a call is, in words: a module, an agent, a tool, or a person. */
function useEndName() {
  const copy = useFlowCopy();
  const graph = useFlowGraph().data;
  return (id: string | null | undefined) => (!id ? copy('nobody') : id.startsWith('user-') ? copy('aPerson') : portNode(graph, id)?.name ?? copy('goneOutside'));
}

/** The jobs going on and just ended, whatever does them, and the services with who answers each. */
export function Jobs() {
  const copy = useFlowCopy();
  const session = useSession();
  const workspaceId = session.data?.current_workspace;
  const active = currentMembership(session.data)?.workspace_status === 'active';
  const manage = active && can(session.data, 'capabilities.manage');
  const client = useQueryClient();
  const services = useFlowGraph().data?.services ?? [];
  // Read apart, so that many ended jobs never push one still going on out of the page.
  const jobs = useQuery({ queryKey: [...jobsKey(workspaceId), 'open'], queryFn: () => getFlowJobs({ open: true, limit: 200 }), enabled: !!workspaceId, refetchInterval: 5_000 });
  const recent = useQuery({ queryKey: [...jobsKey(workspaceId), 'recent'], queryFn: () => getFlowJobs(), enabled: !!workspaceId, refetchInterval: 15_000 });
  const cancel = useMutation({
    mutationFn: cancelFlowJob,
    onSettled: () => Promise.all([client.invalidateQueries({ queryKey: jobsKey(workspaceId) }), client.invalidateQueries({ queryKey: flowKey(workspaceId) })]),
  });
  const [adding, setAdding] = useState(false);
  const running = (jobs.data?.jobs ?? []).filter(j => OPEN.includes(j.state));
  const ended = (recent.data?.jobs ?? []).filter(j => !OPEN.includes(j.state)).slice(0, 8);
  const row = (j: FlowJob) => <JobRow key={j.id} job={j} busy={cancel.isPending} onCancel={active ? () => cancel.mutate(j) : undefined} />;
  return <>
    <section className="flex flex-col gap-2">
      <h3 className="text-sm font-medium">{copy('running')}</h3>
      <ErrorCallout error={cancel.error} />
      <QueryState query={jobs}>{running.length ? <ul aria-label={copy('running')} className="flex flex-col gap-2">{running.map(row)}</ul> : <p className="text-sm text-muted-foreground">{copy('noJobs')}</p>}</QueryState>
    </section>
    {(services.length > 0 || manage) && <section className="flex flex-col gap-2">
      <div className="flex items-center justify-between gap-2"><h3 className="text-sm font-medium">{copy('services')}</h3>
        {manage && <button type="button" aria-label={copy('addService')} title={copy('addService')} aria-expanded={adding} onClick={() => setAdding(v => !v)}
          className="inline-flex h-7 w-7 items-center justify-center rounded-full border border-dashed border-border-strong text-muted-foreground hover:border-primary hover:text-primary focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring">{adding ? <X className="h-3.5 w-3.5" aria-hidden="true" /> : <Plus className="h-3.5 w-3.5" aria-hidden="true" />}</button>}</div>
      {adding && <NewService there={services} onDone={() => setAdding(false)} />}
      {services.length > 0 && <ul aria-label={copy('services')} className="flex flex-col gap-2">{services.map(s => <ServiceCard key={`${s.key}:${s.provider?.node ?? ''}:${s.provider?.tool ?? ''}`} service={s} manage={manage} ask={active && can(session.data, 'flow.work')} />)}</ul>}
    </section>}
    {ended.length > 0 && <section className="flex flex-col gap-2">
      <h3 className="text-sm font-medium">{copy('ended')}</h3>
      <ul aria-label={copy('ended')} className="flex flex-col gap-2">{ended.map(row)}</ul>
    </section>}
  </>;
}

/** Why a job ended, in words: the server's own reasons are codes, the rest is what whoever did it wrote. */
function noteOf(note: string, copy: ReturnType<typeof useFlowCopy>): string {
  switch (note) {
    case 'tool_unreachable': return copy('note_tool_unreachable');
    case 'tool_disconnected': return copy('note_tool_disconnected');
    case 'tool_refused': return copy('note_tool_refused');
    case 'tool_error': return copy('note_tool_error');
    case 'tool_answer_unfit': return copy('note_tool_answer_unfit');
    case 'tool_no_answer': return copy('note_tool_no_answer');
    case 'source_changed': return copy('note_source_changed');
    case 'target reached': return copy('note_target_reached');
    // A code of somebody's own: the state says it already.
    default: return /^[a-z0-9]+(_[a-z0-9]+)+$/.test(note) ? '' : note;
  }
}

function JobRow({ job, busy, onCancel }: { job: FlowJob; busy: boolean; onCancel?: () => void }) {
  const copy = useFlowCopy();
  const nameOf = useEndName();
  const { tr } = useKindWords();
  const going = OPEN.includes(job.state);
  // What it was doing when it was called off is over: the state says so.
  const note = job.state === 'cancelled' ? '' : noteOf(job.note, copy);
  // An id says nothing to a person.
  const answer = Object.entries(job.response ?? {}).filter(([k]) => !/_ids?$/.test(k)).slice(0, 6);
  return <li className="flex flex-col gap-1.5 rounded-lg border border-border p-3">
    <div className="flex items-start gap-2">
      <span className="min-w-0 flex-1 text-sm font-medium">{job.title}</span>
      <Badge tone={TONE[job.state]} size="sm">{copy(`state_${job.state}`)}</Badge>
      {job.can_cancel && onCancel && <button type="button" aria-label={copy('cancelJob', job.title)} title={copy('cancelJob', job.title)} disabled={busy} onClick={onCancel}
        className="-me-1 rounded p-0.5 text-muted-foreground hover:text-danger focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring disabled:opacity-40"><X className="h-4 w-4" aria-hidden="true" /></button>}
    </div>
    <p className="flex flex-wrap items-center gap-1 text-xs text-muted-foreground">{job.asker && <>{nameOf(job.asker)}<ArrowRight className="h-3 w-3" aria-hidden="true" /></>}{nameOf(job.provider)}</p>
    {going && job.progress !== null && <Progress value={job.progress} aria-label={job.title} />}
    {answer.length > 0 && <dl className="space-y-0.5 text-xs">{answer.map(([k, v]) => <div key={k} className="flex gap-1.5"><dt className="shrink-0 text-muted-foreground">{k === 'found' ? copy('found') : fieldLabel(k, tr)}</dt><dd className="line-clamp-2 min-w-0">{Array.isArray(v) ? v.map(x => (typeof x === 'string' ? x : JSON.stringify(x))).join(', ') : typeof v === 'object' ? JSON.stringify(v) : String(v)}</dd></div>)}</dl>}
    {note && <p className="line-clamp-2 text-xs text-muted-foreground">{note}</p>}
  </li>;
}

function ServiceCard({ service, manage, ask }: { service: FlowService; manage: boolean; ask: boolean }) {
  const copy = useFlowCopy();
  const words = useKindWords();
  const nameOf = useEndName();
  const workspaceId = useSession().data?.current_workspace;
  const client = useQueryClient();
  const graph = useFlowGraph().data;
  const now = service.provider?.node ?? '';
  const [node, setNode] = useState(now);
  const [asking, setAsking] = useState(false);
  const [tool, setTool] = useState(service.provider?.tool ?? '');
  const refresh = () => client.invalidateQueries({ queryKey: flowKey(workspaceId) });
  const provide = useMutation({
    mutationFn: (to: string) => setServiceProvider({ service: service.key, provider: to || now, connected: !!to, ...(to.startsWith('src-') ? { tool: tool.trim() } : {}) }),
    onSuccess: refresh,
    onError: () => setNode(now),
  });
  const remove = useMutation({ mutationFn: () => saveService({ service: service.key, remove: true }), onSuccess: refresh });
  const name = service.label || service.key.replace(/_/g, ' ');
  const ends = [
    { label: copy('modulesGroup'), of: (graph?.nodes ?? []).filter(n => n.installed).map(n => ({ id: n.id, name: n.name })) },
    { label: copy('agentsGroup'), of: (graph?.workers ?? []).filter(w => w.id.startsWith('agent:')).map(w => ({ id: `agent-${w.id.slice(6)}`, name: w.name })) },
    { label: copy('toolsGroup'), of: (graph?.sources ?? []).filter(s => s.kind_key === 'tool_mcp' && s.status === 'verified').map(s => ({ id: `src-${s.capability_id}`, name: s.name })) },
  ].filter(g => g.of.length > 0);
  const known = !now || ends.some(g => g.of.some(e => e.id === now));
  const pick = (to: string) => { setNode(to); if (!to.startsWith('src-') && (to || now)) provide.mutate(to); };
  const stuckOpen = remove.error instanceof ApiError && remove.error.details?.reason === 'open_calls';
  return <li className="flex flex-col gap-2 rounded-lg border border-border p-3">
    <div className="flex items-start gap-2">
      <span className="min-w-0 flex-1"><span className="block text-sm font-medium" title={service.description || undefined}>{name}</span>
        <span className="flex flex-wrap items-center gap-1 text-xs text-muted-foreground">{words.name(service.request)}<ArrowRight className="h-3 w-3" aria-hidden="true" />{words.name(service.response)}</span></span>
      {service.open > 0 && <Badge tone="primary" size="sm">{service.open}</Badge>}
      {ask && service.provider_name && <button type="button" aria-label={copy('askOf', name)} title={copy('askOf', name)} aria-expanded={asking} onClick={() => setAsking(v => !v)}
        className="rounded p-0.5 text-muted-foreground hover:text-primary focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"><MessageCircleQuestion className="h-4 w-4" aria-hidden="true" /></button>}
      {manage && <button type="button" aria-label={copy('removeService', name)} title={copy('removeService', name)} disabled={remove.isPending} onClick={() => remove.mutate()}
        className="rounded p-0.5 text-muted-foreground hover:text-danger focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring disabled:opacity-40"><Trash2 className="h-4 w-4" aria-hidden="true" /></button>}
    </div>
    <div className="flex items-center gap-1.5 text-sm">
      {service.askers.length > 0 && <><span className="min-w-0 max-w-[45%] truncate" title={service.askers.map(nameOf).join(', ')}>{service.askers.map(nameOf).join(', ')}</span><ArrowRight className="h-3.5 w-3.5 shrink-0 text-muted-foreground" aria-hidden="true" /></>}
      {manage ? <select aria-label={copy('whoAnswers', name)} value={node} disabled={provide.isPending} onChange={e => pick(e.target.value)} className={selectClass}>
        <option value="">{copy('nobody')}</option>
        {!known && <option value={now}>{service.provider_name ?? copy('goneOutside')}</option>}
        {ends.map(g => <optgroup key={g.label} label={g.label}>{g.of.map(e => <option key={e.id} value={e.id}>{e.name}</option>)}</optgroup>)}
      </select> : <span>{service.provider_name ?? copy('nobody')}</span>}
    </div>
    {manage && node.startsWith('src-') && <form className="flex gap-2" onSubmit={e => { e.preventDefault(); if (tool.trim()) provide.mutate(node); }}>
      <Input aria-label={copy('serviceTool')} placeholder={copy('serviceTool')} value={tool} maxLength={128} autoComplete="off" className="h-9 min-w-0 flex-1" onChange={e => setTool(e.target.value)} />
      <Button type="submit" size="sm" variant="outline" loading={provide.isPending} disabled={!tool.trim() || (node === now && tool.trim() === service.provider?.tool)}>{copy('save')}</Button>
    </form>}
    {asking && <AskForm service={service} name={name} onDone={() => setAsking(false)} />}
    {stuckOpen ? <p role="alert" className="text-sm text-danger">{copy('openCalls')}</p> : <ErrorCallout error={provide.error ?? remove.error} />}
  </li>;
}

/** A person's question to a service, in its request type's fields. */
function AskForm({ service, name, onDone }: { service: FlowService; name: string; onDone: () => void }) {
  const copy = useFlowCopy();
  const workspaceId = useSession().data?.current_workspace;
  const client = useQueryClient();
  const fields = useFlowGraph().data?.kinds.find(k => k.key === service.request)?.fields ?? [];
  const shown = fields.filter(f => f.required || !f.name.endsWith('_id'));
  const [typed, setTyped] = useState<Record<string, string>>({});
  // One key per form: a second press is the same question.
  const key = useRef(crypto.randomUUID());
  const said = Object.fromEntries(shown.map(f => [f.name, valueOf(f, typed[f.name] ?? '')] as const).filter(([, v]) => v !== undefined));
  const ready = Object.keys(said).length > 0 && shown.every(f => !f.required || f.name in said);
  const ask = useMutation({
    mutationFn: () => askService({ service: service.key, request: said, request_key: key.current }),
    onSuccess: async () => {
      await Promise.all([client.invalidateQueries({ queryKey: jobsKey(workspaceId) }), client.invalidateQueries({ queryKey: flowKey(workspaceId) })]);
      onDone();
    },
  });
  const field = (f: FormatField) => <Field key={f.name} id={`ask-${service.key}-${f.name}`} field={f} value={typed[f.name] ?? ''} onChange={v => setTyped(now => ({ ...now, [f.name]: v }))} />;
  return <form aria-label={copy('askOf', name)} onSubmit={e => { e.preventDefault(); if (ready && !ask.isPending) ask.mutate(); }} className="flex flex-col gap-3 border-t border-border pt-3">
    {shown.map(field)}
    <ErrorCallout error={ask.error} />
    <Button type="submit" size="sm" loading={ask.isPending} disabled={!ready}>{copy('askIt')}</Button>
  </form>;
}

function NewService({ there, onDone }: { there: FlowService[]; onDone: () => void }) {
  const copy = useFlowCopy();
  const words = useKindWords();
  const workspaceId = useSession().data?.current_workspace;
  const client = useQueryClient();
  // A service names a type with fields, never a topic of one.
  const types = (useFlowGraph().data?.kinds ?? []).filter(k => (k.type ?? k.key) === k.key && !!k.fields?.length);
  const [name, setName] = useState('');
  const [request, setRequest] = useState('');
  const [response, setResponse] = useState('');
  const [long, setLong] = useState(false);
  const key = kindKeyOf(name);
  const clash = !!key && there.some(s => s.key === key);
  const save = useMutation({
    mutationFn: () => saveService({ service: key!, label: name.trim(), request, response, long }),
    onSuccess: async () => { await client.invalidateQueries({ queryKey: flowKey(workspaceId) }); onDone(); },
  });
  const ready = !!key && !clash && !!request && !!response;
  const submit = (e: FormEvent) => { e.preventDefault(); if (ready) save.mutate(); };
  const type = (label: string, value: string, set: (v: string) => void) => <select aria-label={label} value={value} onChange={e => set(e.target.value)} className={selectClass}>
    <option value="">{label}</option>{types.map(k => <option key={k.key} value={k.key}>{words.name(k.key)}</option>)}
  </select>;
  return <form aria-label={copy('addService')} onSubmit={submit} className="flex flex-col gap-2 rounded-lg border border-primary/40 p-3">
    <Input aria-label={copy('serviceName')} placeholder={copy('serviceNameHint')} value={name} maxLength={40} autoComplete="off" onChange={e => setName(e.target.value)} />
    {clash && <p role="alert" className="text-sm text-danger">{copy('serviceThere')}</p>}
    <div className="flex items-center gap-1.5">{type(copy('asksWith'), request, setRequest)}<ArrowRight className="h-3.5 w-3.5 shrink-0 text-muted-foreground" aria-hidden="true" />{type(copy('answersWith'), response, setResponse)}</div>
    <div className="flex items-center gap-2"><Checkbox id="service-long" checked={long} onCheckedChange={v => setLong(v === true)} /><Label htmlFor="service-long">{copy('longJob')}</Label></div>
    <ErrorCallout error={save.error} />
    <Button type="submit" size="sm" loading={save.isPending} disabled={!ready}>{copy('install')}</Button>
  </form>;
}
