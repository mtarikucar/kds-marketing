import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { TFunction } from 'i18next';
import i18n from '@/i18n/config';
import type { WorkItem } from '@/api/types';
import type { WorkspaceModule } from '@/api/modules';
import { DAY, HOUR, MIN, at, connection, key, routine, wake } from '@/test/agents';
import { AGENT_COPY, type AgentCopy } from './copy';
import { UNUSED_DAYS, agentWorkByNeed, agentsOf } from './model';
import { doesText, stateText } from './words';

const copy: AgentCopy = (k, vars = {}) => AGENT_COPY[k].replace(/\{(\w+)\}/g, (_, n: string) => String(vars[n] ?? ''));
const t = i18n.getFixedT('en') as TFunction;

describe('agentsOf', () => {
  it('is one agent per key, with its connections newest first', () => {
    const k = key({ name: 'a' });
    const old = connection(k, { last_seen_at: at(-3 * DAY) });
    const live = connection(k, { last_seen_at: at(-MIN * 30) });
    const [agent] = agentsOf({ keys: [k], connections: [old, live], wakes: undefined, items: undefined, modules: undefined, now: Date.now() });
    expect(agent.connections).toEqual([live, old]);
    expect(agent.lastSeen).toBe(live.last_seen_at);
  });

  it('puts an agent away after a week (or two of its own turns) without contact and without a wake address', () => {
    const now = Date.now();
    const away = key({ name: 'away' });
    const woken = key({ name: 'woken' });
    const newKey = key({ name: 'new', created_at: at(-DAY) });
    const oldKey = key({ name: 'old', created_at: at(-(UNUSED_DAYS + 1) * DAY) });
    const weekly = key({ name: 'weekly' });
    const weeklySeen = at(-10 * DAY);
    const seen = at(-(UNUSED_DAYS + 1) * DAY);
    const list = agentsOf({
      keys: [away, woken, newKey, oldKey],
      connections: [connection(away, { last_seen_at: seen }), connection(woken, { last_seen_at: seen }), connection(weekly, { last_seen_at: weeklySeen })],
      wakes: [wake(away, { last_seen_at: seen, next_expected_at: at(-DAY) }), wake(woken, { last_seen_at: seen, address: routine(), next_expected_at: at(-DAY) }), wake(newKey, { last_seen_at: null, next_expected_at: null }), wake(oldKey, { last_seen_at: null, next_expected_at: null }), wake(weekly, { last_seen_at: weeklySeen, interval_minutes: 7 * 1440, next_expected_at: at(-3 * DAY) })],
      items: [], modules: undefined, now,
    });
    const group = (name: string) => list.find((a) => a.name === name)?.group;
    expect(group('away')).toBe('unused');
    expect(group('woken')).toBe('working');
    expect(group('new')).toBe('working');
    expect(group('old')).toBe('unused');
    // A weekly agent is in use until it misses two of its turns.
    expect(group('weekly')).toBe('working');
  });

  it('counts only the work its key and modules let it take', () => {
    const k = key({ name: 'files', scopes: ['workspace.read', 'materials.work', 'prospects.work'] });
    const conn = connection(k);
    const items = [
      { kind: 'studio_material_analysis', material_id: 'm', expected_revision: 1 },
      { kind: 'research_due', task_id: 't', remaining_today: 3 },
      { kind: 'research_due', task_id: 't2', remaining_today: 0 },
      { kind: 'reply_due', conversation_id: 'c' },
    ] as WorkItem[];
    const modules = [{ blueprint: { id: 'materials' }, installed: true, config: { agent_ids: ['someone-else'] } }] as unknown as WorkspaceModule[];
    const [assignedElsewhere] = agentsOf({ keys: [k], connections: [conn], wakes: [wake(k)], items, modules, now: Date.now() });
    expect(assignedElsewhere.waiting).toEqual({ research: 1 });
    const [offered] = agentsOf({ keys: [k], connections: [conn], wakes: [wake(k)], items, modules: [{ ...modules[0], config: { ...modules[0].config, agent_ids: [conn.id] } }], now: Date.now() });
    expect(offered.waiting).toEqual({ materials: 1, research: 1 });
    expect(offered.waitingTotal).toBe(2);
  });

  it('leaves a person’s own tasks out of an agent’s work', () => {
    expect(agentWorkByNeed([
      { kind: 'content_material_request', project_id: 'p', request_id: 'r' },
      { kind: 'content_area_held', project_id: 'p' },
      { kind: 'studio_approval', target: { slot: 's' } },
      { kind: 'ads_campaign_proposal', campaign_id: 'c' },
      { kind: 'knowledge_proposal', proposal_id: 'k' },
      { kind: 'knowledge_empty' },
    ] as WorkItem[])).toEqual({ content: 0, materials: 0, social: 0, ads: 0, research: 0, inbox: 0, knowledge: 0 });
  });
});

