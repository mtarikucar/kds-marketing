import { request, seg } from './client';

// Each module's first steps (`jt_app::usecases::guide`): what a person does first, proved done by
// the module's own records. The server says which step comes next; nothing is ticked here.

export interface GuideStep { key: string; done: boolean }
export interface ModuleGuide {
  module: string;
  /** The account it works through, as a requirement line; absent for a module that needs none. */
  account?: string;
  steps: GuideStep[];
  /** The step to take now; `null` once the first steps are over. */
  next: string | null;
  /** A person chose to work without the steps left. */
  closed: boolean;
  /** Whether this member may take the steps. */
  yours: boolean;
}
export interface GuideOut { modules: ModuleGuide[] }

export const getGuide = (): Promise<GuideOut> => request('GET', '/api/workspace/guide');
export const closeGuide = (module: string, closed: boolean): Promise<GuideOut> =>
  request('PUT', `/api/workspace/guide/${seg(module)}`, { body: { closed } });
