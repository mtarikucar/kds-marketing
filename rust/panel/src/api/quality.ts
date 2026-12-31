import { request } from './client';

// The questions every module answers (`jt_app::usecases::quality`): Jeeta's own, a business's and
// the store's alike.

export type QualityState = 'met' | 'partly' | 'missing' | 'unproven';
export interface MakerAnswer { state: QualityState; why: string }
export interface QualityAnswer {
  question: string;
  asks: string;
  /** `null` while its maker has not answered. */
  state: QualityState | null;
  why: string | null;
  /** Whose word it is: Jeeta's, or the business's that made the module. */
  by: 'jeeta' | 'maker';
}
export interface ModuleQuality { module_id: string; name: string; met: number; answers: QualityAnswer[] }

export const getQuality = (module: string): Promise<ModuleQuality[]> =>
  request('GET', `/api/workspace/quality?module_id=${encodeURIComponent(module)}`);
