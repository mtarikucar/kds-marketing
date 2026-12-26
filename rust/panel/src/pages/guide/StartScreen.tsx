import { useState, type ReactNode } from 'react';
import { useMutation, useQueryClient } from '@tanstack/react-query';
import { CalendarDays, ChevronLeft, Image, Inbox, Layers, Lightbulb, MoreHorizontal, Phone, Send, ShoppingBag, Sparkles, UserSearch, Workflow, type LucideIcon } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { useLocation, useNavigate } from 'react-router-dom';
import { installModule, type WorkspaceModule } from '@/api/modules';
import { useSession } from '@/auth/useSession';
import { ErrorCallout } from '@/components/ErrorCallout';
import { Button } from '@/components/ui';
import { modulePath, modulesKey, useModules } from '@/lib/modules';
import { can, currentMembership } from '@/lib/roles';
import { Choice } from './parts';
import { AGENCY, AgencySetup, useAgencySteps } from './AgencySetup';
import { useGuideWords, type GuideWords } from './words';

type Job = Exclude<keyof GuideWords['start'], 'title' | 'agency' | 'other' | 'back' | 'map'>;
/** What people come for, in their words, and the module that does it (its id). */
const JOBS: [Job, LucideIcon][] = [
  ['inbox', Inbox], ['social', CalendarDays], ['prospects', UserSearch], ['sales', ShoppingBag],
  ['calls', Phone], ['outreach', Send], ['ideas', Lightbulb], ['materials', Image],
];

/**
 * Home: the map, except in a workspace with no module yet, where whoever may add one is asked what
 * they want to do. The answer adds its module and opens it; "run my social media" adds every module
 * of that work and stays here for its setup, until the first post is out.
 */
export function StartOr({ children }: { children: ReactNode }) {
  const me = useSession().data;
  const modules = useModules().data;
  const agency = useAgencySteps();
  const { search, hash } = useLocation();
  const [map, setMap] = useState(false);
  const optional = modules?.modules.filter((m) => !m.required) ?? [];
  const empty = optional.length > 0 && optional.every((m) => !m.installed);
  const may = currentMembership(me)?.workspace_status === 'active' && can(me, 'capabilities.manage');
  if (!may || map || search || hash) return <>{children}</>;
  if (agency) return <AgencySetup steps={agency} onMap={() => setMap(true)} />;
  if (!empty) return <>{children}</>;
  return <StartScreen modules={optional} onMap={() => setMap(true)} />;
}

function StartScreen({ modules, onMap }: { modules: WorkspaceModule[]; onMap: () => void }) {
  const copy = useGuideWords().start;
  const { t } = useTranslation();
  const client = useQueryClient();
  const navigate = useNavigate();
  const workspaceId = useSession().data?.current_workspace;
  const [others, setOthers] = useState(false);
  const add = useMutation({
    mutationFn: (m: WorkspaceModule) => installModule(m.blueprint.id),
    onSuccess: async (out, m) => {
      client.setQueryData(modulesKey(workspaceId), out);
      navigate(modulePath(m));
      await client.invalidateQueries();
    },
  });
  const agency = AGENCY.flatMap((id) => modules.find((m) => m.blueprint.id === id) ?? []);
  const addAgency = useMutation({
    mutationFn: async () => {
      let out;
      for (const m of agency) out = await installModule(m.blueprint.id);
      return out;
    },
    onSettled: () => client.invalidateQueries(),
  });
  const busy = add.isPending || addAgency.isPending;
  const jobs = JOBS.flatMap(([id, icon]) => {
    const module = modules.find((m) => m.blueprint.id === id);
    return module ? [{ module, icon, title: copy[id] }] : [];
  });
  const rest = modules.filter((m) => !jobs.some((j) => j.module === m));
  return (
    <section aria-labelledby="start-title" className="mx-auto flex w-full max-w-5xl flex-col gap-8 px-4 py-10">
      <div className="flex flex-wrap items-center gap-2">
        {others && <Button variant="ghost" size="sm" onClick={() => setOthers(false)}><ChevronLeft aria-hidden="true" className="h-4 w-4" />{copy.back}</Button>}
        <h1 id="start-title" className="min-w-0 flex-1 text-h1">{copy.title}</h1>
        <Button variant="ghost" size="sm" onClick={onMap}><Workflow aria-hidden="true" className="h-4 w-4" />{copy.map}</Button>
      </div>
      <div aria-busy={busy} aria-label={busy ? t('common.loading') : undefined} className="grid gap-4 sm:grid-cols-2 lg:grid-cols-3">
        {!others && agency.length === AGENCY.length && <Choice icon={Sparkles} title={copy.agency} disabled={busy} onClick={() => addAgency.mutate()} />}
        {others
          ? rest.map((m) => <Choice key={m.blueprint.id} icon={Layers} title={m.blueprint.name} sub={m.blueprint.description} disabled={busy} onClick={() => add.mutate(m)} />)
          : jobs.map((j) => <Choice key={j.module.blueprint.id} icon={j.icon} title={j.title} disabled={busy} onClick={() => add.mutate(j.module)} />)}
        {!others && rest.length > 0 && <Choice icon={MoreHorizontal} title={copy.other} disabled={busy} onClick={() => setOthers(true)} />}
      </div>
      <ErrorCallout error={add.error ?? addAgency.error} />
    </section>
  );
}
