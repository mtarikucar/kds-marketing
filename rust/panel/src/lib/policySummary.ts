import type { TFunction } from 'i18next';
import type { Policy } from '@/api/types';
import { formatHour, formatNumber, weekdayName } from '@/lib/format';

/** A capability's policy as plain lines: when it may act, its caps, approval, how long a verification lasts. */
export function policySummary(t: TFunction, language: string, policy: Policy, byHeartbeat = false): string[] {
  const lines: string[] = [];
  const hours = policy.active_hours;
  if (hours) {
    const days = [...hours.days]
      .sort((a, b) => a - b)
      .map((d) => weekdayName(d, language))
      .join(', ');
    lines.push(
      t('capabilities.policy.hours', {
        days,
        from: formatHour(hours.from),
        to: formatHour(hours.to),
        tz: hours.tz,
      }),
    );
  } else {
    lines.push(t('capabilities.policy.anytime'));
  }
  if (policy.daily_ops_cap !== null) {
    lines.push(t('capabilities.policy.dailyCap', { count: policy.daily_ops_cap }));
  }
  if (policy.spend_cap_minor !== null) {
    lines.push(t('capabilities.policy.spendCap', { amount: formatNumber(policy.spend_cap_minor, language) }));
  }
  if (policy.requires_human_approval) lines.push(t('capabilities.policy.humanApproval'));
  if (!byHeartbeat) {
    lines.push(
      policy.verify_max_age_days === 0
        ? t('capabilities.policy.verifyNever')
        : t('capabilities.policy.verifyAge', { days: policy.verify_max_age_days }),
    );
  }
  return lines;
}
