import { toast } from '@/components/ui';

/** What to say once a write is done: the words, or how to word this one from what was sent. */
export type Said<T> = string | ((value: T) => string);

/** Says that a write is done. The same words said again renew the one on screen, never a pile. */
export function say<T>(said: Said<T> | undefined, value: T): void {
  if (said === undefined) return;
  const words = typeof said === 'function' ? said(value) : said;
  toast.success(words, { id: words });
}
