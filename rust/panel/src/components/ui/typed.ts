import { QueryClientContext, type MutationCacheNotifyEvent } from '@tanstack/react-query';
import { useContext, useEffect, useMemo, useRef, type FormEvent, type SyntheticEvent } from 'react';

type Control = HTMLInputElement | HTMLTextAreaElement | HTMLSelectElement;

const valueOf = (el: Control) => (el instanceof HTMLInputElement && (el.type === 'checkbox' || el.type === 'radio') ? String(el.checked) : el.value);

/** The field an event came from, when it belongs to a form: a search only looks and loses nothing. */
function controlOf(event: SyntheticEvent<HTMLElement>): Control | null {
  const el = event.target;
  if (!(el instanceof HTMLInputElement || el instanceof HTMLTextAreaElement || el instanceof HTMLSelectElement)) return null;
  // A dialog opened from inside stands elsewhere on the page and guards its own fields.
  if (!el.form || !event.currentTarget.contains(el)) return null;
  return el.type === 'search' || el.getAttribute('role') === 'combobox' ? null : el;
}

/** Every open part of the page that may hold words not yet saved. */
const open = new Set<() => boolean>();
export const anyUnsaved = () => [...open].some((unsaved) => unsaved());

/** Counts this part of the page among those asked about before the page is left. */
export function useCountUnsaved(unsaved: () => boolean) {
  const latest = useRef(unsaved);
  latest.current = unsaved;
  useEffect(() => {
    const ask = () => latest.current();
    open.add(ask);
    return () => { open.delete(ask); };
  }, []);
}

/** What a person typed in the forms of one part of the page, and what of it is saved. */
class Typed {
  /** What stood in a field when they first came to it. */
  private before = new Map<Control, string>();
  private touched = new Set<Control>();
  /** The fields being saved right now, each kept out once it is typed in again. */
  private sending = new Set<Control>();
  private submitted: HTMLFormElement | null = null;
  private saving: unknown = null;

  readonly on = {
    onFocusCapture: (event: SyntheticEvent<HTMLElement>) => {
      const el = controlOf(event);
      if (!el || this.before.has(el)) return;
      // Choosing another radio changes its whole group.
      const group = el.type === 'radio' && el.name ? [...el.form!.querySelectorAll<HTMLInputElement>('input[type="radio"]')].filter((r) => r.name === el.name) : [el];
      for (const each of group) this.before.set(each, valueOf(each));
    },
    onChangeCapture: (event: FormEvent<HTMLElement>) => {
      const el = controlOf(event);
      if (!el) return;
      this.touched.add(el);
      this.sending.delete(el);
    },
    onSubmitCapture: (event: FormEvent<HTMLElement>) => {
      if (!(event.target instanceof HTMLFormElement) || !event.currentTarget.contains(event.target)) return;
      this.submitted = event.target;
      window.setTimeout(() => { this.submitted = null; }, 0);
    },
  };

  /** A form is saved when the request its submit started is answered well, and only then. */
  readonly follow = (event: MutationCacheNotifyEvent) => {
    if (event.type === 'added' && this.submitted) {
      const form = this.submitted;
      this.submitted = null;
      this.saving = event.mutation;
      this.sending = new Set([...this.touched].filter((el) => el.form === form));
    } else if (event.type === 'updated' && event.mutation === this.saving && (event.action.type === 'success' || event.action.type === 'error')) {
      const saved = event.action.type === 'success' ? [...this.sending] : [];
      this.saving = null;
      this.sending = new Set();
      for (const el of saved) this.touched.delete(el);
      // The page may empty or tidy the fields it saved; that is where the next words start.
      window.setTimeout(() => { for (const el of saved) if (!this.touched.has(el)) this.before.set(el, valueOf(el)); }, 0);
    }
  };

  readonly unsaved = () => [...this.touched].some((el) => el.isConnected && !this.sending.has(el) && valueOf(el) !== this.before.get(el));
}

/** Whether what a person typed in this part of the page would be lost if it went away. */
export function useTyped() {
  const typed = useMemo(() => new Typed(), []);
  const client = useContext(QueryClientContext);
  useEffect(() => client?.getMutationCache().subscribe(typed.follow), [client, typed]);
  useCountUnsaved(typed.unsaved);
  return typed;
}
