import { request, seg } from './client';
import type { Material } from './materials';

export type CampaignState =
  | 'proposed'
  | 'queued'
  | 'planning'
  | 'building'
  | 'in_review'
  | 'live'
  | 'paused'
  | 'rejected'
  | 'ended'
  | 'held'
  | 'expired'
  | 'declined';
/** Where a Meta campaign's ads are shown. */
export type MetaPlatform = 'facebook' | 'instagram' | 'messenger' | 'audience_network' | 'threads';
/** Where a TikTok campaign's ads are shown. */
export type TiktokPlatform = 'tiktok' | 'pangle' | 'global_app_bundle';
/** Where a LinkedIn campaign's ads are shown. */
export type LinkedinPlatform = 'linkedin' | 'linkedin_audience_network';
/** Where a Google Demand Gen campaign's ads are shown. */
export type GooglePlatform =
  | 'youtube_in_stream'
  | 'youtube_in_feed'
  | 'youtube_shorts'
  | 'discover'
  | 'gmail'
  | 'display'
  | 'maps';
/** A platform a plan's placements name (`jt_app::usecases::ads::platform`). */
export type PlacementPlatform = MetaPlatform | TiktokPlatform | LinkedinPlatform | GooglePlatform;
/** Which kind of Google campaign (`jt_app::ports::ads::PlanCampaignType`). */
export type CampaignType = 'search' | 'demand_gen' | 'performance_max';
/** What the campaign list filters by: Meta's two main surfaces, or another ad platform. */
export type Platform = 'facebook' | 'instagram' | 'google' | 'linkedin' | 'tiktok' | 'x';
/** The ad platform a campaign's ad account is of (`jt_app::ports::ads::AdsPlatform`). */
export type AdsPlatform = 'meta' | 'google' | 'linkedin' | 'tiktok' | 'x';
/**
 * What a plan carries on one ad platform (`jt_app::usecases::ads::platform::PlatformRules`);
 * only what the panel shows is listed.
 */
export interface PlatformRules {
  platform: AdsPlatform;
  account_kind: string;
  image: boolean;
  min_run_hours: number;
  max_run_days: number;
  /** Whether the platform itself never spends more than a campaign's total budget. */
  hard_budget_cap: boolean;
  /** How often Jeeta asks the platform how a running campaign stands, in minutes. */
  watch_minutes: number;
  preview: boolean;
  /** What an ad may show on this platform. */
  formats?: AdFormat[];
  results?: AdResult[];
}
export const PLACEMENTS = [
  'facebook_feed',
  'instagram_feed',
  'instagram_story',
  'instagram_reels',
  'facebook_story',
  'facebook_reels',
  'instagram_explore',
  'facebook_marketplace',
  'messenger_inbox',
  'audience_network',
] as const;
export type Placement = (typeof PLACEMENTS)[number];
/** What an ad shows (`jt_app::ports::ads::AdFormat`). */
export type AdFormat = 'image' | 'video' | 'carousel' | 'existing_post';
/** What a campaign is for (`jt_app::ports::ads::AdResult`). */
export type AdResult =
  | 'link_click'
  | 'lead_form'
  | 'reach'
  | 'video_views'
  | 'post_engagement'
  | 'messages'
  | 'conversions';
