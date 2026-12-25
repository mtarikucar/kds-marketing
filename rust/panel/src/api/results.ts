import { request } from './client';

// The past-results module (`jt_app::usecases::results`): every ad, post and channel side by side
// by what it brought, measured by the workspace's goal. No source is called better on a few
// results: the server names a leader only among sources with enough of them.

export type Goal = 'revenue' | 'sales' | 'leads' | 'conversations';
export interface GoalOut {
  goal: Goal;
  min_sample: number;
  window_days: number;
  set: boolean;
  goals: Goal[];
}
export interface SourceRow {
  source: string;
  kind: 'ad' | 'post' | 'channel' | 'unknown';
  label: string;
  measured_by: string[];
  spent_minor?: number;
  impressions?: number;
  reach?: number;
  engagements?: number;
  comments?: number;
  url?: string;
  published_at?: string;
  clicks?: number;
  results?: number;
  sales: number;
  revenue_minor: number;
  sales_reported?: number;
  sales_report_waiting?: number;
  currency?: string;
  sample: number;
  enough: boolean;
  value: number;
  value_per_100_spent?: number;
}
export interface CompareOut {
  goal: Goal;
  min_sample: number;
  window_days: number;
  since: string;
  sources: SourceRow[];
  totals: { spent_minor: number; results: number; sales: number; revenue_minor: number; untraced_sales: number };
  leader: string | null;
  no_leader?: 'small_sample' | 'nothing_to_compare';
  records: number;
}

export const getGoal = (): Promise<GoalOut> => request('GET', '/api/results/goal');
export const setGoal = (input: Partial<Pick<GoalOut, 'goal' | 'min_sample' | 'window_days'>>): Promise<GoalOut> =>
  request('PUT', '/api/results/goal', { body: input });
export const getCompare = (window_days?: number): Promise<CompareOut> =>
  request('GET', '/api/results/compare', { query: { window_days } });
