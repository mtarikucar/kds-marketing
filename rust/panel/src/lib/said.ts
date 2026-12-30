import { useTranslation } from 'react-i18next';
import { toast } from '@/components/ui';
import { errorMessage } from '@/lib/errors';

/** What to say once a write is done: the words, or how to word this one from what came back. */
export type Said<T, R = unknown> = string | ((result: R, value: T) => string);

/** Says that a write is done. The same words said again renew the one on screen, never a pile. */
export function say(words: string | undefined): void {
  if (words !== undefined) toast.success(words, { id: words });
}
export const wordsOf = <T, R>(said: Said<T, R> | undefined, result: R, value: T) =>
  typeof said === 'function' ? said(result, value) : said;

/**
 * What to say when something was taken away at one press: the way back stands in the message. The
 * message outlives the screen, so a way back that fails says so there too.
 */
export function useSayRemoved() {
  const { t } = useTranslation();
  return (name: string, undo: () => Promise<unknown>) =>
    toast.success(t('said.removed', { name }), {
      action: { label: t('said.undo'), onClick: () => void undo().then(() => say(t('said.putBack', { name })), (err) => toast.error(errorMessage(t, err))) },
    });
}

/** `item` where it stood before, in the list as it is by now: the order of a list can decide. */
export function putBack<T extends { key: string }>(list: T[], item: T, at: number): T[] {
  const others = list.filter((x) => x.key !== item.key);
  return [...others.slice(0, at), item, ...others.slice(at)];
}