/** One ad of a plan. Which fields it carries is its platform's: one left out is absent. */
export interface Ad {
  name: string;
  /** `image` when absent. */
  format?: AdFormat;
  material_ids?: string[];
  /** A video ad's cover image. */
  thumbnail?: string | null;
  /** A carousel's cards. */
  cards?: { material_id: string; headline: string; description?: string | null; url?: string | null }[];
  /** A post or Reel the account already published, run as the ad. */
  source_post?: { account: string; post_id: string } | null;
  primary_text?: string;
  headline?: string;
  description: string | null;
  call_to_action?: string;
  page?: string;
  instagram: string | null;
  /** A search ad's headlines and descriptions. */
  headlines?: string[];
  descriptions?: string[];
  /** A Google Demand Gen or Performance Max ad's business name, logo and long headlines. */
  business_name?: string;
  logo?: string | null;
  long_headlines?: string[];
  hypothesis_id: string;
}
/** One finding of a refused plan (`jt_app::usecases::ads::plan`). */
export interface PlanFinding {
  field: string;
  reason: string;
  /** `below_the_accounts_minimum`: the least budget the ad account takes for the run. */
  least?: number;
  /** `currency_mismatch`. */
  account_currency?: string;
  budget_currency?: string;
  /** `credential_scope_missing`: the permissions one of which the connection must hold. */
  needs?: string[];
  /** `duration_not_supported`: how long the ad account's platform lets a campaign run. */
  least_hours?: number;
  most_days?: number;
}
export interface CampaignPlan {
  ad_account: string;
  result: AdResult;
  destination:
    | { kind: 'website'; url: string; conversion?: { pixel_id: string; event: string } | null }
    | { kind: 'messages'; page: string; apps: ('messenger' | 'instagram' | 'whatsapp')[] }
    | { kind: 'none' }
    | {
        kind: 'lead_form';
        page: string;
        name: string;
        questions: string[];
        privacy_policy_url: string;
        thank_you_url: string;
      };
  special_ad_categories: string[];
  audience: {
    countries: string[];
    regions: string[];
    cities: string[];
    age_min: number;
    age_max: number;
    genders: number[];
    interests: { id: string; name: string }[];
    broad: boolean;
  };
  placements: 'automatic' | { platforms: PlacementPlatform[]; positions?: string[]; devices?: string[] };
  bid?: { strategy: 'lowest_cost' | 'cost_cap' | 'bid_cap'; amount_minor?: number | null } | null;
  schedule?: { days: number[]; start_minute: number; end_minute: number }[];
  frequency?: { max_impressions: number; every_days: number } | null;
  /** The searches a search campaign's ads answer. */
  keywords?: string[];
  /** Google only: search with keywords, demand_gen without, when absent. */
  campaign_type?: CampaignType | null;
  end_at: string;
  ads: Ad[];
  /** The campaign stops once `after_spend_minor` is spent and a result costs more than this. */
  stop_rule?: { max_cost_per_result_minor: number; after_spend_minor: number } | null;
  summary: string;
  audience_summary: string;
}
/** One thing to look at on a running campaign; `ad` is the ad's place in the plan. */
export interface Sign {
  kind: string;
  ad: number | null;
  data: Record<string, unknown>;
}
export interface Campaign {
  id: string;
  revision: number;
  title: string;
  goal: string;
  budget_minor: number;
  currency: string;
  start_at: string;
  end_at: string | null;
  account_hint: string | null;
  opened_by: { kind: 'human'; user: string } | { kind: 'system'; agent: string };
  approval: { by: string; at: string } | null;
  refused: number;
  /** Why the agent's last plan was refused, field by field; gone once a plan is accepted. */
  refusal?: PlanFinding[];
  plan: CampaignPlan | null;
  built: {
    account: string;
    platform: AdsPlatform;
    ads: {
      index: number;
      status: 'active' | 'paused' | 'in_review' | 'disapproved';
      feedback: string | null;
    }[];
    activated_at: string | null;
  } | null;
  moves: {
    at: string;
    kind: 'pause_ad' | 'resume_ad' | 'add_ad' | 'fix_ad' | 'none';
    ad: number | null;
    reason: string;
    outcome: 'done' | 'refused';
    detail: string | null;
  }[];
  stop: { by: 'person' | 'budget' | 'agent' | 'rule'; at: string; reason: string } | null;
  ended: { at: string; reason: 'budget_spent' | 'end_date' | 'person' } | null;
  state: { state: CampaignState; note: string | null };
  /** What asks for a look while it runs (`jt_app::usecases::ads::signs`). */
  signs?: Sign[];
  totals: {
    spent_minor: number;
    results: number | null;
    result_kind: AdResult | null;
    impressions: number | null;
    clicks: number | null;
  };
}
/** A campaign as the lists give it: its plan's placements and its platform only (`CampaignRow` of `jt_app::usecases::ads`). */
export type CampaignRow = Pick<Campaign, 'id' | 'revision' | 'title' | 'goal' | 'budget_minor' | 'currency' | 'start_at' | 'end_at' | 'stop' | 'ended' | 'state' | 'totals' | 'signs'> & {
  plan: Pick<CampaignPlan, 'placements'> | null;
  built: Pick<NonNullable<Campaign['built']>, 'platform'> | null;
};
/** One ad's numbers on one day. A number the ad platform does not give is `null`, never zero. */
export interface AdDay {
  day: string;
  ad: number;
  spent_minor: number | null;
  impressions: number | null;
  clicks: number | null;
  results: number | null;
}
export interface CampaignDetail {
  campaign: Campaign;
  days: AdDay[];
  materials: Material[];
  /** What a plan carries on each ad platform. */
  platforms: PlatformRules[];
  /** For a proposal or a stopped campaign: whether the budget lets it run. */
  room?: BudgetRoom;
}
/** Whether the budget lets a campaign run now (`jt_app::usecases::ads::Room`). */
export interface BudgetRoom {
  open: boolean;
  /** Why it would be refused. */
  reason?: string;
  /** The limit reached first, by the reason it refuses with, and what is left under it. */
  limit?: string;
  left?: number;
  currency?: string;
}
export interface OpenCampaign {
  request_key: string;
  goal: string;
  budget_minor: number;
  start_at: string;
  title?: string;
  account?: string;
  end_at?: string;
}
export type CampaignAction = 'approve' | 'decline' | 'pause' | 'resume' | 'end';
export function listCampaigns(scope: 'open' | 'closed', before?: string) {
  return request<{ campaigns: CampaignRow[]; next_before: string | null; room?: BudgetRoom }>('GET', '/api/ads/campaigns', {
    query: { scope, before },
  });
}
export function getCampaign(id: string) {
  return request<CampaignDetail>('GET', `/api/ads/campaigns/${seg(id)}`);
}
export function openCampaign(body: OpenCampaign) {
  return request<Campaign>('POST', '/api/ads/campaigns', { body });
}
export function actOnCampaign(
  id: string,
  action: CampaignAction,
  expected_revision: number,
  reason?: string,
) {
  return request<Campaign>('POST', `/api/ads/campaigns/${seg(id)}/${action}`, {
    body: { expected_revision, ...(reason === undefined ? {} : { reason }) },
  });
}
export function updateCampaign(
  id: string,
  body: { expected_revision: number; budget_minor?: number; end_at?: string | null },
) {
  return request<Campaign>('PATCH', `/api/ads/campaigns/${seg(id)}`, { body });
}
export function adPreview(id: string, index: number, placement: Placement) {
  return request<{ html: string }>('GET', `/api/ads/campaigns/${seg(id)}/ads/${index}/preview`, {
    query: { placement },
  });
}
/** A platform's bill of a month (`jt_app::ports::ads::AdInvoice`). */
export interface AdInvoice {
  number: string;
  amount_minor: number;
  tax_minor: number;
  link: string | null;
}
/** What a month cost on a platform and its bill (`jt_app::usecases::ads::book::MonthOut`). */
export interface AdMonth {
  month: string;
  platform: AdsPlatform;
  currency: string;
  spent_minor: number;
  /** With the tax the bills carry; `null` while nobody said it. */
  paid_minor: number | null;
  invoice: AdInvoice | null;
  missing: boolean;
}
/** What an ad account's website signals received in seven days. */
export interface AdSignals {
  capability_id: string;
  at: string;
  pixels: {
    id: string;
    name: string;
    /** `match_score` is in tenths; `null` when the platform did not say. */
    events: { event: string; browser: number; server: number; match_score: number | null }[];
  }[];
  missing: string[];
  weak: string[];
}
export interface AdBook {
  tax_percent: number | null;
  months: AdMonth[];
  signals: AdSignals[];
}
export const getAdBook = () => request<AdBook>('GET', '/api/ads/book');
export const setAdTax = (tax_percent: number | null) => request<AdBook>('PUT', '/api/ads/tax', { body: { tax_percent } });
export const saveAdInvoice = (body: Omit<AdInvoice, 'id'> & { month: string; platform: AdsPlatform; currency: string }) =>
  request<AdBook>('POST', '/api/ads/invoices', { body });
