import { useQuery } from '@tanstack/react-query';
import { useTranslation } from 'react-i18next';
import type { TFunction } from 'i18next';
import { checkCall, REFUSAL_REASONS, type PurposeCheck } from '@/api/calls';
import { isApiError } from '@/api/client';
import { ClosedNote } from '@/components/ClosedNote';
import { formatWhen } from '@/lib/format';
import { useSettled } from '@/lib/useSettled';

/** Digits enough to be a whole phone number, with nothing but a number's own signs around them. */
const wholeNumber = (value: string) => /^[+\d\s()-]+$/.test(value) && value.replace(/\D/g, '').length >= 10;

/**
 * What a call to `target` would be refused with, known before it is placed: `closed` finds the
 * refused check of a purpose, `stranger` says nobody holds the number typed. While the answer is
 * on its way, or if it does not come, nothing is held back: the server checks again at the call.
 */
export function useCallCheck(target: { personId?: string; phone?: string; lineId?: string; queueItem?: string }, enabled = true) {
  const phone = target.personId ? undefined : target.phone?.trim();
  const asked = { person_id: target.personId, phone, capability_id: target.lineId, queue_item: target.queueItem };
  const settled = useSettled(asked);
  const ready = JSON.stringify(settled) === JSON.stringify(asked);
  const ask = enabled && ready && (!!target.personId || (!!phone && wholeNumber(phone)));
  // Under the calls, so a placed call asks again.
  const check = useQuery({ queryKey: ['calls', 'check', settled], queryFn: () => checkCall(settled), enabled: ask, retry: false, refetchInterval: 60_000 });
  const purposes = ask && !check.isError ? (check.data?.purposes ?? []) : [];
  return {
    closed: (purpose: string): PurposeCheck | undefined => purposes.find((p) => p.purpose === purpose && !p.open),
    /** The same thing stops every call to this person. */
    shut: purposes.length > 0 && purposes.every((p) => !p.open && p.reason === purposes[0].reason) ? purposes[0] : null,
    stranger: ask && !target.personId && isApiError(check.error) && check.error.code === 'NOT_FOUND',
  };
}

/** Why a call is closed, in a few words, and from when it is open again. */
export function closedText(t: TFunction, check: PurposeCheck): string {
  if (check.from) return t('calls.place.from', { at: formatWhen(check.from) });
  const known = REFUSAL_REASONS.find((r) => r === check.reason);
  return known ? t(`calls.refusals.${known}`) : t('calls.place.closed');
}

export function CallClosed({ check }: { check: PurposeCheck }) {
  const { t } = useTranslation();
  return (
    <ClosedNote><span className="block first-letter:uppercase">{closedText(t, check)}</span></ClosedNote>
  );
}
