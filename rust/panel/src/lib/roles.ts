import type { TFunction } from 'i18next';
import { SYSTEM_ROLE_KEYS, type MembershipView, type MeOut, type Permission, type SystemRoleKey } from '@/api/types';

export function isSystemRoleKey(key: string): key is SystemRoleKey {
  return (SYSTEM_ROLE_KEYS as readonly string[]).includes(key);
}

/** A role as shown: system roles by their translated name, custom roles by their own name. */
export function roleLabel(t: TFunction, key: string, name?: string | null): string {
  if (isSystemRoleKey(key)) return t(`roleNames.${key}`);
  return name || key;
}

/** The membership of the session's current workspace, if any. */
export function currentMembership(me: MeOut | undefined): MembershipView | undefined {
  if (!me?.current_workspace) return undefined;
  return me.memberships.find((m) => m.workspace_id === me.current_workspace);
}

/** Whether the current membership grants `permission` (the server checks again). */
export function can(me: MeOut | undefined, permission: Permission): boolean {
  return currentMembership(me)?.permissions.includes(permission) ?? false;
}

/** Whether at least one of these permissions is granted. */
export function canAny(me: MeOut | undefined, permissions: readonly Permission[]): boolean {
  return permissions.some(permission => can(me, permission));
}

/** Whether the current membership's role is `owner` (the server checks again). */
export function isOwner(me: MeOut | undefined): boolean {
  return currentMembership(me)?.role_key === 'owner';
}

/** Whether the current membership's role is `owner` or `manager` (the server checks again). */
export function isOwnerOrManager(me: MeOut | undefined): boolean {
  const role = currentMembership(me)?.role_key;
  return role === 'owner' || role === 'manager';
}

/** The person's businesses; a copy of a module this tab stands in is part of one, not one more. */
export function businesses(me: MeOut): MembershipView[] {
  return me.memberships.filter((m) => !m.copy_of);
}

/** The business this tab is in, also while it stands in a copy of one of its modules. */
export function homeMembership(me: MeOut | undefined): MembershipView | undefined {
  const here = currentMembership(me);
  // A copy is stood in with the membership held in the business.
  return here?.copy_of ? me?.memberships.find((m) => !m.copy_of && m.membership_id === here.membership_id) : here;
}
