import { useEffect, useRef, useState, type FormEvent } from 'react';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { ArrowRight, Bot, Check, Download, FileText, Lock, Plug, Plus, SlidersHorizontal, Store, Target, Trash2, UserRound, X } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { Link, useNavigate, useParams } from 'react-router-dom';
import { listAgents } from '@/api/agents';
import { wireFlow } from '@/api/flow';
import { installModule, removeModule, updateModule, type ModuleConfig, type ModuleLink, type WorkspaceModule } from '@/api/modules';
import { useSession } from '@/auth/useSession';
import { ErrorCallout } from '@/components/ErrorCallout';
import { QueryState } from '@/components/QueryState';
import { Button, lineTab, Callout, ConfirmDialog, Input, PageHeader, Textarea, cn, toast } from '@/components/ui';
import { moduleMissing, modulePath, modulesKey, portableBlueprint, useModules } from '@/lib/modules';
import { requirementLabel, requirementTerms } from '@/lib/requirements';
import { can, currentMembership } from '@/lib/roles';
import { useOwnAt } from '@/lib/ownCode';
import { OwnAlerts } from '@/pages/own/OwnAlerts';
import { OwnScreen } from '@/pages/own/OwnScreen';
import { FormField } from './FormField';
import { ActivationNotice } from './ActivationNotice';
import { useModuleCopy } from './copy';
import { ModuleIdentity, useTeam } from './ModuleIdentity';
import { TourHere } from '@/tour/TourProvider';
import { ModulePlace, ModuleRecords } from '@/pages/flow/ModuleRecords';
import { ModuleSeat } from '@/pages/flow/ModuleSeat';
import { connectionPath } from '@/pages/ConnectPage';
import { flowKey, useFlowGraph } from '@/lib/flow';
import { useFlowCopy } from '@/pages/flow/copy';

/**
 * The sources this module uses, as the map shows them: a row opens the connection's own panel, a
 * link a person made can be taken off, and "Kaynak ekle" opens the map's own picker for this module,
 * so linking works one way everywhere.
 */
function ModuleSources({ module, canManage }: { module: WorkspaceModule; canManage: boolean }) {
  const copy = useModuleCopy();
  const flowCopy = useFlowCopy();
  const id = module.blueprint.id;
  const graph = useFlowGraph();
  const workspaceId = useSession().data?.current_workspace;
  const client = useQueryClient();
  const unlink = useMutation({
    mutationFn: (capabilityId: string) => wireFlow({ from: `src:${capabilityId}`, to: id, connected: false }),
    onSuccess: async (next) => {
      client.setQueryData(flowKey(workspaceId), next);
      await client.invalidateQueries({ queryKey: modulesKey(workspaceId) });
    },
  });
  const sources = (graph.data?.sources ?? []).filter(s => s.feeds.includes(id));
  return <section aria-labelledby="module-capabilities">
    <div className="mb-3 flex flex-wrap items-center justify-between gap-2">
      <h2 id="module-capabilities" className="text-base font-medium">{flowCopy('connectedSources')}</h2>
      {canManage && <Button asChild variant="outline" size="sm"><Link to={`/?add=source&to=${encodeURIComponent(id)}`}><Plus className="h-4 w-4" aria-hidden="true" />{flowCopy('addSource')}</Link></Button>}
    </div>
    <QueryState query={graph}>
      {sources.length ? <ul className="divide-y divide-border rounded-md border border-border">{sources.map(s => <li key={s.capability_id} className="flex min-w-0 items-center gap-3 px-3 py-2">
        <Plug className="h-4 w-4 shrink-0 text-muted-foreground" aria-hidden="true" />
        <Link to={connectionPath(s.capability_id)} className="min-w-0 flex-1 truncate text-sm font-medium hover:underline">{s.name}</Link>
        {canManage && s.linked?.includes(id) && <button type="button" aria-label={flowCopy('unlinkFrom', s.name)} title={flowCopy('unlinkFrom', s.name)} disabled={unlink.isPending} onClick={() => unlink.mutate(s.capability_id)} className="rounded-full p-1 text-muted-foreground hover:bg-surface-muted hover:text-danger"><X className="h-4 w-4" aria-hidden="true" /></button>}
      </li>)}</ul> : <p className="text-sm text-muted-foreground">{copy('noBindings')}</p>}
      <ErrorCallout error={unlink.error} />
    </QueryState>
  </section>;
}

