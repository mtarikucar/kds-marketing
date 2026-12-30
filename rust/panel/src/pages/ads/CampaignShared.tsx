import { useMutation, useQueryClient } from '@tanstack/react-query';
import { useTranslation } from 'react-i18next';
import { Link } from 'react-router-dom';
import { ClosedNote } from '@/components/ClosedNote';
import { Badge, LeadNumbers, Progress } from '@/components/ui';
import { isApiError } from '@/api/client';
import type { AdsPlatform, BudgetRoom, Campaign, CampaignDetail, CampaignRow, Platform } from '@/api/ads';
import { useSession } from '@/auth/useSession';
import { ErrorCallout } from '@/components/ErrorCallout';
import { formatMoney, formatNumber } from '@/lib/format';
import { say, wordsOf, type Said } from '@/lib/said';

export const isClosed = (c: CampaignRow) => ['ended', 'expired', 'declined'].includes(c.state.state);
export const PLATFORM_NAMES: Record<Platform, string> = {
  facebook: 'Facebook',
  instagram: 'Instagram',
  google: 'Google',
  linkedin: 'LinkedIn',
  tiktok: 'TikTok',
  x: 'X',
};
/** The platforms the ad accounts are of. */
export const AD_PLATFORM_NAMES: Record<AdsPlatform, string> = { meta: 'Meta', google: 'Google', linkedin: 'LinkedIn', tiktok: 'TikTok', x: 'X' };
/** The ad platforms a campaign can run on, by the capability kind of their ad accounts. */
export const AD_ACCOUNT_KINDS: Record<string, string> = {
  meta_ads: 'Meta',
  google_ads: 'Google',
  linkedin_ads: 'LinkedIn',
  tiktok_ads: 'TikTok',
  x_ads: 'X',
};
/**
 * How often the server reads a running X campaign, in minutes (`watch_minutes` of X's row in
 * `jt_app::usecases::ads::platform`): what the notice says where an X ads account is chosen,
 * before there is a campaign whose own rules could say it.
 */
export const X_WATCH_MINUTES = 15;
/**
 * Says that a platform does not itself stop at a campaign's total budget (its rules'
 * `hard_budget_cap` is false): Jeeta reads the campaign every `minutes` and pauses it once the
 * budget is reached, so a little more than the budget can be spent.
 */
export function NoHardCapNotice({ platform, minutes }: { platform: string; minutes: number }) {
  const { t } = useTranslation();
  return (
    <p className="border-s-2 border-border ps-3 text-xs text-muted-foreground">
      {t('adCampaigns.noHardCap', { platform, minutes })}
    </p>
  );
}
/**
 * LinkedIn's own rule for a tool that sets an ad's audience on its platform: the tool shows this
 * notice wherever that audience is chosen or shown
 * (learn.microsoft.com/en-us/linkedin/marketing/integrations/ads/advertising-targeting/ads-targeting).
 */
