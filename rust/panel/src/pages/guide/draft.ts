import { useCallback, useState } from 'react';
import { useSession } from '@/auth/useSession';

/** What a person typed on the way and the step they had reached with it, kept in this browser. */
interface Draft {
  /** A step reached before the server could know: its answer waits in `values`. */
  at?: string;
  values: Record<string, string>;
}

const EMPTY: Draft = { values: {} };

function read(key: string): Draft {
  try {
    const v = JSON.parse(window.localStorage.getItem(key) ?? 'null') as Partial<Draft> | null;
    return v && typeof v.values === 'object' && v.values ? { at: v.at, values: v.values } : EMPTY;
  } catch { return EMPTY; }
}

function write(key: string, draft: Draft | null) {
  try {
    if (draft) window.localStorage.setItem(key, JSON.stringify(draft));
    else window.localStorage.removeItem(key);
  } catch { /* a convenience only */ }
}

export interface GuideDraft {
  at?: string;
  value: (name: string) => string;
  set: (name: string, value: string) => void;
  goTo: (at: string | undefined) => void;
  clear: () => void;
}

/** Whoever leaves halfway goes on where they left: the typed words of a module's first steps. */
export function useGuideDraft(module: string): GuideDraft {
  const workspaceId = useSession().data?.current_workspace;
  const key = `jeeta.guide.${workspaceId}.${module}`;
  const [draft, setDraft] = useState<Draft>(() => read(key));
  const change = useCallback((fn: (d: Draft) => Draft) => setDraft((d) => {
    const next = fn(d);
    write(key, next);
    return next;
  }), [key]);
  return {
    at: draft.at,
    value: (name) => draft.values[name] ?? '',
    set: useCallback((name, value) => change((d) => ({ ...d, values: { ...d.values, [name]: value } })), [change]),
    goTo: useCallback((at) => change((d) => ({ ...d, at })), [change]),
    clear: useCallback(() => { write(key, null); setDraft(EMPTY); }, [key]),
  };
}
