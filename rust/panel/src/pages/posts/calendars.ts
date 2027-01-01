import type { ModuleCopy } from '@/api/modules';
import { useModules } from '@/lib/modules';

/** The calendar module's own id; a copy of it has its own. */
export const CALENDAR = 'social';

export interface Calendars {
  /** The calendar itself, then its copies. */
  all: { id: string; name: string; copy?: ModuleCopy }[];
  /** Whether more than one stands here. */
  several: boolean;
  loading: boolean;
  /** The calendar an account stands in: a copy, or the calendar itself. */
  of: (account: string) => string;
  /** Whether `account` stands in `calendar`; every one does when none is named. */
  has: (calendar: string | undefined, account: string) => boolean;
}

/** The calendars of the workspace. An account stands in exactly one; its posts are where it is. */
export function useCalendars(): Calendars {
  const modules = useModules();
  const copies = modules.data?.copies?.filter((c) => c.of === CALENDAR) ?? [];
  const own = modules.data?.modules.find((m) => m.blueprint.id === CALENDAR)?.blueprint.name ?? '';
  const of = (account: string) => copies.find((c) => c.config.capability_ids.includes(account))?.id ?? CALENDAR;
  return {
    all: [{ id: CALENDAR, name: own }, ...copies.map((c) => ({ id: c.id, name: c.name, copy: c }))],
    several: copies.length > 0,
    loading: modules.isLoading,
    of,
    has: (calendar, account) => !calendar || of(account) === calendar,
  };
}