export function LinkedinTargetingNotice() {
  const { t } = useTranslation();
  return (
    <p className="border-s-2 border-border ps-3 text-xs text-muted-foreground">
      {t('adCampaigns.linkedinTargeting')}{' '}
      <a
        className="underline"
        href="https://www.linkedin.com/help/lms/answer/86856"
        target="_blank"
        rel="noreferrer noopener"
      >
        {t('adCampaigns.linkedinTargetingMore')}
      </a>
    </p>
  );
}
/** Where a planned campaign runs: Meta's surfaces of its placements, or its other platform. */
export function platforms(c: CampaignRow): Platform[] {
  if (!c.plan) return [];
  if (c.built && c.built.platform !== 'meta') return [c.built.platform];
  if (c.plan.placements === 'automatic') return ['facebook', 'instagram'];
  const named = c.plan.placements.platforms;
  // TikTok's and LinkedIn's own networks are theirs: the list names the platform.
  if (named.some((p) => p === 'tiktok' || p === 'pangle' || p === 'global_app_bundle')) {
    return ['tiktok'];
  }
  if (named.some((p) => p === 'linkedin' || p === 'linkedin_audience_network')) return ['linkedin'];
  const google = ['youtube_in_stream', 'youtube_in_feed', 'youtube_shorts', 'discover', 'gmail', 'display', 'maps'];
  if (named.some((p) => google.includes(p))) return ['google'];
  // Messenger, Audience Network and Threads are Meta's too: the list names its two main surfaces.
  const meta = named.filter((p): p is 'facebook' | 'instagram' => p === 'facebook' || p === 'instagram');
  return meta.length ? meta : ['facebook'];
}
export function useAdsKey() {
  return ['ads', useSession().data?.current_workspace] as const;
}
export function useCampaignMutation<T = void>(
  fn: (input: T) => Promise<Campaign>,
  done?: (c: Campaign) => void,
  said?: Said<T, Campaign>,
) {
  const client = useQueryClient();
  const key = useAdsKey();
  return useMutation({
    mutationFn: fn,
    onSuccess: async (campaign, input) => {
      client.setQueryData<CampaignDetail>([...key, 'campaign', campaign.id], (old) =>
        old ? { ...old, campaign } : undefined,
      );
      done?.(campaign);
      say(wordsOf(said, campaign, input));
      await Promise.all([
        client.invalidateQueries({ queryKey: key }),
        client.invalidateQueries({ queryKey: ['budget'] }),
        client.invalidateQueries({ queryKey: ['budget-items'] }),
        client.invalidateQueries({ queryKey: ['work'] }),
        client.invalidateQueries({ queryKey: ['home', 'pending'] }),
      ]);
    },
  });
}
/**
 * The refusals of `jt_app::usecases::ads` a person can act on, by `details.reason`. The three
 * money limits carry what is left under that limit in `details.left`.
 */
const REFUSALS = [
  'no_general_ad_budget',
  'no_paid_lane',
  'spend_stopped',
  'above_general_budget',
  'above_strategy_cap',
  'above_rules_cap',
  'above_account_cap',
  'already_built',
  'stopped_by_budget',
  'not_running',
  'not_stopped',
  'not_a_proposal',
  'proposal_expired',
] as const;
const knownRefusal = (reason: unknown) => REFUSALS.find((r) => r === reason);
/** A refusal in words, with the way to what decides it: the budget, or the rules. */
function Refusal({ reason, left, currency }: { reason: (typeof REFUSALS)[number]; left?: number; currency: string }) {
  const { t } = useTranslation();
  // The ad budget's ceiling is the owner's Kurallar (design 2026-11-19 §4.6.2): changed there.
  const rules = reason === 'no_paid_lane' || reason === 'above_strategy_cap' || reason === 'above_rules_cap';
  const budget = reason === 'no_general_ad_budget' || reason === 'above_general_budget' || reason === 'spend_stopped';
  const link = 'font-medium underline underline-offset-4';
  return (
    <>
      {t(`adCampaigns.errors.${reason}`, { amount: left === undefined ? '—' : formatMoney(left, currency) })}
      {rules && <> <Link className={link} to="/knowledge#kurallar">{t('adCampaigns.errors.rulesLink')}</Link></>}
      {budget && <> <Link className={link} to="/budget">{t('adCampaigns.viewBudget')}</Link></>}
    </>
  );
}
/** What the budget would refuse a campaign with, shown before anyone presses. */
export function NoRoom({ room, currency }: { room: BudgetRoom; currency: string }) {
  const { t } = useTranslation();
  const reason = knownRefusal(room.reason);
  return (
    <ClosedNote className="items-start [&>svg]:mt-0.5">
      <span>{reason ? <Refusal reason={reason} left={room.left} currency={room.currency ?? currency} /> : t(room.reason === 'strategy_required' ? 'errors.STRATEGY_REQUIRED' : 'errors.CONFLICT')}</span>
    </ClosedNote>
  );
}
export function CampaignError({ error, currency }: { error: unknown; currency: string }) {
  const { t } = useTranslation();
  // An end the chosen ad account's platform does not run a campaign for.
  if (isApiError(error) && error.details.reason === 'duration_not_supported') {
    return (
      <p role="alert" className="text-sm text-danger">
        {t('adCampaigns.errors.duration_not_supported', {
          hours: typeof error.details.least_hours === 'number' ? error.details.least_hours : '—',
          days: typeof error.details.most_days === 'number' ? error.details.most_days : '—',
        })}
      </p>
    );
  }
  const reason = isApiError(error) ? knownRefusal(error.details.reason) : undefined;
  if (isApiError(error) && reason) {
    return (
      <p role="alert" className="text-sm text-danger">
        <Refusal reason={reason} left={typeof error.details.left === 'number' ? error.details.left : undefined} currency={currency} />
      </p>
    );
  }
  return <ErrorCallout error={error} />;
}
/**
 * What open campaigns still hold of the general ad budget, as the server counts it
 * (`AdCampaign::committed_minor`): a proposal holds nothing, every other open campaign holds
 * what it has not spent yet.
 */
