import { useQuery } from '@tanstack/react-query';
import type { Permission } from '@/api/types';
import { getModules, type Blueprint, type ModulesOut, type WorkspaceModule } from '@/api/modules';
import { useSession } from '@/auth/useSession';

export const modulesKey = (workspaceId: string | null | undefined) => ['workspace-modules', workspaceId] as const;
export function useModules() {
  const workspaceId = useSession().data?.current_workspace;
  return useQuery({ queryKey: modulesKey(workspaceId), queryFn: getModules, enabled: !!workspaceId });
}
/** Whether `id` is installed here; undefined until the modules are read. */
export function useInstalled(id: string): boolean | undefined {
  return useModules().data?.modules.some((m) => m.installed && m.blueprint.id === id);
}
/** The modules that stand in the menu here, in order. */
export function usePinned(): string[] {
  return useModules().data?.pinned ?? [];
}
const BUILTIN_PATHS: Record<string, string> = {
  inbox: '/inbox', strategy: '/knowledge', content: '/content', social: '/social', ads: '/ads', materials: '/materials', people: '/inbox',
  ideas: '/ideas', results: '/results',
  prospects: '/prospects', outreach: '/outreach', calls: '/calls', design: '/designs', sales: '/sales',
};
/**
 * The studio, the calendar and the library open their own screens on the posts page's data
 * (owner request 2026-12-11); who sees them is decided by the posts page's permissions.
 */
export const POSTS_PAGE_MODULES = ['content', 'social', 'materials'];
/** The modules whose conversations the inbox shows: its own and `gate::ANSWERING`. */
export const INBOX_MODULES = ['inbox', 'outreach', 'prospects'];
/** Who sees Paylaşımlar: a member holding any of these. */
const POSTS_PAGE_PERMISSIONS: Permission[] = ['content.work', 'content.manage', 'social.work', 'social.manage', 'materials.work'];
export function modulePath(module: WorkspaceModule | Blueprint): string {
  const blueprint = 'blueprint' in module ? module.blueprint : module;
  return blueprint.builtin && BUILTIN_PATHS[blueprint.id]
    ? BUILTIN_PATHS[blueprint.id]
    : `/modules/${encodeURIComponent(blueprint.id)}`;
}
export function moduleSettingsPath(id: string): string { return `/modules/${encodeURIComponent(id)}`; }
/** The module's unmet capability requirements; empty when it is ready or was not judged. */
export function moduleMissing(data: ModulesOut | undefined, id: string): string[] {
  return data?.availability?.[id]?.missing ?? [];
}
export function moduleReady(data: ModulesOut | undefined, id: string): boolean {
  return moduleMissing(data, id).length === 0;
}
export function lines(value: string): string[] { return value.split('\n').map(line => line.trim()).filter(Boolean); }
/** Export only portable definitions. Workspace IDs, credentials and agent assignments never travel. */
export function portableBlueprint(blueprint: Blueprint): Omit<Blueprint, 'builtin'> {
  const { id, name, description, version, requirements, workflow, consumes, produces } = blueprint;
  return { id, name, description, version, requirements, workflow, ...(consumes?.length ? { consumes } : {}), ...(produces?.length ? { produces } : {}) };
}
export function parseBlueprint(value: unknown): Blueprint | null {
  if (!value || typeof value !== 'object' || Array.isArray(value)) return null;
  const v = value as Record<string, unknown>;
  const allowed = new Set(['id', 'name', 'description', 'version', 'requirements', 'workflow', 'consumes', 'produces']);
  if (Object.keys(v).some(key => !allowed.has(key))) return null;
  if (typeof v.id !== 'string' || !/^[a-z][a-z0-9_-]{1,63}$/.test(v.id)) return null;
  if (typeof v.name !== 'string' || !v.name.trim() || v.name.length > 120) return null;
  if (typeof v.description !== 'string' || v.description.length > 2000) return null;
  if (typeof v.version !== 'string' || !v.version.trim() || v.version.length > 32) return null;
  for (const key of ['requirements', 'workflow']) {
    const a = v[key];
    if (!Array.isArray(a) || a.length > 50 || a.some(x => typeof x !== 'string' || !x.trim() || x.length > 500)) return null;
  }
  const kinds: Record<'consumes' | 'produces', string[]> = { consumes: [], produces: [] };
  for (const key of ['consumes', 'produces'] as const) {
    const a = v[key];
    if (a === undefined) continue;
    if (!Array.isArray(a) || a.length > 13 || a.some(x => typeof x !== 'string' || !/^[a-z][a-z_]{1,31}$/.test(x)) || new Set(a).size !== a.length) return null;
    kinds[key] = a as string[];
  }
  return { id: v.id, name: v.name.trim(), description: v.description, version: v.version,
    requirements: v.requirements as string[], workflow: v.workflow as string[], builtin: false,
    ...(kinds.consumes.length ? { consumes: kinds.consumes } : {}), ...(kinds.produces.length ? { produces: kinds.produces } : {}) };
}

/** Domain permissions remain in force when an optional module is installed. */
export function moduleVisibleTo(module: WorkspaceModule | Blueprint, me: import('@/api/types').MeOut | undefined): boolean {
  const blueprint = 'blueprint' in module ? module.blueprint : module;
  const membership = me?.memberships.find(m => m.workspace_id === me.current_workspace);
  if (!blueprint.builtin) return true;
  // One page for three modules: a rule per page, not per module.
  if (POSTS_PAGE_MODULES.includes(blueprint.id)) return POSTS_PAGE_PERMISSIONS.some((p) => !!membership?.permissions.includes(p));
  const permissions: Record<string, Permission> = {
    prospects: 'prospects.work', outreach: 'outreach.work',
    content: 'content.work', social: 'social.work', ads: 'ads.work', materials: 'materials.work', design: 'design.work', sales: 'inbox.work', calls: 'calls.work',
  };
  const permission = permissions[blueprint.id];
  return !permission || !!membership?.permissions.includes(permission);
}
