import type { TFunction } from 'i18next';

/** The posting engine's refusal codes a person can read; any other shows as the server says it. */
const REFUSALS = [
  'lead_too_short', 'beyond_horizon', 'quiet_hours', 'cap_per_day', 'spacing', 'format_unsupported', 'media_count', 'media_type',
  'version_already_scheduled', 'post_not_there', 'post_going_out', 'area_redo_open', 'version_made_for_another_account', 'account_paused', 'channel_unavailable',
  'too_many_hashtags', 'material_kept_elsewhere',
] as const;

export function refusalWords(t: TFunction, code: string): string {
  const known = REFUSALS.find((r) => r === code);
  return known ? t(`socialAccounts.refusal.${known}`) : code;
}

/** A closed time in words: whatever else shuts the account reads as the account not being there. */
export function timeWords(t: TFunction, reason: string | undefined): string {
  return refusalWords(t, REFUSALS.find((r) => r === reason) ?? 'channel_unavailable');
}

/** The hashtags a text carries, each counted once (`jt_studio::posts::hashtag_count`). */
export const hashtagCount = (text: string) => new Set((text.match(/(?<![\p{L}\p{N}_&])#[\p{L}\p{N}_]+/gu) ?? []).map((h) => h.toLowerCase())).size;
