import { useState, type ReactNode } from 'react';
import { useQuery } from '@tanstack/react-query';
import { useTranslation } from 'react-i18next';
import { Link } from 'react-router-dom';
import { ArrowLeft } from 'lucide-react';
import {
  adPreview,
  getCampaign,
  type AdDay,
  type Campaign,
  type CampaignDetail,
  type Placement,
  PLACEMENTS,
} from '@/api/ads';
import { OwnFields } from '@/components/OwnFields';
import { QueryState } from '@/components/QueryState';
import { Button, Lead, SideScroll } from '@/components/ui';
import { formatDateTime, formatMoney, formatNumber } from '@/lib/format';
import { useTabTitle } from '@/lib/tabTitle';
import { MaterialPreview } from '../materials/MaterialsShared';
import { inputClass } from '../StudioShared';
import {
  AD_ACCOUNT_KINDS,
  CampaignNumbers,
  CampaignState,
  isClosed,
  LinkedinTargetingNotice,
  NoHardCapNotice,
  useAdsKey,
} from './CampaignShared';
import { AdSigns } from './AdSigns';
import { useAdsCopy } from './words';
import { CampaignControls } from './CampaignControls';

function AdsPreview({ data }: { data: CampaignDetail }) {
  const { t } = useTranslation();
  const key = useAdsKey();
  const [index, setIndex] = useState(0);
  const [placement, setPlacement] = useState<Placement>('facebook_feed');
  const ad = data.campaign.plan?.ads[index];
  // Only some ad platforms show how an ad will look; elsewhere the plan's own texts are shown.
  const previews =
    data.platforms.find((p) => p.platform === (data.campaign.built?.platform ?? 'meta'))?.preview ?? true;
  const preview = useQuery({
    queryKey: [...key, 'preview', data.campaign.id, data.campaign.revision, index, placement],
    queryFn: () => adPreview(data.campaign.id, index, placement),
    enabled: Boolean(ad) && previews,
    retry: false,
    staleTime: 23 * 60 * 60 * 1000,
  });
  if (!ad)
    return <p>{t(isClosed(data.campaign) ? 'adCampaigns.noPlanClosed' : 'adCampaigns.noPlan')}</p>;
  const material = data.materials.find((m) => ad.material_ids?.includes(m.id) && !m.erased_at);
  const materialOf = (id: string) => data.materials.find((m) => m.id === id && !m.erased_at);
  const format = ad.format ?? 'image';
  // Meta's further places are offered only for a Meta campaign.
  const meta = (data.campaign.built?.platform ?? 'meta') === 'meta';
  const offered = meta ? PLACEMENTS : PLACEMENTS.slice(0, 4);
  const built = data.campaign.built?.ads.find((a) => a.index === index);
  return (
    <section className="min-w-0 space-y-4" aria-label={t('adCampaigns.ads')}>
      <div className="flex flex-wrap gap-2">
        {data.campaign.plan?.ads.map((a, i) => (
          <Button
            key={i}
            variant={i === index ? 'secondary' : 'ghost'}
            aria-pressed={i === index}
            className="h-auto min-h-9 whitespace-normal py-2 break-words"
            onClick={() => setIndex(i)}
          >
            {a.name || t('adCampaigns.adNumber', { n: i + 1 })}
          </Button>
        ))}
      </div>
      {previews && (
        <label className="block text-sm">
          {t('adCampaigns.placement')}
          <select
            className={`${inputClass} mt-1`}
            value={placement}
            onChange={(e) => setPlacement(e.target.value as Placement)}
          >
            {offered.map((p) => (
              <option key={p} value={p}>
                {t(`adCampaigns.placements.${p}`)}
              </option>
            ))}
          </select>
        </label>
      )}
      {preview.data?.html ? (
        <iframe
          title={ad.name || t('adCampaigns.adNumber', { n: index + 1 })}
          srcDoc={preview.data.html}
          sandbox="allow-scripts"
          referrerPolicy="no-referrer"
          className="h-[540px] w-full min-w-0 max-w-full rounded-lg border border-border bg-white"
        />
      ) : (
        <article className="mx-auto max-w-lg space-y-3 rounded-lg border border-border bg-surface p-4">
          <p className="text-xs text-muted-foreground" role="status">
            {!previews
              ? t('adCampaigns.noPreview')
              : preview.isLoading
                ? t('common.loading')
                : t('adCampaigns.fallback')}
          </p>
          {format !== 'image' && (
            <p className="text-xs font-medium">{t(`adCampaigns.formats.${format}`)}</p>
          )}
          {material && <MaterialPreview material={material} controls />}
          {format === 'existing_post' && ad.source_post && (
            <p className="break-words text-sm">
              {t('adCampaigns.existingPost', { id: ad.source_post.post_id })}
            </p>
          )}
          {format === 'carousel' && Boolean(ad.cards?.length) && (
            <SideScroll label={t('adCampaigns.cards')} className="min-w-0 pb-2"><ol className="flex gap-3" aria-label={t('adCampaigns.cards')}>
              {ad.cards?.map((card, i) => {
                const m = materialOf(card.material_id);
                return (
                  <li key={i} className="w-48 shrink-0 space-y-1 rounded border border-border p-2">
                    {m && <MaterialPreview material={m} controls />}
                    <p className="break-words text-sm font-medium">{card.headline}</p>
                    {card.description && <p className="break-words text-xs">{card.description}</p>}
                    {card.url && <p className="break-all text-xs text-muted-foreground">{card.url}</p>}
                  </li>
                );
              })}
            </ol></SideScroll>
          )}
          {ad.primary_text && <p className="whitespace-pre-wrap break-words">{ad.primary_text}</p>}
          {ad.business_name && (
            <p className="text-sm">
              <span className="font-medium">{t('adCampaigns.businessName')}:</span> {ad.business_name}
            </p>
          )}
          {ad.headline && <h3 className="break-words font-medium">{ad.headline}</h3>}
          {ad.description && <p className="break-words text-sm">{ad.description}</p>}
          {Boolean(ad.headlines?.length) && (
            <div className="space-y-1">
              <h3 className="text-sm font-medium">{t('adCampaigns.headlines')}</h3>
              <ul className="list-disc space-y-1 ps-5">
                {ad.headlines?.map((text, i) => (
                  <li key={i} className="break-words">
                    {text}
                  </li>
                ))}
              </ul>
            </div>
          )}
          {Boolean(ad.long_headlines?.length) && (
            <div className="space-y-1">
              <h3 className="text-sm font-medium">{t('adCampaigns.longHeadlines')}</h3>
              <ul className="list-disc space-y-1 ps-5">
                {ad.long_headlines?.map((text, i) => (
                  <li key={i} className="break-words">
                    {text}
                  </li>
                ))}
              </ul>
            </div>
          )}
          {Boolean(ad.descriptions?.length) && (
            <div className="space-y-1">
              <h3 className="text-sm font-medium">{t('adCampaigns.descriptions')}</h3>
              <ul className="list-disc space-y-1 ps-5 text-sm">
                {ad.descriptions?.map((text, i) => (
                  <li key={i} className="break-words">
                    {text}
                  </li>
                ))}
              </ul>
            </div>
          )}
          {ad.call_to_action && (
            <span className="inline-block rounded border border-border px-3 py-2 text-sm">
              {t(`adCampaigns.cta.${ad.call_to_action}`, { defaultValue: ad.call_to_action })}
            </span>
          )}
        </article>
      )}
      {built && (
        <p className="text-sm">
          {ad.name || t('adCampaigns.adNumber', { n: index + 1 })}
          {': '}
          {t(`adCampaigns.adStates.${built.status}`)}
          {built.feedback && <span className="mt-1 block break-words">{built.feedback}</span>}
        </p>
      )}
    </section>
  );
}
/** One part of the page under its lead: its name, and what it holds on one surface. */
function Part({ title, children }: { title: string; children: ReactNode }) {
  return (
    <section className="min-w-0 rounded-xl border border-border bg-surface p-5">
      <h3 className="mb-4 text-sm font-semibold">{title}</h3>
      {children}
    </section>
  );
}
/** One line of the plan: what it is, quietly, and what was chosen. */
function Fact({ label, children }: { label: string; children: ReactNode }) {
  return (
    <div className="grid gap-x-4 gap-y-0.5 py-2.5 sm:grid-cols-[9rem_minmax(0,1fr)]">
      <dt className="text-muted-foreground">{label}</dt>
      <dd className="min-w-0 break-words [overflow-wrap:anywhere]">{children}</dd>
    </div>
  );
}
/** How far back the agent's changes are read before the rest is asked for. */
const MOVES = 5;
function Moves({ campaign: c }: { campaign: Campaign }) {
  const { t } = useTranslation();
  const [all, setAll] = useState(false);
  const moves = [...c.moves].sort((a, b) => Date.parse(b.at) - Date.parse(a.at));
  return (
    <Part title={t('adCampaigns.moves')}>
      {!moves.length && <p className="text-sm text-muted-foreground">{t('adCampaigns.noMoves')}</p>}
      <ol className="-my-3 divide-y divide-border">
        {(all ? moves : moves.slice(0, MOVES)).map((move, i) => (
          <li key={i} className="py-3 text-sm">
            <p className="break-words font-medium">{move.reason}</p>
            {move.detail && <p className="break-words text-muted-foreground">{move.detail}</p>}
            <p className="mt-0.5 text-caption text-muted-foreground">
              {t(`adCampaigns.${move.kind}`)}
              {move.ad !== null && ` · ${t('adCampaigns.adNumber', { n: move.ad + 1 })}`} ·{' '}
              {t(`adCampaigns.${move.outcome}`)} ·{' '}
              <time dateTime={move.at}>{formatDateTime(move.at)}</time>
            </p>
          </li>
        ))}
      </ol>
      {!all && moves.length > MOVES && (
        <Button variant="ghost" size="sm" className="mt-3" onClick={() => setAll(true)}>
          {t('adCampaigns.allMoves', { count: moves.length })}
        </Button>
      )}
    </Part>
  );
}
function DailyResults({ data }: { data: CampaignDetail }) {
  const { t } = useTranslation();
  // A day's sum of a number is missing while no ad of the day has that number: never zero.
  const add = (a: number | null, b: number | null) => (a === null ? b : b === null ? a : a + b);
  const shown = (n: number | null) => (n === null ? '—' : formatNumber(n));
  const days = new Map<string, Omit<AdDay, 'ad'>>();
  for (const day of data.days) {
    const old = days.get(day.day) ?? { day: day.day, spent_minor: null, impressions: null, clicks: null, results: null };
    days.set(day.day, {
      day: day.day,
      spent_minor: add(old.spent_minor, day.spent_minor),
      impressions: add(old.impressions, day.impressions),
      clicks: add(old.clicks, day.clicks),
      results: add(old.results, day.results),
    });
  }
  return (
    <Part title={t('adCampaigns.days')}>
      {!days.size && <p className="text-sm text-muted-foreground">{t('adCampaigns.noDays')}</p>}
      <ul className="-my-3 divide-y divide-border">
        {[...days.values()]
          .sort((a, b) => b.day.localeCompare(a.day))
          .map((day) => (
            <li key={day.day} className="grid grid-cols-[minmax(0,1fr)_auto] gap-x-4 gap-y-0.5 py-3 text-sm">
              <p className="font-medium">
                {data.campaign.totals.result_kind
                  ? t(`adCampaigns.${data.campaign.totals.result_kind}`, {
                      n: shown(day.results),
                    })
                  : `${t('adCampaigns.results')}: ${shown(day.results)}`}
              </p>
              <p className="text-end tabular-nums">
                <span className="sr-only">{t('adCampaigns.spent')}: </span>
                {day.spent_minor === null ? '—' : formatMoney(day.spent_minor, data.campaign.currency)}
              </p>
              <p className="text-caption text-muted-foreground">
                {t('adCampaigns.impressions')}: {shown(day.impressions)} ·{' '}
                {t('adCampaigns.clicks')}: {shown(day.clicks)}
              </p>
              <time dateTime={day.day} className="text-end text-caption text-muted-foreground">
                {new Intl.DateTimeFormat('en-GB', { dateStyle: 'medium' }).format(
                  new Date(`${day.day}T12:00:00`),
                )}
              </time>
            </li>
          ))}
      </ul>
    </Part>
  );
}
/**
 * Why the campaign is where it is, in the panel's words: who stopped it and why, why it ended,
 * why the agent could not go on. A person's or an agent's reason and the ad platform's own
 * answer are shown as written; the server's own codes are translated.
 */
