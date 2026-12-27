import { useQuery } from '@tanstack/react-query';
import type { TFunction } from 'i18next';
import { isApiError } from '@/api/client';
import { getDirector, getOwnModules, type OwnModule } from '@/api/director';
import { useSession } from '@/auth/useSession';
import { errorMessage } from '@/lib/errors';

export const ownModulesKey = (workspaceId: string | null | undefined) => ['director', workspaceId, 'modules'] as const;
export const directorKey = (workspaceId: string | null | undefined) => ['director', workspaceId, 'page'] as const;

/** The business's own modules; no data on a server without a director, where nothing of it shows. */
export function useOwnModules() {
  const workspaceId = useSession().data?.current_workspace;
  return useQuery({ queryKey: ownModulesKey(workspaceId), queryFn: getOwnModules, enabled: !!workspaceId, retry: false, staleTime: 60_000 });
}
export function useDirector(enabled = true) {
  const workspaceId = useSession().data?.current_workspace;
  return useQuery({ queryKey: directorKey(workspaceId), queryFn: getDirector, enabled: enabled && !!workspaceId, retry: false,
    // An answer appears as it is written; otherwise the page only keeps up.
    refetchInterval: ({ state: { data } }) => (data?.open && (data.owes || data.busy) ? 2_000 : 15_000) });
}
/** The screens that join the page of Jeeta's module `id`. */
export function screensAt(modules: OwnModule[] | undefined, id: string): { module: string; name: string; title: string }[] {
  return (modules ?? []).filter((m) => m.place === id).flatMap((m) => m.screens.map((s) => ({ module: m.key, ...s })));
}
/** A refusal of the director or of a module's own code is already written for the person who reads it. */
export function directorError(t: TFunction, error: unknown): string {
  return isApiError(error) && error.details.director === true ? error.message : errorMessage(t, error);
}
