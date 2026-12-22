import type { TFunction } from 'i18next';
import type { CallView } from '@/api/calls';

/** The failures a person can act on, by what the line said; the rest by the kind of error. */
const SAID = [
  { pattern: /trunk is not set/i, key: 'noNumber' },
  // Both legs of a linkup go outside, so it is never the rep's own extension that is missing.
  { pattern: /linkup: no registration/i, key: 'notStarted' },
  { pattern: /no registration/i, key: 'notRegistered' },
  { pattern: /was not started/i, key: 'notStarted' },
] as const;
const KINDS = ['auth', 'permission', 'throttle', 'transient', 'unknown'] as const;

/**
 * Why a call never left, or `null` when it did: the server accepts the request and answers with a
 * call that is already over when the line refused it (`end_cause.detail` is `kind: provider: reason`).
 */
export function callFailure(t: TFunction, call: CallView): string | null {
  if (call.state !== 'ended' || call.end_cause?.cause !== 'failed') return null;
  return failureText(t, call.end_cause.detail);
}

/** The failure line in words; a reason nobody has translated is shown as the line gave it. */
export function failureText(t: TFunction, detail: string | undefined): string {
  const line = detail?.trim() ?? '';
  const said = SAID.find(({ pattern }) => pattern.test(line));
  if (said) return t(`calls.failures.${said.key}`);
  const [kind = '', ...rest] = line.split(': ');
  const known = KINDS.find((k) => k === kind);
  if (known) return t(`calls.failures.${known}`);
  return (kind === 'permanent' ? rest.slice(1).join(': ') : line) || t('calls.causes.failed');
}