function StateNote({ campaign: c }: { campaign: Campaign }) {
  const { t } = useTranslation();
  const state = c.state.state;
  if (state === 'ended' && c.ended)
    return (
      <>
        <p className="text-sm">{t(`adCampaigns.endReasons.${c.ended.reason}`)}</p>
        {c.state.note === 'provider_still_running' && (
          <p className="border-s-2 border-warning bg-warning-subtle p-3 text-sm">
            {t('adCampaigns.notes.provider_still_running')}
          </p>
        )}
      </>
    );
  if (state === 'paused' && c.stop) {
    const code = (['spend_stopped', 'budget_exhausted', 'module_removed', 'workspace_inactive'] as const).find(
      (r) => r === c.stop?.reason,
    );
    return (
      <p className="break-words text-sm">
        {t(`adCampaigns.stoppedBy.${c.stop.by}`)}
        {c.stop.by !== 'rule' && ': '}
        {c.stop.by === 'rule' ? null : c.stop.by === 'budget' && code ? t(`adCampaigns.notes.${code}`) : c.stop.reason}
      </p>
    );
  }
  if (!c.state.note) return null;
  return (
    <p className="break-words text-sm">
      {c.state.note === 'plan_refused' ? t('adCampaigns.notes.plan_refused') : c.state.note}
    </p>
  );
}
/** The findings a person can do something about; any other is the agent's to fix. */
const PERSON_FINDINGS = [
  'not_a_usable_ad_account',
  'credential_scope_missing',
  'capability_unavailable',
  'access_expired',
  'account_unreadable',
  'not_the_campaigns_account',
  'currency_mismatch',
  'below_the_accounts_minimum',
  'eu_targeting_needs_payer',
  'special_category_not_supported',
  'duration_not_supported',
] as const;
/** Why the agent's last plan was turned down, while the campaign still has no plan. */
function PlanRefusal({ campaign: c }: { campaign: Campaign }) {
  const { t } = useTranslation();
  if (c.plan || isClosed(c) || !c.refusal?.length) return null;
  return (
    <section className="space-y-2 border-s-2 border-warning bg-warning-subtle p-3 text-sm">
      <h3 className="font-medium">{t('adCampaigns.refusalTitle', { n: c.refused })}</h3>
      <ul className="list-disc space-y-1 ps-5">
        {c.refusal.map((f, i) => {
          const known = PERSON_FINDINGS.find((r) => r === f.reason);
          return (
            <li key={i} className="break-words">
              {known
                ? t(`adCampaigns.findings.${known}`, {
                    amount:
                      typeof f.least === 'number' ? formatMoney(f.least, c.currency) : '—',
                    account: f.account_currency ?? '—',
                    budget: f.budget_currency ?? '—',
                    needs: f.needs?.join(', ') ?? '—',
                    hours: f.least_hours ?? '—',
                    days: f.most_days ?? '—',
                  })
                : t('adCampaigns.findings.other', { field: f.field })}
            </li>
          );
        })}
      </ul>
    </section>
  );
}
export function CampaignPage({ id, manage }: { id: string; manage: boolean }) {
  const copy = useAdsCopy();
  const { t } = useTranslation();
  const key = useAdsKey();
  const detail = useQuery({
    queryKey: [...key, 'campaign', id],
    queryFn: () => getCampaign(id),
    refetchInterval: 60_000,
  });
  const data = detail.data;
  const c = data?.campaign;
  useTabTitle(c && (c.title || c.goal), { record: true });
  // The rules of the platform the campaign was built on (none before it has a plan).
  const rules = data?.platforms.find((p) => p.platform === c?.built?.platform);
  const plan = c?.plan;
  return (
    <div className="min-w-0 space-y-6">
      <Link className="tap inline-flex min-h-6 items-center gap-1 rounded text-caption font-medium text-muted-foreground hover:text-foreground hover:underline focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring" to="/ads">
        <ArrowLeft className="h-3.5 w-3.5" aria-hidden="true" />
        {t('adCampaigns.back')}
      </Link>
      <QueryState query={detail} keepOnError>
        {c && data && (
          <>
            <Lead
              title={c.title || c.goal}
              state={<CampaignState campaign={c} />}
              line={
                <>
                  {c.title && c.title !== c.goal && <p className="break-words">{c.goal}</p>}
                  <p>
                    {t('adCampaigns.starts', { at: formatDateTime(c.start_at) })}
                    {(c.end_at || c.plan?.end_at) &&
                      ` — ${formatDateTime(c.end_at || c.plan?.end_at)}`}
                  </p>
                </>
              }
              action={<CampaignControls campaign={c} manage={manage} room={data?.room} />}
            >
              <StateNote campaign={c} />
              {c.state.state === 'proposed' ? (
                <p className="border-t border-border pt-5 text-base font-medium">
                  {t('adCampaigns.proposalCost', {
                    amount: formatMoney(c.budget_minor, c.currency),
                  })}
                </p>
              ) : (
                <CampaignNumbers campaign={c} lead />
              )}
              {c.state.state === 'expired' && <p className="text-sm">{t('adCampaigns.expired')}</p>}
              <PlanRefusal campaign={c} />
              <AdSigns campaign={c} />
              {rules && !rules.hard_budget_cap && (
                <NoHardCapNotice
                  platform={AD_ACCOUNT_KINDS[rules.account_kind] ?? rules.platform}
                  minutes={rules.watch_minutes}
                />
              )}
            </Lead>
            <div className="grid min-w-0 items-start gap-6 xl:grid-cols-2">
              <div className="min-w-0 space-y-6">
                <DailyResults data={data} />
                <Moves campaign={c} />
                <OwnFields module="ads" record={c.id} />
              </div>
              <div className="min-w-0 space-y-6">
                <Part title={t('adCampaigns.ads')}>
                  <AdsPreview data={data} />
                </Part>
                {plan && (
                  <Part title={t('adCampaigns.audience')}>
                    <p className="break-words text-sm font-medium">{plan.audience_summary}</p>
                    <p className="mt-0.5 break-words text-sm text-muted-foreground">{plan.summary}</p>
                    {c.built?.platform === 'linkedin' && <LinkedinTargetingNotice />}
                    <dl className="mt-3 divide-y divide-border border-t border-border text-sm">
                      <Fact label={t('adCampaigns.destination')}>
                        {plan.destination.kind === 'website'
                          ? plan.destination.url
                          : plan.destination.kind === 'lead_form'
                            ? t('adCampaigns.leadDestination', { name: plan.destination.name })
                            : plan.destination.kind === 'messages'
                              ? t('adCampaigns.messagesDestination', {
                                  apps: plan.destination.apps
                                    .map((a) => t(`adCampaigns.messageApps.${a}`))
                                    .join(', '),
                                })
                              : t('adCampaigns.noDestination')}
                      </Fact>
                      <Fact label={t('adCampaigns.resultGoal')}>{t(`adCampaigns.resultKinds.${plan.result}`)}</Fact>
                      {plan.stop_rule && (
                        <Fact label={copy.rule}>
                          {copy.ruleSays(
                            formatMoney(plan.stop_rule.after_spend_minor, c.currency),
                            formatMoney(plan.stop_rule.max_cost_per_result_minor, c.currency),
                          )}
                        </Fact>
                      )}
                      {plan.placements !== 'automatic' && Boolean(plan.placements.positions?.length) && (
                        <Fact label={t('adCampaigns.positions')}>
                          {plan.placements.positions
                            ?.map((p) => t(`adCampaigns.positionNames.${p}`, { defaultValue: p }))
                            .join(' · ')}
                        </Fact>
                      )}
                      {Boolean(plan.schedule?.length) && (
                        <Fact label={t('adCampaigns.schedule')}>
                          <ul>
                            {plan.schedule?.map((h, i) => (
                              <li key={i}>
                                {h.days.map((d) => t(`adCampaigns.weekdays.${String(d) as "0" | "1" | "2" | "3" | "4" | "5" | "6"}`)).join(', ')}{' '}
                                {String(h.start_minute / 60).padStart(2, '0')}:00–
                                {String(h.end_minute / 60).padStart(2, '0')}:00
                              </li>
                            ))}
                          </ul>
                        </Fact>
                      )}
                      {Boolean(plan.keywords?.length) && (
                        <Fact label={t('adCampaigns.keywords')}>{plan.keywords?.join(' · ')}</Fact>
                      )}
                    </dl>
                    {plan.campaign_type && (
                      <p className="mt-2 text-sm text-muted-foreground">{t(`adCampaigns.campaignType.${plan.campaign_type}`)}</p>
                    )}
                  </Part>
                )}
              </div>
            </div>
          </>
        )}
      </QueryState>
    </div>
  );
}
