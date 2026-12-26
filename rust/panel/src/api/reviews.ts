import { request } from './client';
import type { FormatRow, SiteCount, SiteSource } from './results';
import type { HeardFrom } from './sales';
import type { Rfc3339, Uuid } from './types';

// Reviews (`usecases::results::reviews`): the reports and checks agents write on their days, what
// should be known now, and a report's link that opens with no account.

export type ReviewKind = 'first_month' | 'month' | 'quarter' | 'year' | 'audit' | 'order_path' | 'ads_week' | 'ads_audit' | 'strategy' | 'swot' | 'questions' | 'knowledge' | 'quality'
  | 'search_week' | 'rivals' | 'market' | 'words' | 'profile';
export interface ReviewDue { review: ReviewKind; from: string; to: string; since: string }
export interface ReviewLine {
  id: Uuid;
  review: ReviewKind;
  from: string;
  to: string;
  /** Mailed to the people who run the workspace, who may answer and share it. */
  report: boolean;
  written_at: Rfc3339;
  mailed_at: Rfc3339 | null;
  answered: boolean;
  shared: boolean;
}
export interface Notice { kind: string; data: Record<string, unknown>; at: Rfc3339 }
export interface ReviewsOut { due: ReviewDue[]; notices: Notice[]; reviews: ReviewLine[] }

/** A period's numbers; what nobody counted is `null`. */
export interface Sums {
  posts: number;
  stories: number;
  reach: number | null;
  engagements: number | null;
  followers: number | null;
  gained: number | null;
  profile_visits: number | null;
  link_clicks: number | null;
  sales: number;
  revenue_minor: number;
  spent_minor: number;
  currency: string | null;
  /** The orders opened, and where their customers say they heard of the business. */
  orders?: number;
  heard?: Partial<Record<HeardFrom, number>>;
  /** What the work itself cost, and that by post. */
  work_minor?: number | null;
  /** An advertising review's own sums (`jt_app::usecases::ads::report::AdSums`). */
  paid_minor?: number | null;
  impressions?: number | null;
  clicks?: number | null;
  results?: number | null;
  cost_per_result_minor?: number | null;
  post_minor?: number | null;
  /** The middle time an idea took to its post, a shoot to its footage, a message to its answer. */
  idea_days?: number | null;
  shoot_days?: number | null;
  reply_minutes?: number | null;
  unanswered?: number;
  /** The visits of the business's own site and what was put in its cart, by where they came from. */
  site?: Partial<Record<SiteSource, SiteCount>>;
}
export interface PostFact {
  source: string;
  title: string;
  url: string | null;
  day: string | null;
  channel: string;
  format: string | null;
  reach: number | null;
  engagements: number | null;
  engagement_rate: number | null;
  against_own: number | null;
}
export interface SourceFact {
  source: string;
  kind: string;
  label: string;
  spent_minor: number | null;
  reach: number | null;
  results: number | null;
  sales: number;
  revenue_minor: number;
  currency: string | null;
}
/** Only what a review stood on is there: a knowledge check has none of these. */
export interface Facts { now?: Sums; before?: Sums; best?: PostFact[]; worst?: PostFact[]; formats?: FormatRow[]; sources?: SourceFact[]; currency?: string | null; campaigns?: { id: string; title: string }[] }
export type ReviewRow = { text: string } & Record<string, string>;
export interface ReviewBody {
  review: ReviewKind;
  from: string;
  to: string;
  written_at: Rfc3339;
  facts: Facts;
  words: Record<string, string | ReviewRow[]>;
  sections: string[];
}
export interface ReviewOut extends ReviewLine, ReviewBody {
  asks_satisfaction: boolean;
  answer: { text: string; satisfaction: number | null; at: Rfc3339 } | null;
}
export interface ReportLink { path: string | null }
export type ReportPage = ReviewBody & { business: string };

export const getReviews = () => request<ReviewsOut>('GET', '/api/results/reviews');
export const getReview = (id: Uuid) => request<ReviewOut>('GET', `/api/results/reviews/${id}`);
export const answerReview = (id: Uuid, input: { text: string; satisfaction: number | null }) =>
  request<ReviewOut>('PUT', `/api/results/reviews/${id}/answer`, { body: input });
export const reportLink = (id: Uuid, input: { open: boolean; renew?: boolean }) =>
  request<ReportLink>('PUT', `/api/results/reviews/${id}/link`, { body: input });
/** What a report's link opens; a 401 never happens on it. */
export const reportPage = (token: string) => request<ReportPage>('GET', `/api/report/${encodeURIComponent(token)}`, { redirectOn401: false });
