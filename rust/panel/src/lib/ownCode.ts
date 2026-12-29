import { useQuery } from '@tanstack/react-query';
import type { TFunction } from 'i18next';
import { isApiError } from '@/api/client';
import type { ModulesOut } from '@/api/modules';
import { getOwnCode, getOwnCodeState, type OwnAlert, type OwnCodeOut, type OwnModule } from '@/api/ownCode';
import { useSession } from '@/auth/useSession';
import { errorMessage } from '@/lib/errors';
import { modulePath, useModules } from '@/lib/modules';
import { can } from '@/lib/roles';

/** The first part of every key here: what a module did in Jeeta refreshes everything else. */
export const OWN_CODE = 'own-code';
/** The address part naming the added screen that is open: `module.screen`. */
export const VIEW = 'gorunum';
const KEEP_UP = 60_000;

/** The business's own modules; without any, or on a server that runs none, nothing of them shows. */
export function useOwnCode() {
  const workspaceId = useSession().data?.current_workspace;
  return useQuery({
    queryKey: [OWN_CODE, workspaceId, 'list'], queryFn: getOwnCode, enabled: !!workspaceId, retry: false, staleTime: KEEP_UP,
    refetchInterval: ({ state }) => (state.data ? KEEP_UP : false),
  });
}
/** What waits, runs and ran before, for whoever manages the modules. */
export function useOwnCodeState() {
  const session = useSession().data;
  const workspaceId = session?.current_workspace;
  return useQuery({
    queryKey: [OWN_CODE, workspaceId, 'state'], queryFn: getOwnCodeState, enabled: !!workspaceId && can(session, 'capabilities.manage'), retry: false,
    refetchInterval: ({ state }) => (state.data ? KEEP_UP : false),
  });
}

/** The page a module of the business is used on: a built-in module's, or its own. */
export function ownHome(own: Pick<OwnModule, 'key' | 'place'>, modules: ModulesOut | undefined): string | undefined {
  const home = modules?.modules.find((m) => m.blueprint.id === (own.place ?? own.key));
  return home && modulePath(home);
}
/** Where `own` opens: its own page, or its first tab on the page it joins. */
export function ownPath(own: OwnModule, modules: ModulesOut | undefined): string | undefined {
  const home = ownHome(own, modules);
  return home && own.place && own.screens[0] ? `${home}?${VIEW}=${encodeURIComponent(`${own.key}.${own.screens[0].name}`)}` : home;
}

export interface OwnView { module: string; name: string; title: string }
/** The screens and alerts that belong to the page at `path`. */
export function ownAt(own: OwnCodeOut | undefined, modules: ModulesOut | undefined, path: string): { screens: OwnView[]; alerts: OwnAlert[] } {
  const here = (own?.modules ?? []).filter((m) => ownHome(m, modules) === path);
  return {
    screens: here.flatMap((m) => m.screens.map((s) => ({ module: m.key, ...s }))),
    alerts: (own?.alerts ?? []).filter((a) => here.some((m) => m.key === a.module)),
  };
}
export function useOwnAt(path: string) {
  return ownAt(useOwnCode().data, useModules().data, path);
}

/** A page of the panel, never another site: what a module's code may open. */
export function isPanelPath(path: string | null | undefined): path is string {
  return !!path && /^\/(?![/\\])/.test(path);
}

/** What went wrong, without the place in the code that follows it for the agent. */
export const plainly = (error: string): string => error.split('\nat ', 1)[0];
/** A refusal of a module's own code is already written for the person who reads it. */
export function ownCodeError(t: TFunction, error: unknown): string {
  return isApiError(error) && error.details.own_code === true ? plainly(error.message) : errorMessage(t, error);
}
