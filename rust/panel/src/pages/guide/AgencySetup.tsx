import { Check, ChevronRight, Workflow } from 'lucide-react';
import { useMutation, useQueryClient } from '@tanstack/react-query';
import { Link } from 'react-router-dom';
import { installModule, type WorkspaceModule } from '@/api/modules';
import { Button, cn } from '@/components/ui';
import { guideOf, useGuide } from '@/lib/guide';
import { useModules } from '@/lib/modules';
import { useAgentWakes } from '@/lib/wake';
import { useGuideWords, type GuideWords } from './words';
import { useTabTitle } from '@/lib/tabTitle';

/** The modules that together run a business's social media, from the idea to what a post did. */
export const AGENCY = ['materials', 'ideas', 'content', 'social', 'results'] as const;

/** Adds the modules of {@link AGENCY} that `modules` still lacks: one choice, the whole work. */
export function useAddAgency(modules: WorkspaceModule[]) {
  const client = useQueryClient();
  const all = AGENCY.flatMap((id) => modules.find((m) => m.blueprint.id === id) ?? []);
  const missing = all.filter((m) => !m.installed);
  const add = useMutation({
    mutationFn: async () => {
      for (const m of missing) await installModule(m.blueprint.id);
    },
    onSettled: () => client.invalidateQueries(),
  });
  return { add, offered: all.length === AGENCY.length && missing.length > 0 };
}

type Key = Exclude<keyof GuideWords['agency'], 'title' | 'map'>;
export interface AgencyStep { key: Key; to: string; done: boolean }

/**
 * What only the business can give before its agent runs its social media, each proved done by the
 * records (`modules.guide`, the agents' visits). `null` where there is nothing to set up: another
 * use of Jeeta, a first post already out, or every step done.
 */
export function useAgencySteps(): AgencyStep[] | null {
  const modules = useModules().data;
  const guide = useGuide().data;
  const wakes = useAgentWakes().data;
  if (!modules || !guide || !wakes) return null;
  if (!AGENCY.every((id) => modules.modules.some((m) => m.blueprint.id === id && m.installed))) return null;
  const social = guideOf(guide, 'social');
  if (!social || social.next === null) return null;
  const did = (module: string, ...steps: string[]) => {
    const found = guideOf(guide, module);
    return !!found && (found.next === null || steps.every((key) => found.steps.some((s) => s.key === key && s.done)));
  };
  const steps: AgencyStep[] = [
    { key: 'knowledge', to: '/knowledge', done: did('strategy', 'about', 'products') },
    { key: 'materials', to: '/materials', done: did('materials', 'upload', 'permit') },
    { key: 'account', to: '/social', done: did('social', 'connect') },
    { key: 'agent', to: '/agents', done: wakes.agents.some((a) => !!a.last_seen_at) },
  ];
  return steps.every((s) => s.done) ? null : steps;
}

export function AgencySetup({ steps, onMap }: { steps: AgencyStep[]; onMap: () => void }) {
  const copy = useGuideWords().agency;
  useTabTitle(copy.title);
  const next = steps.find((s) => !s.done)?.key;
  return (
    <section aria-labelledby="agency-title" className="mx-auto flex w-full max-w-2xl flex-col gap-6 px-4 py-10">
      <div className="flex flex-wrap items-center gap-2">
        <h1 id="agency-title" className="min-w-0 flex-1 text-h1">{copy.title}</h1>
        <Button variant="ghost" size="sm" onClick={onMap}><Workflow aria-hidden="true" className="h-4 w-4" />{copy.map}</Button>
      </div>
      <ol className="space-y-3">
        {steps.map((s, i) => (
          <li key={s.key}>
            <Link to={s.to} className={cn('flex min-w-0 items-center gap-4 rounded-lg border bg-surface p-4 hover:border-primary', s.key === next ? 'border-primary' : 'border-border')}>
              <span aria-hidden="true" className={cn('flex h-8 w-8 shrink-0 items-center justify-center rounded-full border font-medium', s.done ? 'border-primary bg-primary text-primary-foreground' : 'border-border')}>
                {s.done ? <Check className="h-4 w-4" /> : i + 1}
              </span>
              <span className={cn('min-w-0 flex-1 font-medium', s.done && 'text-muted-foreground')}>{copy[s.key]}</span>
              <ChevronRight aria-hidden="true" className="h-4 w-4 shrink-0 text-muted-foreground" />
            </Link>
          </li>
        ))}
      </ol>
    </section>
  );
}
