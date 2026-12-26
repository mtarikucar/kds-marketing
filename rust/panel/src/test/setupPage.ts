import type { SetupOut } from '@/api/setup';
import { USER_ID } from './fixtures';

const step = (key: string, done: boolean, due = '2099-01-05', late = false) => ({ key, due, done, late });

/** A business in its second week: some steps done, one account nobody looked at, one agent long gone. */
export const setup: SetupOut = {
  started_on: '2026-12-20',
  steps: [step('intake', false, '2026-12-22', true), step('call', false), step('accounts', true), step('managers', false), step('agent', true), step('cards', false)],
  questions: ['business', 'products'],
  intake: null,
  link: null,
  call: null,
  managers: 1,
  accounts: [{ capability_id: 'cap-1', kind: 'social.instagram', name: 'atolyeornek', live: true, two_admins: false, two_step: false, owner: null, owner_name: null }],
  agent_keys: [
    { key_id: 'key-1', name: 'Eski ajan', seen_at: null, idle: true },
    { key_id: 'key-2', name: 'Daha eski ajan', seen_at: '2026-10-01T08:00:00Z', idle: true },
    { key_id: 'key-3', name: 'Claude', seen_at: '2026-12-26T08:00:00Z', idle: false },
  ],
  access_reviewed_at: null,
  access_due: '2026-12-26T00:00:00Z',
  modules: [{ module: 'social', owner: USER_ID }, { module: 'inbox', owner: null }],
  requests: [{ id: 'req-1', kind: 'delete', person_id: 'person-1', note: 'Ayşe, WhatsApp, numaramı silin', at: '2026-12-20T08:00:00Z', due: '2027-01-19T08:00:00Z', closed_at: null }],
  keep_months: 24,
  past_keep: 3,
  handed_over_at: null,
};
