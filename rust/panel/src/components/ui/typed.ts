import { useMemo, useRef, type FocusEvent, type FormEvent, type SyntheticEvent } from 'react';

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

/**
 * Whether what a person typed would be lost if this part of the page went away. It compares each
 * field with what stood in it when they first came to it; once the form is sent, with what was
 * sent, unless an error stands in it.
 */
export function useTyped<E extends HTMLElement>() {
  const box = useRef<E | null>(null);
  const first = useRef(new Map<Control, string>());
  const sent = useRef<Map<Control, string> | null>(null);
  return useMemo(() => ({
    on: {
      onFocusCapture: (event: FocusEvent<E>) => {
        box.current = event.currentTarget;
        const el = controlOf(event);
        if (el && !first.current.has(el)) first.current.set(el, valueOf(el));
      },
      onSubmitCapture: (event: FormEvent<E>) => {
        if (event.currentTarget.contains(event.target as Node)) sent.current = new Map([...first.current.keys()].map((el) => [el, valueOf(el)]));
      },
    },
    unsaved: () => {
      const saved = box.current?.querySelector('[role="alert"], [aria-invalid="true"]') ? null : sent.current;
      return [...first.current].some(([el, was]) => el.isConnected && valueOf(el) !== (saved?.get(el) ?? was));
    },
  }), []);
}