export function heldByCampaigns(campaigns: CampaignRow[], currency: string) {
  return campaigns
    .filter((c) => c.currency === currency && !isClosed(c) && c.state.state !== 'proposed')
    .reduce((sum, c) => sum + Math.max(0, c.budget_minor - c.totals.spent_minor), 0);
}
/** A campaign's end, when given, is 24 hours to 90 days after its start (the server's rule). */
export function validEnd(start: string, end: string) {
  const run = Date.parse(end) - Date.parse(start);
  return run >= 24 * 60 * 60 * 1000 && run <= 90 * 24 * 60 * 60 * 1000;
}
const STATE_TONE: Partial<Record<Campaign['state']['state'], 'success' | 'danger' | 'warning' | 'neutral'>> = {
  live: 'success', held: 'danger', proposed: 'warning', paused: 'warning', ended: 'neutral', expired: 'neutral', declined: 'neutral',
};
export function CampaignState({ campaign: c }: { campaign: CampaignRow }) {
  const { t } = useTranslation();
  return <Badge tone={STATE_TONE[c.state.state] ?? 'info'}>{t(`adCampaigns.states.${c.state.state}`)}</Badge>;
}
/** What the campaign brought and what it cost: `lead` where it is the page's own subject, else a line of a list. */
export function CampaignNumbers({ campaign: c, lead }: { campaign: CampaignRow; lead?: boolean }) {
  const { t } = useTranslation();
  const result = c.totals.results;
  const measured = result !== null && c.totals.result_kind;
  const count = (n: number | null) => (n === null ? '—' : formatNumber(n));
  const results = measured ? t(`adCampaigns.${c.totals.result_kind!}`, { n: formatNumber(result) }) : t('adCampaigns.unmeasured');
  const cost = result !== null && result > 0 ? formatMoney(c.totals.spent_minor / result, c.currency) : '—';
  const bar = <Progress aria-label={t('adCampaigns.spentBudget')} className="mt-1.5 h-1.5" value={Math.round((Math.min(c.totals.spent_minor, c.budget_minor) / Math.max(1, c.budget_minor)) * 100)} />;
  const money = <>{formatMoney(c.totals.spent_minor, c.currency)} / {formatMoney(c.budget_minor, c.currency)}</>;
  if (lead) {
    const { impressions, clicks } = c.totals;
    return (
      <LeadNumbers items={[
        { label: t('adCampaigns.results'), value: results },
        { label: t('adCampaigns.cost'), value: cost },
        { label: t('adCampaigns.spentBudget'), value: money, under: bar },
        { label: t('adCampaigns.impressions'), value: count(impressions) },
        { label: t('adCampaigns.clicks'), value: count(clicks) },
        { label: t('adCampaigns.ctr'), value: impressions && clicks !== null ? `${formatNumber(Math.round((clicks / impressions) * 10000) / 100)}%` : '—' },
      ]} />
    );
  }
  return (
    <dl className="grid min-w-0 gap-3 sm:grid-cols-3">
      <div>
        <dt className="text-xs text-muted-foreground">{t('adCampaigns.results')}</dt>
        <dd className={measured ? 'font-medium' : 'text-sm text-muted-foreground'}>{results}</dd>
      </div>
      <div>
        <dt className="text-xs text-muted-foreground">{t('adCampaigns.cost')}</dt>
        <dd className="text-sm tabular-nums">{cost}</dd>
      </div>
      <div>
        <dt className="text-xs text-muted-foreground">{t('adCampaigns.spentBudget')}</dt>
        <dd className="text-sm tabular-nums">{money}{bar}</dd>
      </div>
    </dl>
  );
}
/** datetime-local controls use local wall time; the transport always uses RFC3339. */
export function localDateTime(iso: string | null) {
  if (!iso) return '';
  const date = new Date(iso);
  return new Date(date.getTime() - date.getTimezoneOffset() * 60000).toISOString().slice(0, 16);
}