function ModuleSettings({ module }: { module: WorkspaceModule }) {
  const copy = useModuleCopy();
  const session = useSession();
  const workspaceId = session.data?.current_workspace;
  const workspaceActive = currentMembership(session.data)?.workspace_status === 'active';
  const canManage = workspaceActive && can(session.data, 'capabilities.manage');
  const agents = useQuery({ queryKey: ['agents', workspaceId], queryFn: listAgents, enabled: !!workspaceId && workspaceActive });
  // Connections are linked on the map (and in the list below, through the same link); the form
  // keeps only the instructions and the agents, and saves them over the module's current links.
  type Form = Pick<ModuleConfig, 'brief' | 'agent_ids'> & { goal: { text: string; measure: string; target: string }; owner: string; links: ModuleLink[] };
  const formOf = (c: ModuleConfig): Form => ({ brief: c.brief, agent_ids: [...c.agent_ids], goal: { text: c.goal?.text ?? '', measure: c.goal?.measure ?? '', target: c.goal?.target ?? '' }, owner: c.owner ?? '', links: (c.links ?? []).map(l => ({ ...l })) });
  const [config, setConfig] = useState<Form>(() => formOf(module.config));
  const team = useTeam(workspaceActive);
  const members = (team.data ?? []).filter(m => m.user_id && m.status === 'active');
  const linksOk = config.links.every(l => l.title.trim() && /^https?:\/\/\S+$/.test(l.url.trim()));
  const setGoal = (key: 'text' | 'measure' | 'target', value: string) => setConfig(old => ({ ...old, goal: { ...old.goal, [key]: value } }));
  const setLink = (index: number, key: keyof ModuleLink, value: string) => setConfig(old => ({ ...old, links: old.links.map((l, i) => i === index ? { ...l, [key]: value } : l) }));
  const [agentSearch, setAgentSearch] = useState('');
  const client = useQueryClient();
  const save = useMutation({
    mutationFn: ({ value, revision }: { value: ModuleConfig; revision: number; workspaceId: typeof workspaceId }) => updateModule(module.blueprint.id, value, revision),
    onSuccess: async (result, variables) => { const saved = result.modules.find(item => item.blueprint.id === module.blueprint.id); if (saved) setConfig(formOf(saved.config)); await client.invalidateQueries({ queryKey: modulesKey(variables.workspaceId) }); toast.success(copy('saved')); },
  });
  const toggle = (key: 'agent_ids', id: string) => setConfig(old => ({ ...old, [key]: old[key].includes(id) ? old[key].filter(value => value !== id) : [...old[key], id] }));
  const submit = (event: FormEvent) => {
    event.preventDefault();
    if (!canManage || !linksOk) return;
    // The whole configuration goes back: a goal, owner or list left out is cleared.
    const goal = Object.values(config.goal).some(v => v.trim()) ? config.goal : undefined;
    const { goal: _g, owner: _o, links: _l, ...kept } = module.config;
    save.mutate({ value: { ...kept, brief: config.brief, agent_ids: config.agent_ids, ...(goal ? { goal } : {}), ...(config.owner ? { owner: config.owner } : {}), ...(config.links.length ? { links: config.links.map(l => ({ title: l.title.trim(), url: l.url.trim() })) } : {}) }, revision: module.revision, workspaceId });
  };
  const shownAgents = agents.data?.filter(agent => `${agent.client_name} ${agent.api_key_name}`.toLocaleLowerCase().includes(agentSearch.trim().toLocaleLowerCase()));
  // Keep missing/revoked selections visible so people can explicitly remove them, never silently drop.
  const missingAgents = agents.data ? config.agent_ids.filter(id => !agents.data.some(agent => agent.id === id)) : [];
  if (!workspaceActive) return null;
  return <form onSubmit={submit} className="flex min-w-0 flex-col gap-6 [overflow-wrap:anywhere]">
    {!canManage && <Callout tone="info">{copy('readOnly')}</Callout>}
    <fieldset className="flex min-w-0 flex-col gap-3" disabled={!canManage || save.isPending}>
      <legend className="mb-3 flex items-center gap-2 text-base font-medium"><Target className="h-4 w-4 text-primary" aria-hidden="true" />{copy('goal')}</legend>
      <Input aria-label={copy('goalText')} placeholder={copy('goalText')} value={config.goal.text} maxLength={300} onChange={event => setGoal('text', event.target.value)} />
      <div className="grid gap-3 sm:grid-cols-[minmax(0,2fr)_minmax(0,1fr)]">
        <Input aria-label={copy('goalMeasure')} placeholder={`${copy('goalMeasure')}: ${copy('goalMeasureExample')}`} value={config.goal.measure} maxLength={120} onChange={event => setGoal('measure', event.target.value)} />
        <Input aria-label={copy('goalTarget')} placeholder={`${copy('goalTarget')}: ${copy('goalTargetExample')}`} value={config.goal.target} maxLength={60} onChange={event => setGoal('target', event.target.value)} />
      </div>
    </fieldset>
    <div className="flex min-w-0 flex-col gap-2">
      <label htmlFor="module-owner" className="flex items-center gap-2 text-base font-medium"><UserRound className="h-4 w-4 text-muted-foreground" aria-hidden="true" />{copy('owner')}</label>
      <select id="module-owner" value={config.owner} disabled={!canManage || save.isPending || team.isLoading} onChange={event => setConfig(old => ({ ...old, owner: event.target.value }))}
        className="h-10 min-w-0 max-w-md rounded-md border border-border bg-surface px-3 text-sm focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring">
        <option value="">{copy('ownerNone')}</option>
        {members.map(m => <option key={m.user_id!} value={m.user_id!}>{m.display_name ?? m.email}</option>)}
        {config.owner && !members.some(m => m.user_id === config.owner) && <option value={config.owner}>{copy('ownerGone')}</option>}
      </select>
    </div>
    <fieldset className="flex min-w-0 flex-col gap-3" disabled={!canManage || save.isPending}>
      <legend className="mb-3 flex items-center gap-2 text-base font-medium"><FileText className="h-4 w-4 text-muted-foreground" aria-hidden="true" />{copy('links')}</legend>
      {config.links.map((l, index) => <div key={index} className="grid min-w-0 items-center gap-2 sm:grid-cols-[minmax(0,1fr)_minmax(0,2fr)_auto]">
        <Input aria-label={copy('linkTitle')} placeholder={copy('linkTitle')} value={l.title} maxLength={120} onChange={event => setLink(index, 'title', event.target.value)} />
        <Input aria-label={copy('linkUrl')} placeholder="https://" type="url" inputMode="url" value={l.url} maxLength={2000} onChange={event => setLink(index, 'url', event.target.value)} />
        <button type="button" aria-label={copy('linkRemove')} title={copy('linkRemove')} onClick={() => setConfig(old => ({ ...old, links: old.links.filter((_, i) => i !== index) }))} className="justify-self-start rounded-full p-2 text-muted-foreground hover:bg-surface-muted hover:text-danger"><X className="h-4 w-4" aria-hidden="true" /></button>
      </div>)}
      {!linksOk && <p role="alert" className="text-xs text-danger">{copy('linkBad')}</p>}
      {canManage && config.links.length < 20 && <Button type="button" variant="outline" size="sm" className="self-start" onClick={() => setConfig(old => ({ ...old, links: [...old.links, { title: '', url: '' }] }))}><Plus className="h-4 w-4" aria-hidden="true" />{copy('linkAdd')}</Button>}
    </fieldset>
    <FormField label={copy('brief')} htmlFor="module-brief" hint={copy('briefHint')}><Textarea id="module-brief" value={config.brief} onChange={event => setConfig(old => ({ ...old, brief: event.target.value }))} maxLength={8000} rows={4} disabled={!canManage || save.isPending} /></FormField>
    <section aria-labelledby="module-agents"><div className="mb-3 flex flex-wrap items-center justify-between gap-2"><h2 id="module-agents" className="text-base font-medium">{copy('assignedAgents')}</h2><Button asChild variant="ghost" size="sm"><Link to="/agents">{copy('agentsManage')}<ArrowRight className="h-4 w-4" aria-hidden="true" /></Link></Button></div><p className="mb-4 text-sm text-muted-foreground">{copy('assignedAgentsHint')}</p>
      <QueryState query={agents}>{agents.data && agents.data.length > 8 && <Input className="mb-3" aria-label={copy('searchAgents')} placeholder={copy('searchAgents')} value={agentSearch} onChange={event => setAgentSearch(event.target.value)} />}<div className="grid max-h-80 gap-2 overflow-y-auto p-1 sm:grid-cols-2">
        {shownAgents?.map(agent => <label key={agent.id} className="flex min-w-0 cursor-pointer items-center gap-3 rounded-md border border-border bg-surface p-4"><input type="checkbox" checked={config.agent_ids.includes(agent.id)} onChange={() => toggle('agent_ids', agent.id)} disabled={!canManage || save.isPending} className="h-4 w-4 shrink-0 accent-primary" /><Bot className="h-4 w-4 shrink-0 text-muted-foreground" aria-hidden="true" /><span className="min-w-0"><span className="block truncate text-sm font-medium">{agent.client_name}</span><span className="block truncate text-xs text-muted-foreground">{agent.api_key_name}</span></span></label>)}
        {agents.data?.length === 0 && <p className="text-sm text-muted-foreground">{copy('noAssigned')}</p>}
        {missingAgents.map(id => <label key={id} className="flex min-w-0 items-center gap-3 rounded-md border border-border p-4 text-sm text-muted-foreground"><input type="checkbox" checked onChange={() => toggle('agent_ids', id)} disabled={!canManage || save.isPending} /><span className="break-all">{id}</span></label>)}
      </div></QueryState>
    </section>
    <ModuleSources module={module} canManage={canManage} />
    <p className="max-w-3xl text-xs leading-5 text-muted-foreground">{copy('selectionNote')}</p><ErrorCallout error={save.error} />
    {canManage && <div className="flex justify-end border-t border-border pt-4"><Button type="submit" loading={save.isPending} disabled={agents.isLoading || agents.isError || !linksOk}>{copy('save')}</Button></div>}
  </form>;
}

