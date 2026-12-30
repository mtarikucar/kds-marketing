import { me, WS_ID, USER_ID } from './fixtures';

export const inboxMe = {
  ...me,
  memberships: [
    {
      ...me.memberships[0],
      workspace_status: 'active',
      permissions: [...me.memberships[0].permissions, 'inbox.work', 'inbox.manage'],
    },
  ],
};
export const person = {
  id: 'person-1',
  workspace_id: WS_ID,
  display_name: 'Deniz Örnek',
  company: 'Sample',
  first_touch: { source: { channel: 'whats_app' }, capability_id: 'cap-1', at: '2026-10-23T10:00:00Z' },
  merged_into: null,
  erased_at: null,
  created_at: '2026-10-23T10:00:00Z',
  updated_at: '2026-10-23T10:00:00Z',
};
export const conversation = {
  id: 'conv-1',
  workspace_id: WS_ID,
  person_id: person.id,
  capability_id: 'cap-1',
  kind_key: 'whatsapp_cloud',
  state: 'ours',
  executor: { human: { user_id: 'another-human' } },
  executor_generation: 2,
  last_inbound_at: '2026-10-23T10:00:00Z',
  last_outbound_at: null,
  created_at: '2026-10-23T10:00:00Z',
  updated_at: '2026-10-23T10:00:00Z',
};
export const journey = {
  id: 'journey-1',
  workspace_id: WS_ID,
  person_id: person.id,
  status: 'contacted',
  owner: USER_ID,
  opened_at: '2026-10-23T10:00:00Z',
  closed_at: null,
  lost_reason: null,
  unreachable_attempts: 0,
  source: { channel: 'whats_app' },
  updated_at: '2026-10-23T10:00:00Z',
};
export const context = {
  person,
  journey,
  events: [],
  open_tasks: [],
  recent_conversations: [],
  strategy_guidance: null,
  prohibitions: ['human_held_for_agent'],
};
export const merge = {
  id: 'merge-1',
  workspace_id: WS_ID,
  source_id: 'person-2',
  target_id: person.id,
  decision: { suggest: ['display_name'] },
  conflicts: ['display_name'],
  status: 'suggested',
  moved_snapshot: null,
  at: '2026-10-23T10:00:00Z',
  applied_by: null,
  undone_at: null,
};
/** Every platform key the server takes (`inbox.platforms`' `keys`). */
export const platformKeys = ['whats_app', 'instagram_dm', 'messenger', 'tiktok_dm', 'email', 'sms', 'phone', 'comments', 'webchat', 'instagram_comment', 'facebook_comment'];
export const inboxAnswers: Record<string, unknown> = {
  'GET /api/auth/me': inboxMe,
  'GET /api/inbox/conversations': { items: [conversation], next_cursor: null },
  'GET /api/inbox/platforms': {
    items: [{ platform: 'whats_app', channels: ['whats_app'], connected: true, conversations: 1 }],
    keys: platformKeys,
  },
  'GET /api/inbox/community': {
    settings: {
      guard: { words: [], links: false, hide_labelled: false, people: [], rule: '' }, replies: [],
      crisis: { thresholds: [3, 8, 20], stop_posts_from: 0, decides: null, backup: null },
      away: { on: false, text: '' }, review_places: [], recovery: [], engage_per_day: 0, follow_up_days: 0, mail: false,
    },
    gaps: [], cases: [], crises: [], hands: [], outside: [], checks: {}, unlabelled: 0, signals: { now: 0, before: 0, level: 0 }, hours_set: true,
  },
  'GET /api/inbox/pending': { ours: [], reopen_questions: [], merges: [], tasks_due: [], public_due: [], approvals: [] },
  'GET /api/inbox/conversations/conv-1': conversation,
  'GET /api/inbox/conversations/conv-1/context': context,
  'GET /api/inbox/conversations/conv-1/messages': {
    items: [
      {
        id: 'message-1',
        conversation_id: 'conv-1',
        workspace_id: WS_ID,
        direction: 'inbound',
        author: 'customer',
        body: 'Merhaba, görüşebilir miyiz?',
        status: 'received',
        external_id: null,
        cost_minor: null,
        at: '2026-10-23T10:00:00Z',
      },
    ],
    next_cursor: null,
  },
  'GET /api/inbox/journeys/journey-1': { journey, events: [], tasks: [], notes: [] },
  'GET /api/inbox/lost-reasons': [
    { workspace_id: WS_ID, key: 'fiyat', label: 'Bütçeye uygun değil', active: true, seeded: true },
  ],
  'GET /api/inbox/merges': [],
  'GET /api/inbox/people': [person],
  'GET /api/inbox/people/person-1': {
    person,
    identities: [],
    open_journey: journey,
    conversations: [conversation],
  },
  'GET /api/inbox/people/person-2': {
    person: { ...person, id: 'person-2', display_name: 'Deniz İkinci' },
    identities: [],
    open_journey: null,
    conversations: [],
  },
  'GET /api/team': [
    {
      membership_id: 'member-1',
      user_id: USER_ID,
      email: 'owner@alpha.example',
      display_name: 'Ada Sahip',
      role_key: 'owner',
      role_name: 'Owner',
      status: 'active',
      created_at: '2026-10-23T10:00:00Z',
    },
  ],
  'GET /api/inbox/tasks': [],
  'GET /api/inbox/people/person-1/consents': { consents: [], suppressions: [] },
  'GET /api/inbox/journeys/journey-1/quotes': [],
  'POST /api/inbox/conversations/conv-1/reply': { message_id: 'reply-1', state: 'sent' },
  'POST /api/inbox/journeys/journey-1/events': { transition: null, effects: [], duplicate: false },
  'POST /api/inbox/conversations/conv-1/unsnooze': conversation,
};

