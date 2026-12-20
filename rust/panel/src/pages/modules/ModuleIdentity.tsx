import { useQuery } from '@tanstack/react-query';
import { FileText, Target, UserRound } from 'lucide-react';
import type { ModuleConfig } from '@/api/modules';
import { listTeam } from '@/api/team';
import { useSession } from '@/auth/useSession';
import { useModuleCopy } from './copy';

/** The workspace's members, for naming who answers for a module. */
export function useTeam(enabled = true) {
  const workspaceId = useSession().data?.current_workspace;
  return useQuery({ queryKey: ['team', workspaceId], queryFn: listTeam, enabled: !!workspaceId && enabled, staleTime: 60_000 });
}

/**
 * What a module is for here, who answers for it and the documents that say how it is done: each a
 * mark and a few words, the same on the module's screen and on the map. Draws nothing when the
 * person set none of the three.
 */
export function ModuleIdentity({ config }: { config: ModuleConfig }) {
  const copy = useModuleCopy();
  const { goal, owner, links = [] } = config;
  const team = useTeam(!!owner);
  if (!goal && !owner && !links.length) return null;
  const member = team.data?.find(m => m.user_id === owner);
  const ownerName = member ? member.display_name ?? member.email : copy('ownerGone');
  const chip = 'inline-flex max-w-full items-center gap-1.5 rounded-full border border-border px-2.5 py-0.5 text-sm';
  return <section aria-label={copy('identity')} className="flex min-w-0 flex-col gap-2 [overflow-wrap:anywhere]">
    {goal && <div className="flex min-w-0 flex-wrap items-center gap-2">
      <Target className="h-4 w-4 shrink-0 text-primary" aria-label={copy('goal')} />
      {goal.text && <span className="min-w-0 text-sm font-medium">{goal.text}</span>}
      {(goal.measure || goal.target) && <span className={`${chip} border-primary bg-primary/5`}>
        {goal.measure && <span className="truncate">{goal.measure}</span>}
        {goal.target && <span className="font-semibold tabular-nums">{goal.target}</span>}
      </span>}
    </div>}
    {owner && <div className="flex min-w-0 items-center gap-2">
      <UserRound className="h-4 w-4 shrink-0 text-muted-foreground" aria-label={copy('owner')} />
      <span className={chip}><span className="truncate">{team.isLoading ? '…' : ownerName}</span></span>
    </div>}
    {links.length > 0 && <ul aria-label={copy('links')} className="flex min-w-0 flex-wrap gap-2">{links.map(l => <li key={l.url} className="min-w-0">
      <a href={l.url} target="_blank" rel="noreferrer noopener" className={`${chip} hover:border-border-strong hover:underline`}>
        <FileText className="h-3.5 w-3.5 shrink-0 text-muted-foreground" aria-hidden="true" /><span className="truncate">{l.title}</span>
      </a>
    </li>)}</ul>}
  </section>;
}