function InstalledModule({ module }: { module: WorkspaceModule }) {
  const { t, i18n } = useTranslation();
  const tr = i18n.language.startsWith('tr');
  const missing = moduleMissing(useModules().data, module.blueprint.id);
  const copy = useModuleCopy();
  const session = useSession();
  const workspaceId = session.data?.current_workspace;
  const workspaceActive = currentMembership(session.data)?.workspace_status === 'active';
  const canManage = workspaceActive && can(session.data, 'capabilities.manage');
  const flowCopy = useFlowCopy();
  // The chain's links whose work is their records open on them.
  const [chosen, setTab] = useState<string | null>(null);
  const nativePath = modulePath(module);
  const native = !nativePath.startsWith('/modules/');
  // A module written for this business has screens of its own, and opens on the first.
  const own = useOwnAt(native ? '' : nativePath);
  const viewOf = (s: { module: string; name: string }) => `own:${s.module}.${s.name}`;
  const tab = chosen ?? (own.screens[0] ? viewOf(own.screens[0]) : ['ideas', 'results'].includes(module.blueprint.id) ? 'flow' : 'summary');
  const shown = own.screens.find((s) => viewOf(s) === tab);
  const [removing, setRemoving] = useState(false);
  const client = useQueryClient();
  const navigate = useNavigate();
  const mounted = useRef(true);
  useEffect(() => { mounted.current = true; return () => { mounted.current = false; }; }, []);
  const remove = useMutation({ mutationFn: ({ id }: { id: string; workspaceId: typeof workspaceId }) => removeModule(id), onSuccess: async (_, variables) => { await client.invalidateQueries({ queryKey: modulesKey(variables.workspaceId) }); if (mounted.current) { toast.success(copy('removed')); navigate('/'); } } });
  const download = () => {
    const url = URL.createObjectURL(new Blob([JSON.stringify(portableBlueprint(module.blueprint), null, 2)], { type: 'application/json' }));
    const link = document.createElement('a'); link.href = url; link.download = `${module.blueprint.id}.blueprint.json`; link.click(); setTimeout(() => URL.revokeObjectURL(url), 1000);
  };
  return <>
    {/* A module the workspace added for itself: its page is its whole work area. */}
    {!module.blueprint.builtin && <TourHere module={module} />}
    <PageHeader tour="module-head" up={{ name: copy('map'), to: '/' }} title={module.blueprint.name} description={module.blueprint.description} actions={native ? <Button asChild><Link to={nativePath}>{copy('builtInOpen')}<ArrowRight className="h-4 w-4" aria-hidden="true" /></Link></Button> : !module.blueprint.builtin && canManage && <Button asChild variant="outline"><Link to={`/showcase?tab=own&module=${encodeURIComponent(module.blueprint.id)}`}><Store className="h-4 w-4" aria-hidden="true" />{t('showcase.sellThis')}</Link></Button>} />
    {!workspaceActive && <ActivationNotice />}
    <OwnAlerts alerts={own.alerts} />
    <div className="flex flex-wrap items-center gap-x-5 gap-y-2 text-xs text-muted-foreground"><span>{module.required ? copy('required') : copy('optional')}</span><span>{module.config.agent_ids.length} {copy('agentCount')}</span><span>{module.config.capability_ids.length} {copy('capabilityCount')}</span><span>v{module.blueprint.version}</span></div>
    <div role="group" aria-label={copy('chooseTab')} className="flex gap-5 overflow-x-auto border-b border-border">{own.screens.map(s => <button type="button" key={viewOf(s)} aria-pressed={s === shown} onClick={() => setTab(viewOf(s))} className={lineTab(s === shown)}>{s.title}</button>)}{(['summary', 'flow', 'setup'] as const).map(value => <button type="button" key={value} aria-pressed={tab === value} onClick={() => setTab(value)} className={lineTab(tab === value)}>{value === 'flow' ? flowCopy('tab') : copy(value)}</button>)}</div>
    {shown ? <OwnScreen key={viewOf(shown)} module={shown.module} name={shown.name} /> : tab === 'summary' ? <div className="grid min-w-0 gap-8 lg:grid-cols-[minmax(0,1fr)_280px]">
      <div className="flex min-w-0 flex-col gap-6 [overflow-wrap:anywhere]">
        <ModuleIdentity config={module.config} />
        {module.config.brief && <section><h2 className="mb-3 text-base font-medium">{copy('storedInstructions')}</h2><p className="whitespace-pre-wrap break-words text-sm leading-6 text-muted-foreground">{module.config.brief}</p></section>}
        <section data-tour="module-steps"><h2 className="mb-4 text-base font-medium">{copy('steps')}</h2>{module.blueprint.workflow.length ? <ol className="divide-y divide-border">{module.blueprint.workflow.map((step, index) => <li key={index} className="flex gap-4 py-4"><span className="w-6 shrink-0 font-mono text-xs tabular-nums text-muted-foreground">{String(index + 1).padStart(2, '0')}</span><p className="min-w-0 break-words text-sm leading-6 [overflow-wrap:anywhere]">{step}</p></li>)}</ol> : <p className="text-sm text-muted-foreground">{copy('emptyWorkflow')}</p>}</section>
        <Button variant="outline" size="sm" className="self-start" onClick={() => setTab('setup')}><SlidersHorizontal className="h-4 w-4" aria-hidden="true" />{copy('configure')}</Button>
      </div>
      <aside data-tour="module-reqs" className="flex min-w-0 flex-col gap-6 border-t border-border pt-6 lg:border-s lg:border-t-0 lg:ps-6 lg:pt-0">{module.installed && <ModuleSeat moduleId={module.blueprint.id} />}<ModulePlace key={`${module.blueprint.id}:${module.revision}`} module={module} /><section><h2 className="mb-3 text-sm font-medium">{copy('requirements')}</h2>{module.blueprint.requirements.length ? <ul className="space-y-3">{module.blueprint.requirements.map((requirement, index) => {
        const gating = requirementTerms(requirement) !== null;
        const unmet = missing.includes(requirement.split('|').map(term => term.trim()).join('|'));
        return <li key={index} className={cn('flex items-start gap-2 break-words border-s-2 ps-3 text-sm', !gating ? 'border-border text-muted-foreground' : unmet ? 'border-warning text-foreground' : 'border-success text-foreground')}>
          {gating && (unmet ? <Lock className="mt-0.5 h-3.5 w-3.5 shrink-0 text-warning" aria-label={tr ? 'Bağlı değil' : 'Not connected'} /> : <Check className="mt-0.5 h-3.5 w-3.5 shrink-0 text-success" aria-label={tr ? 'Bağlı' : 'Connected'} />)}
          <span>{requirementLabel(t, requirement, tr ? 'veya' : 'or')}</span>
        </li>;
      })}</ul> : <p className="text-sm text-muted-foreground">{copy('requirementsEmpty')}</p>}</section></aside>
    </div> : tab === 'flow' ? <ModuleRecords key={module.blueprint.id} module={module} /> : <ModuleSettings key={module.blueprint.id} module={module} />}
    {!module.required && canManage && <div className="mt-2 border-t border-border pt-4"><Button variant="ghost" size="sm" onClick={() => setRemoving(true)}><Trash2 className="h-4 w-4" aria-hidden="true" />{copy('remove')}</Button><ErrorCallout error={remove.error} /></div>}
    <ConfirmDialog open={removing && canManage} onOpenChange={setRemoving} title={copy('removeTitle')} description={copy('removeBody')} confirmLabel={copy('remove')} loading={remove.isPending} onConfirm={() => { if (canManage) remove.mutate({ id: module.blueprint.id, workspaceId }); }} />
  </>;
}

