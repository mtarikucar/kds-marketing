import { useEffect } from 'react';
import i18n from '@/i18n/config';

type Named = { name: string; record: boolean };

/** What is open and named: the page, and on some pages the record opened in it. */
const open: Named[] = [];

function show() {
  const shown = open.filter((o) => o.record).pop() ?? open[open.length - 1];
  const app = i18n.t('app.name');
  document.title = shown ? `${shown.name} · ${app}` : app;
}

/**
 * Names the browser tab after what is open ("Prospects · Jeeta"), for as long as it is; nothing
 * while the name is not known. A `record` opened inside a page is named before the page.
 */
export function useTabTitle(name: string | null | undefined, { record = false } = {}) {
  useEffect(() => {
    if (!name) return;
    const entry = { name, record };
    open.push(entry);
    show();
    return () => {
      open.splice(open.indexOf(entry), 1);
      show();
    };
  }, [name, record]);
}
