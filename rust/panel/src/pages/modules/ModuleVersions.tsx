import { useId } from 'react';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { useTranslation } from 'react-i18next';
import { readVersions, setVersion, type ModuleVersions as Versions } from '@/api/releases';
import { useSession } from '@/auth/useSession';
import { ErrorCallout } from '@/components/ErrorCallout';
import { QueryState } from '@/components/QueryState';
import { Button, cn } from '@/components/ui';
import { formatDate } from '@/lib/format';
import { can } from '@/lib/roles';

/** What each version of a module of Jeeta's changed; the newest goes off, and on again, alone. */
export function ModuleVersions({ module }: { module: string }) {
  const { t } = useTranslation();
  const heading = useId();
  const session = useSession().data;
  const client = useQueryClient();
  const key = ['module-versions', session?.current_workspace, module];
  const asked = useQuery({ queryKey: key, queryFn: () => readVersions(module), enabled: !!session?.current_workspace, retry: false });
  const set = useMutation({ mutationFn: (version: number | null) => setVersion(module, version), onSuccess: (out) => client.setQueryData(key, out) });
  const now = asked.data;
  // Most modules have one version and nothing to show: no heading comes up while that is not known.
  if (asked.isPending || (now && !now.versions.length)) return null;
  return <section aria-labelledby={heading} className="min-w-0">
    <h2 id={heading} className="mb-3 flex items-baseline justify-between gap-3 text-base font-medium">{t('versions.title')}{now && <span role="status" className="text-sm font-normal text-muted-foreground">{t('versions.now', { n: now.version })}</span>}</h2>
    <QueryState query={asked}>{now && <List now={now} pending={set.isPending} onSet={can(session, 'capabilities.manage') ? set.mutate : undefined} />}</QueryState>
    <ErrorCallout error={set.error} />
  </section>;
}

function List({ now, pending, onSet }: { now: Versions; pending: boolean; onSet?: (version: number | null) => void }) {
  const { t } = useTranslation();
  const top = now.held?.version ?? now.newest;
  // At the top the business follows the newest again, whatever comes after.
  const action = (version: number) => {
    if (version === now.version && version > now.lowest) return { label: t('versions.off'), to: version - 1 };
    if (version === now.version + 1 && version <= top) return { label: t('versions.on'), to: version === top ? null : version };
    return null;
  };
  return <>
    <ul className="divide-y divide-border rounded-md border border-border">
      {now.versions.map(v => {
        const on = v.version <= now.version;
        const go = onSet ? action(v.version) : null;
        return <li key={v.version} className="flex min-w-0 items-start gap-3 px-3 py-2.5 text-sm">
          <div className={cn('min-w-0 flex-1 [overflow-wrap:anywhere]', !on && 'text-muted-foreground')}>
            <p className="font-medium">{v.version} · {v.name}</p>
            <p className="text-muted-foreground">{v.what}</p>
            <p className="text-caption text-muted-foreground">{formatDate(v.day)} · {t(on ? 'versions.isOn' : 'versions.isOff')}</p>
            {v.settled && <p className="mt-1 text-caption">{t('versions.settled', { why: v.settled })}</p>}
            {!on && now.held && v.version > top && <p className="mt-1 text-caption">{t('versions.held', { why: now.held.why })}</p>}
          </div>
          {go && <Button type="button" variant="outline" size="sm" loading={pending} aria-label={`${go.label}: ${v.name}`} onClick={() => onSet?.(go.to)}>{go.label}</Button>}
        </li>;
      })}
    </ul>
    {onSet && now.chosen !== null && now.chosen >= top && <Button type="button" variant="ghost" size="sm" className="mt-2" loading={pending} onClick={() => onSet(null)}>{t('versions.follow')}</Button>}
  </>;
}