/**
 * A busy inbox browsed by platform, newest first (the visual review's `platforms-*` cases): the
 * platforms the server names, one row per kind of state and preview, and the people they name.
 * Times are relative to `now`, so the rows read as today, this week and earlier.
 */
export function platformInbox(now = Date.now()): Record<string, unknown> {
  const ago = (minutes: number) => new Date(now - minutes * 60_000).toISOString();
  const preview = (minutes: number, text: string, marker?: string, direction: 'inbound' | 'outbound' = 'inbound') => ({
    direction,
    at: ago(minutes),
    text,
    ...(marker ? { marker } : {}),
  });
  const base = { surface: 'private', owed_items: 0, next_deadline: null, held_replies: 0, executor: 'agent' };
  const rows = [
    { id: 'conv-wa', person: 'Ayşe Yılmaz', channel: 'whats_app', kind_key: 'whatsapp_cloud', state: 'ours', inbound: 4, preview: preview(4, 'Kırmızı olanından iki tane alabilir miyim?', '[image]') },
    { id: 'conv-ig', person: 'Mehmet Can Öztürk', channel: 'instagram_dm', kind_key: 'instagram_dm', state: 'theirs', inbound: 38, outbound: 20, preview: preview(20, 'Tomorrow 14:00 sizin için uygun mu?', undefined, 'outbound') },
    { id: 'conv-mail', person: 'Selin Arslan Karadeniz Tekstil Sanayi ve Ticaret', channel: 'email', kind_key: 'mailbox', state: 'open', inbound: 95, executor: { human: { user_id: null } }, preview: preview(95, 'Ekte güncel fiyat teklifimizi bulabilirsiniz.', '[document: teklif-2026-aralik.pdf]') },
    { id: 'conv-comment', person: 'Burak Demir', channel: 'instagram_comment', kind_key: 'instagram', state: 'ours', surface: 'public', inbound: 180, owed_items: 1, held_replies: 1, next_deadline: ago(-90), preview: preview(180, 'Bu model başka renkte var mı?') },
    { id: 'conv-sms', person: 'Zeynep Kaya', channel: 'sms', kind_key: 'sms_line', state: { snoozed: { until: ago(-60 * 26) } }, inbound: 60 * 26, preview: preview(60 * 26, 'Pazartesi tekrar yazarım, teşekkürler.') },
    { id: 'conv-ms', person: 'Emre Şahin', channel: 'messenger', kind_key: 'messenger', state: 'closed', inbound: 60 * 50, preview: preview(60 * 50, '', '[reaction: 👍]') },
    { id: 'conv-web', person: 'Elif Aydın', channel: 'webchat', kind_key: 'webchat', state: 'ours', inbound: 60 * 24 * 9, preview: preview(60 * 24 * 9, 'Merhaba, siparişimin kargoya verilip verilmediğini öğrenmek istiyorum; sipariş numaram 48213, adres değişikliği de yapmam gerekebilir.') },
    { id: 'conv-new', person: 'Kerem Polat', channel: 'phone', kind_key: 'netgsm_pbx', state: 'open', created: 60 * 24 * 12 },
  ];
  const conversations = rows.map((row) => ({
    ...conversation,
    ...base,
    id: row.id,
    person_id: 'person-' + row.id,
    channel: row.channel,
    kind_key: row.kind_key,
    state: row.state,
    surface: row.surface ?? 'private',
    executor: row.executor ?? base.executor,
    owed_items: row.owed_items ?? 0,
    held_replies: row.held_replies ?? 0,
    next_deadline: row.next_deadline ?? null,
    last_inbound_at: row.inbound === undefined ? null : ago(row.inbound),
    last_outbound_at: row.outbound === undefined ? null : ago(row.outbound),
    created_at: ago(row.created ?? 60 * 24 * 30),
    updated_at: ago(row.inbound ?? row.created ?? 0),
    ...(row.preview ? { preview: row.preview } : {}),
  }));
  const platform = (key: string, channels: string[], connected: boolean, count: number) => ({ platform: key, channels, connected, conversations: count });
  const answers: Record<string, unknown> = {
    'GET /api/inbox/conversations': { items: conversations, next_cursor: null },
    'GET /api/inbox/platforms': {
      keys: platformKeys,
      items: [
        platform('whats_app', ['whats_app'], true, 14),
        platform('instagram_dm', ['instagram_dm'], true, 6),
        platform('messenger', ['messenger'], true, 2),
        platform('email', ['email'], true, 9),
        platform('sms', ['sms'], false, 3),
        platform('phone', ['phone'], true, 1),
        platform('comments', ['instagram_comment', 'facebook_comment'], true, 4),
        platform('webchat', ['webchat'], true, 1),
      ],
    },
    'GET /api/inbox/pending': {
      ours: [],
      reopen_questions: [],
      merges: [],
      tasks_due: [],
      public_due: [],
      approvals: [{ outbox_id: 'held-1', item_id: 'item-1', conversation_id: 'conv-comment', deadline: ago(-90) }],
    },
  };
  for (const row of rows) {
    answers[`GET /api/inbox/people/person-${row.id}`] = {
      person: { ...person, id: 'person-' + row.id, display_name: row.person },
      identities: [],
      open_journey: null,
      conversations: [],
    };
  }
  return answers;
}

/** Opens the inbox's side drawer (the journey, snooze, consent and blocks) from its header button. */
export async function openDrawer(name: RegExp | string = /^(Yolculuk|Journey)$/) {
  const { screen, fireEvent } = await import('@testing-library/react');
  const button = await screen.findByRole('button', { name });
  if (button.getAttribute('aria-expanded') !== 'true') fireEvent.click(button);
  return screen.findByTestId('inbox-drawer');
}