describe('the sentences', () => {
  // A wake time reads `HH:MM` only on the day it is read, so the sentences are read at a fixed
  // midday: near midnight now + 9 minutes would be tomorrow and gain a date.
  beforeEach(() => {
    vi.useFakeTimers({ toFake: ['Date'] });
    vi.setSystemTime(new Date('2026-11-20T12:00:00Z'));
  });
  afterEach(() => {
    vi.useRealTimers();
  });

  const sentence = (over: Parameters<typeof wake>[1], extra: { items?: WorkItem[]; scopes?: string[] } = {}) => {
    const k = key({ name: 'x', created_at: at(-DAY), scopes: (extra.scopes ?? ['workspace.read', 'materials.work']) as never });
    const w = wake(k, over);
    const [agent] = agentsOf({ keys: [k], connections: w.last_seen_at ? [connection(k, { last_seen_at: w.last_seen_at })] : [], wakes: [w], items: extra.items ?? [], modules: undefined, now: Date.now() });
    return { text: stateText(copy, t, agent, Date.now()), agent };
  };
  it('says each state in words', () => {
    expect(sentence({ last_seen_at: at(-30_000) }).text).toBe('Working now.');
    expect(sentence({ pending: { due_at: at(20_000), waiting_for: 'settle', reasons: [] } }).text).toBe('Being called now.');
    expect(sentence({ last_seen_at: at(-HOUR), last: { at: at(-5 * MIN), reasons: [], outcome: 'fired', status: 200, session_id: null, session_url: null } }).text).toMatch(/^Called at .+; expected shortly\.$/);
    expect(sentence({ last_seen_at: null, next_expected_at: null }).text).toBe('Has not come yet.');
    expect(sentence({ last_seen_at: at(-17 * DAY), next_expected_at: at(-16 * DAY), address: routine() }).text).toBe('Has not come for 17 days.');
    expect(sentence({ last_seen_at: at(-51 * MIN), next_expected_at: at(9 * MIN) }).text).toMatch(/^Came 51 minutes ago; comes every hour, next at \d\d:\d\d\.$/);
  });
  it('adds the work waiting, and asks for attention only when the agent stays away from it', () => {
    const items = [{ kind: 'studio_material_analysis', material_id: 'm', expected_revision: 1 }] as WorkItem[];
    const late = sentence({ last_seen_at: at(-3 * HOUR), next_expected_at: at(-2 * HOUR) }, { items });
    expect(late.text).toMatch(/was expected at .+\. Work waiting for it: 1\.$/);
    expect(late.agent.attention).toBe('late');
    const onTime = sentence({ last_seen_at: at(-30 * MIN), next_expected_at: at(30 * MIN) }, { items });
    expect(onTime.agent.attention).toBeNull();
    expect(sentence({ last_seen_at: at(-3 * HOUR), next_expected_at: at(-2 * HOUR) }).agent.attention).toBeNull();
    expect(sentence({ address: routine({ refused_at: at(-HOUR) }) }).agent.attention).toBe('refused');
  });
});

describe('doesText', () => {
  it('says what a key lets an agent do, not how many permissions it has', () => {
    expect(doesText(copy, ['workspace.read', 'materials.work', 'content.work', 'social.work'])).toBe('Prepares content, reviews and tags files and plans posts.');
    expect(doesText(copy, ['workspace.read', 'prospects.work'])).toBe('Researches prospects.');
    expect(doesText(copy, ['workspace.read', 'ledger.read'])).toBe('Reads only.');
    expect(doesText(copy, [])).toBe('Has no permissions.');
    expect(doesText(copy, ['content.work', 'materials.work', 'social.work', 'ads.work', 'prospects.work', 'inbox.work']))
      .toBe('Prepares content, reviews and tags files, plans posts and does 3 more things.');
    expect(doesText(copy, ['team.manage', 'content.work', 'materials.work', 'social.work', 'ads.work', 'prospects.work']))
      .toBe('A setup key: does almost any work and can change settings.');
    expect(doesText(copy, ['content.manage', 'content.work'])).toBe('Prepares content. It can also change settings.');
    expect(doesText(copy, ['content.work', 'social.work'])).toBe('Prepares content and plans posts.');
  });
});
