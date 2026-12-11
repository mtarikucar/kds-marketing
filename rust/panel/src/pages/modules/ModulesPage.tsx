import { useEffect, useRef, useState, type FormEvent } from 'react';
import { useMutation, useQueryClient } from '@tanstack/react-query';
import { ArrowRight, FileUp, Layers, Plus, Search } from 'lucide-react';
import { Link, useNavigate } from 'react-router-dom';
import { installModule, type Blueprint } from '@/api/modules';
import { useSession } from '@/auth/useSession';
import { ErrorCallout } from '@/components/ErrorCallout';
import { QueryState } from '@/components/QueryState';
import { Button, Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle, Input, PageHeader, Textarea, cn } from '@/components/ui';
import { PAGELESS_MODULES, lines, modulePath, moduleSettingsPath, moduleVisibleTo, modulesKey, parseBlueprint, useModules } from '@/lib/modules';
import { can, currentMembership } from '@/lib/roles';
import { useModuleCopy } from './copy';
import { requirementLabel } from '@/lib/requirements';
import { useTranslation } from 'react-i18next';
import { FormField } from './FormField';
import { RequirementPicker } from './RequirementPicker';
import { ActivationNotice } from './ActivationNotice';
import { TourHere, pageShown } from '@/tour/TourProvider';
import { KindPicker } from '@/pages/flow/KindPicker';
import { useFlowCopy } from '@/pages/flow/copy';


export function ModulesPage() {
  const copy = useModuleCopy();
  const { t, i18n } = useTranslation();
  const tr = i18n.language.startsWith('tr');
  const session = useSession();
  const workspaceId = session.data?.current_workspace;
  const registry = useModules();
  const client = useQueryClient();
  const [tab, setTab] = useState<'available' | 'installed'>('available');
  const [search, setSearch] = useState('');
  const workspaceActive = currentMembership(session.data)?.workspace_status === 'active';
  const manage = workspaceActive && can(session.data, 'capabilities.manage');
  const install = useMutation({ mutationFn: ({ id }: { id: string; workspaceId: typeof workspaceId }) => installModule(id), onSuccess: async (_, variables) => { await client.invalidateQueries({ queryKey: modulesKey(variables.workspaceId) }); } });
  const modules = registry.data?.modules ?? [];
  const catalog = registry.data?.catalog ?? [];
  const installed = modules.filter(module => module.installed);
  const candidates = (tab === 'installed' ? installed.map(module => module.blueprint) : catalog.filter(blueprint => !installed.some(module => module.blueprint.id === blueprint.id))).filter(blueprint => moduleVisibleTo(blueprint, session.data) && !PAGELESS_MODULES.includes(blueprint.id));
  const shown = candidates.filter(blueprint => `${blueprint.name} ${blueprint.description}`.toLocaleLowerCase().includes(search.trim().toLocaleLowerCase()));
  return <div className="flex min-w-0 flex-col gap-6 [overflow-wrap:anywhere]">
    <TourHere tour="modules" {...pageShown(registry)} />
    <PageHeader title={copy('catalog')} description={copy('catalogBody')} />
    <div className="flex flex-col gap-4 border-b border-border pb-4 sm:flex-row sm:items-center sm:justify-between">
      <div data-tour="modules-tabs" role="group" aria-label={copy('chooseTab')} className="flex gap-1 rounded-lg bg-surface-muted p-1">{(['available', 'installed'] as const).map(value => <button type="button" key={value} aria-pressed={tab === value} onClick={() => setTab(value)} className={cn('min-h-10 rounded-md px-4 text-sm transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring', tab === value ? 'bg-surface font-medium shadow-xs' : 'text-muted-foreground')}>{copy(value)}{value === 'installed' && registry.data && <span className="ms-2 text-xs tabular-nums text-muted-foreground">{installed.length}</span>}</button>)}</div>
      <label data-tour="modules-search" className="relative w-full sm:max-w-xs"><Search className="absolute start-3 top-3 h-4 w-4 text-muted-foreground" aria-hidden="true" /><Input aria-label={copy('search')} placeholder={copy('search')} value={search} onChange={event => setSearch(event.target.value)} className="ps-9" /></label>
    </div>
    {!workspaceActive && <ActivationNotice />}
    <ErrorCallout error={install.error} />
    <QueryState query={registry}>
      {shown.length === 0 ? <p className="border-s-2 border-border py-5 ps-5 text-sm text-muted-foreground">{copy('noResults')}</p> : <div data-tour="modules-grid" className="grid gap-4 lg:grid-cols-2">
        {shown.map(blueprint => {
          const current = installed.find(module => module.blueprint.id === blueprint.id);
          return <article key={blueprint.id} className="flex min-w-0 flex-col rounded-lg border border-border bg-surface p-4 sm:p-6">
            <div className="flex items-start gap-3"><Layers className="mt-1 h-4 w-4 shrink-0 text-muted-foreground" aria-hidden="true" /><div className="min-w-0 flex-1"><div className="flex flex-wrap items-baseline justify-between gap-x-3 gap-y-1"><h2 className="break-words text-base font-medium sm:text-lg">{blueprint.name}</h2><span className="text-xs text-muted-foreground">{current?.required ? copy('required') : blueprint.builtin ? copy('builtIn') : copy('custom')}</span></div>{blueprint.description && <p className="mt-2 line-clamp-2 text-xs leading-5 text-muted-foreground sm:text-sm sm:leading-6">{blueprint.description}</p>}</div></div>
            <div className="mt-auto flex flex-wrap items-center justify-between gap-3 pt-4"><span className="text-xs text-muted-foreground">{blueprint.requirements.length > 0 && blueprint.requirements.map(line => requirementLabel(t, line, tr ? 'veya' : 'or')).join(' · ')}</span>{current ? <div className="flex flex-wrap gap-2"><Button asChild size="sm" variant="ghost"><Link to={moduleSettingsPath(blueprint.id)}>{copy('configure')}</Link></Button><Button asChild size="sm" variant="outline"><Link to={modulePath(current)}>{copy('open')}<ArrowRight className="h-4 w-4" aria-hidden="true" /></Link></Button></div> : manage && <Button size="sm" variant="outline" loading={install.isPending && install.variables?.id === blueprint.id} disabled={install.isPending} onClick={() => install.mutate({ id: blueprint.id, workspaceId })}><Plus className="h-4 w-4" aria-hidden="true" />{copy('install')}</Button>}</div>
          </article>;
        })}
      </div>}
    </QueryState>
  </div>;
}