export function ModuleDetailPage() {
  const { moduleId } = useParams();
  const copy = useModuleCopy();
  const registry = useModules();
  const session = useSession();
  const workspaceId = session.data?.current_workspace;
  const client = useQueryClient();
  const module = registry.data?.modules.find(item => item.blueprint.id === moduleId && item.installed);
  const blueprint = registry.data?.catalog.find(item => item.id === moduleId);
  const install = useMutation({ mutationFn: ({ id }: { id: string; workspaceId: typeof workspaceId }) => installModule(id), onSuccess: async (_, variables) => { await client.invalidateQueries({ queryKey: modulesKey(variables.workspaceId) }); } });
  return <div className="flex min-w-0 flex-col gap-6 [overflow-wrap:anywhere]">
    <QueryState query={registry}>{module ? <InstalledModule key={module.blueprint.id} module={module} /> : registry.data && <><PageHeader breadcrumbs={[{ label: copy('map'), href: '/' }]} renderBreadcrumbLink={(item, children) => <Link to={item.href!}>{children}</Link>} title={blueprint?.name ?? copy('noModule')} description={blueprint?.description ?? copy('noModuleBody')} /><ErrorCallout error={install.error} />{currentMembership(session.data)?.workspace_status !== 'active' && <ActivationNotice />}{blueprint && currentMembership(session.data)?.workspace_status === 'active' && can(session.data, 'capabilities.manage') && <Button className="self-start" loading={install.isPending} onClick={() => install.mutate({ id: blueprint.id, workspaceId })}><Plus className="h-4 w-4" aria-hidden="true" />{copy('install')}</Button>}</>}</QueryState>
  </div>;
}
