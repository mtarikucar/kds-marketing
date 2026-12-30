import en from '@/i18n/en.json';
import { describe, expect, it, vi } from 'vitest';
import { fireEvent, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { mockFetch, renderAt, withStatus } from '@/test/render';
import { USER_ID, WS_ID } from '@/test/fixtures';
import { inboxAnswers, inboxMe, conversation, context, journey, merge, openDrawer, person } from '@/test/inbox';
import '@/i18n/config';

/** What the server sends as `status_labels`: the fixed Turkish defaults, all nine stages. */
const turkishDefaults = {
  new: 'New',
  contacted: 'Contacted',
  unreachable: 'Unreachable',
  appointment: 'Appointment',
  met: 'Met',
  quoted: 'Quoted',
  pending: 'Pending',
  won: 'Won',
  lost: 'Lost',
};

async function openConversation(answers = inboxAnswers, { drawer = false } = {}) {
  const calls = mockFetch(answers);
  renderAt('/inbox/conv-1');
  await screen.findByRole('textbox', { name: 'Your reply' });
  if (drawer) await openDrawer();
  return calls;
}

/** Opens the list's platform filter and returns its menu. */
async function platformMenu(user: ReturnType<typeof userEvent.setup>) {
  await user.click(await screen.findByTestId('platform-filter'));
  return screen.findByRole('menu');
}

describe('Inbox', () => {
  it('renders the workspace status label override returned by journeys.get', async () => {
    await openConversation({
      ...inboxAnswers,
      'GET /api/inbox/journeys/journey-1': {
        journey,
        events: [],
        tasks: [],
        notes: [],
        status_labels: { ...turkishDefaults, contacted: 'İlk temas bekleniyor' },
        status_label_overrides: { contacted: 'İlk temas bekleniyor' },
      },
    });
    await openDrawer();
    const panel = await screen.findByRole('complementary', { name: 'Journey' });
    expect(within(panel).getByText('İlk temas bekleniyor')).toBeInTheDocument();
  });

  it('shows the English stage name in the English panel, not the Turkish server default', async () => {
    mockFetch({
      ...inboxAnswers,
      'GET /api/inbox/journeys/journey-1': {
        journey,
        events: [],
        tasks: [],
        notes: [],
        status_labels: turkishDefaults,
        status_label_overrides: {},
      },
    });
    renderAt('/inbox/conv-1');
    await openDrawer();
    const panel = await screen.findByRole('complementary', { name: 'Journey' });
    expect(await within(panel).findByText('Contacted')).toBeInTheDocument();
  });

  it("keeps the workspace's own stage label in the English panel", async () => {
    mockFetch({
      ...inboxAnswers,
      'GET /api/inbox/journeys/journey-1': {
        journey,
        events: [],
        tasks: [],
        notes: [],
        status_labels: { ...turkishDefaults, contacted: 'Waiting for first reply' },
        status_label_overrides: { contacted: 'Waiting for first reply' },
      },
    });
    renderAt('/inbox/conv-1');
    await openDrawer();
    const panel = await screen.findByRole('complementary', { name: 'Journey' });
    expect(await within(panel).findByText('Waiting for first reply')).toBeInTheDocument();
  });

  it("explains why a reply was not sent, in the owner's words", async () => {
    const failed = {
      id: 'message-2',
      conversation_id: 'conv-1',
      workspace_id: WS_ID,
      direction: 'outbound',
      author: { human: USER_ID },
      body: 'Merhaba!',
      status: 'failed',
      external_id: null,
      cost_minor: null,
      at: '2026-10-23T10:05:00Z',
      failure_reason: 'permanent: meta: HTTP 400 OAuthException (#131030): Recipient phone number not in allowed list',
    };
    const listed = inboxAnswers['GET /api/inbox/conversations/conv-1/messages'] as { items: unknown[] };
    await openConversation({
      ...inboxAnswers,
      'GET /api/inbox/conversations/conv-1/messages': { items: [...listed.items, failed], next_cursor: null },
    });
    const messages = await screen.findByRole('list', { name: 'Messages' });
    expect(within(messages).getByText(/Not sent: the recipient is not on the Meta test number's allowed list/)).toBeInTheDocument();
  });

  it('approves or discards a held automatic reply in the thread', async () => {
    const draft = (id: string, held: string, body: string) => ({
      id,
      conversation_id: 'conv-1',
      workspace_id: WS_ID,
      direction: 'outbound',
      author: 'system',
      body,
      status: 'queued',
      external_id: null,
      cost_minor: null,
      at: '2026-10-23T10:05:00Z',
      failure_reason: null,
      automatic: true,
      held,
    });
    const listed = inboxAnswers['GET /api/inbox/conversations/conv-1/messages'] as { items: unknown[] };
    const calls = await openConversation({
      ...inboxAnswers,
      'GET /api/inbox/conversations/conv-1/messages': {
        items: [...listed.items, draft('message-3', 'outbox-3', 'Taslak bir'), draft('message-4', 'outbox-4', 'Taslak iki')],
        next_cursor: null,
      },
      'POST /api/inbox/replies/outbox-3/approve': { message_id: 'message-3', state: 'pending' },
      'POST /api/inbox/replies/outbox-4/discard': { message_id: 'message-4', state: 'discarded' },
    });
    const user = userEvent.setup();
    const messages = await screen.findByRole('list', { name: 'Messages' });
    const first = within(messages).getByText('Taslak bir').closest('li')!;
    expect(within(first).getByText(/automatic/)).toBeInTheDocument();
    expect(within(first).getByText('Awaiting approval')).toBeInTheDocument();
    await user.click(within(first).getByRole('button', { name: 'Approve' }));
    await waitFor(() => expect(calls.some((c) => c.method === 'POST' && c.path === '/api/inbox/replies/outbox-3/approve')).toBe(true));
    expect(calls.find((c) => c.path === '/api/inbox/replies/outbox-3/approve')?.body).toEqual({});
    const second = within(messages).getByText('Taslak iki').closest('li')!;
    await user.click(within(second).getByRole('button', { name: 'Discard' }));
    await waitFor(() => expect(calls.some((c) => c.method === 'POST' && c.path === '/api/inbox/replies/outbox-4/discard')).toBe(true));
  });

  it('human_holder_does_not_disable_panel_reply', async () => {
    const calls = await openConversation();
    const user = userEvent.setup();
    const reply = screen.getByRole('textbox', { name: 'Your reply' });
    expect(reply).toBeEnabled();
    await user.type(reply, 'Elbette.');
    await user.click(screen.getByRole('button', { name: 'Send reply' }));
    await waitFor(() =>
      expect(calls.find((c) => c.path.endsWith('/reply'))?.body).toEqual({
        text: 'Elbette.',
        intent: 'reply',
        request_key: expect.stringMatching(/^[0-9a-f-]{36}$/),
      }),
    );
  });

  it('leaves an empty mail subject to the server, which answers the original one', async () => {
    const calls = await openConversation({
      ...inboxAnswers,
      'GET /api/inbox/conversations/conv-1': { ...conversation, kind_key: 'mailbox' },
    });
    const user = userEvent.setup();
    await user.type(screen.getByRole('textbox', { name: 'Your reply' }), 'Teşekkürler.');
    await user.click(screen.getByRole('button', { name: 'Send reply' }));
    await waitFor(() => expect(calls.find((c) => c.path.endsWith('/reply'))?.body).not.toHaveProperty('subject'));
    await user.type(screen.getByRole('textbox', { name: 'Email subject' }), 'Teklifiniz');
    await user.type(screen.getByRole('textbox', { name: 'Your reply' }), 'Ekte.');
    await user.click(screen.getByRole('button', { name: 'Send reply' }));
    await waitFor(() =>
      expect(calls.filter((c) => c.path.endsWith('/reply')).slice(-1)[0]?.body).toMatchObject({ subject: 'Teklifiniz' }),
    );
  });

  it('answers everyone on an email and names a blind copy, and shows who was copied', async () => {
    const listed = inboxAnswers['GET /api/inbox/conversations/conv-1/messages'] as { items: Record<string, unknown>[] };
    const base = listed.items[0]!;
    const calls = await openConversation({
      ...inboxAnswers,
      'GET /api/inbox/conversations/conv-1': { ...conversation, kind_key: 'mailbox' },
      'GET /api/inbox/conversations/conv-1/messages': {
        items: [
          { ...base, id: 'mail-2', direction: 'outbound', author: 'business_app', status: 'sent', body: 'Outlooktan', at: '2026-01-02T00:00:00Z' },
          { ...base, id: 'mail-1', direction: 'inbound', author: 'customer', body: 'Merhaba', at: '2026-01-01T00:00:00Z', mail: { to: 'biz@example.com', cc: '"Doe, Ada" <ada@example.com>, can@example.com', bcc: null } },
        ],
        next_cursor: null,
      },
    });
    const user = userEvent.setup();
    expect(await screen.findByText(/CC: "Doe, Ada"/)).toBeInTheDocument();
    expect(screen.getByText('Business · Email program')).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'Reply to all' }));
    await user.click(screen.getByRole('button', { name: 'BCC' }));
    await user.type(screen.getByRole('textbox', { name: 'BCC' }), 'Gizli <gizli@example.com>');
    await user.type(screen.getByRole('textbox', { name: 'Your reply' }), 'Ekte.');
    await user.click(screen.getByRole('button', { name: 'Send reply' }));
    await waitFor(() =>
      expect(calls.find((c) => c.path.endsWith('/reply'))?.body).toMatchObject({
        cc: ['ada@example.com', 'can@example.com'],
        bcc: ['gizli@example.com'],
      }),
    );
  });

  it('event_forms_match_tool_schema', async () => {
    const calls = await openConversation(inboxAnswers, { drawer: true });
    const user = userEvent.setup();
    await user.click(await screen.findByText('Record event', { selector: 'summary' }));
    const form = await screen.findByRole('form', { name: 'Record event' });
    const select = within(form).getByLabelText('Event');
    const submit = within(form).getByRole('button', { name: 'Record event' });
    const send = async (kind: string, payload: unknown) => {
      const before = calls.filter((c) => c.method === 'POST' && c.path.endsWith('/events')).length;
      await user.click(submit);
      await waitFor(() =>
        expect(calls.filter((c) => c.method === 'POST' && c.path.endsWith('/events'))).toHaveLength(
          before + 1,
        ),
      );
      const body = calls.filter((c) => c.method === 'POST' && c.path.endsWith('/events')).slice(-1)[0]?.body;
      expect(body).toEqual({
        kind,
        idempotency_key: expect.stringMatching(
          /^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/,
        ),
        payload,
      });
      await waitFor(() => expect(submit).toBeEnabled());
    };
    await user.selectOptions(select, 'call_made');
    await user.click(within(form).getByLabelText('Call connected'));
    await send('call_made', { connected: true });
    for (const kind of ['appointment_booked', 'meeting_held', 'quote_accepted']) {
      await user.selectOptions(select, kind);
      await send(kind, {});
    }
    await user.selectOptions(select, 'won');
    await user.type(within(form).getByLabelText('Product'), 'Danışmanlık');
    await user.type(within(form).getByLabelText('Amount'), '125');
    await send('won', { product: 'Danışmanlık', amount_minor: 12500, currency: 'TRY' });
    await user.selectOptions(select, 'lost');
    await user.selectOptions(within(form).getByLabelText('Lost reason'), 'fiyat');
    await send('lost', { reason_key: 'fiyat' });
    await user.selectOptions(select, 'snoozed');
    fireEvent.change(within(form).getByLabelText('Snooze until (local time)'), {
      target: { value: '2099-12-01T10:30' },
    });
    await send('snoozed', { until: new Date('2099-12-01T10:30').toISOString() });
    const keys = calls
      .filter((c) => c.path.endsWith('/events'))
      .map((c) => (c.body as { idempotency_key: string }).idempotency_key);
    expect(new Set(keys).size).toBe(keys.length);
  });

  it('says why a merge can no longer be done or undone, before it is pressed', async () => {
    await openConversation({
      ...inboxAnswers,
      'GET /api/inbox/merges': [{ ...merge, blocked: 'two_open_journeys' }, { ...merge, id: 'merge-2', status: 'applied', blocked: 'undo_expired' }],
    }, { drawer: true });
    await userEvent.click(await screen.findByText('Merges', { selector: 'summary', exact: false }));
    expect(await screen.findByRole('button', { name: 'Merge' })).toBeDisabled();
    expect(screen.getByText(en.inbox.fence.two_open_journeys)).toBeVisible();
    expect(screen.getByText(en.inbox.fence.undo_expired)).toBeVisible();
    expect(screen.queryByRole('button', { name: 'Undo merge' })).not.toBeInTheDocument();
  });

  it('merge_banner_and_confirm', async () => {
    const answers = {
      ...inboxAnswers,
      'GET /api/inbox/merges': [merge],
      'POST /api/inbox/merges/merge-1/apply': { ...merge, status: 'applied' },
      'POST /api/inbox/merges/merge-1/undo': { ...merge, status: 'undone' },
    };
    const calls = await openConversation(answers, { drawer: true });
    const user = userEvent.setup();
    await user.click(await screen.findByText('Merges', { selector: 'summary', exact: false }));
    const apply = await screen.findByRole('button', { name: 'Merge' });
    answers['GET /api/inbox/merges'] = [{ ...merge, status: 'applied' }];
    await user.click(apply);
    await waitFor(() =>
      expect(calls.find((c) => c.path.endsWith('/apply'))?.body).toEqual({ keep: 'person-1' }),
    );
    answers['GET /api/inbox/merges'] = [{ ...merge, status: 'applied' }];
    await user.click(await screen.findByRole('button', { name: 'Undo merge' }));
    const dialog = await screen.findByRole('dialog');
    const confirm = within(dialog).getByRole('button', { name: 'Undo' });
    expect(confirm).toBeDisabled();
    await user.type(within(dialog).getByRole('textbox'), 'wrong');
    expect(confirm).toBeDisabled();
    expect(calls.some((c) => c.path.endsWith('/undo'))).toBe(false);
    await user.clear(within(dialog).getByRole('textbox'));
    await user.type(within(dialog).getByRole('textbox'), 'UNDO');
    await user.click(confirm);
    await waitFor(() => expect(calls.find((c) => c.path.endsWith('/undo'))?.body).toEqual({ confirm: true }));
  });

  it('unsnoozes a snoozed conversation', async () => {
    const snoozed = { ...conversation, state: { snoozed: { until: '2026-12-01T09:00:00Z' } } };
    const calls = await openConversation({ ...inboxAnswers, 'GET /api/inbox/conversations/conv-1': snoozed });
    // The header says it is snoozed; the drawer holds the snooze and its undoing.
    expect(screen.getByTestId('snoozed-note')).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Unsnooze' })).not.toBeInTheDocument();
    await openDrawer();
    const user = userEvent.setup();
    await user.click(screen.getByRole('button', { name: 'Unsnooze' }));
    await waitFor(() =>
      expect(calls.some((c) => c.method === 'POST' && c.path.endsWith('/unsnooze'))).toBe(true),
    );
  });

  it('shows the actual reply fence reason', async () => {
    await openConversation({
      ...inboxAnswers,
      'POST /api/inbox/conversations/conv-1/reply': withStatus(403, {
        code: 'FORBIDDEN',
        message: 'internal',
        details: { reason: 'reply_window_closed' },
      }),
    });
    const user = userEvent.setup();
    await user.type(screen.getByLabelText('Your reply'), 'Merhaba');
    await user.click(screen.getByRole('button', { name: 'Send reply' }));
    expect(await screen.findByText('The reply window for this channel has closed.')).toBeVisible();
    expect(screen.getByLabelText('Your reply')).toBeDisabled();
  });

  describe('a conversation whose reply window has closed', () => {
    const until = '2026-10-24T10:00:00Z';
    const phone = { way: 'phone', tool: 'jeeta_devices_chat_send', app: 'whatsapp', to: '+905321234567', phone: 'phone-1' };
    const closedWith = (ways?: unknown[]) => ({
      ...inboxAnswers,
      'GET /api/inbox/conversations/conv-1': {
        ...conversation,
        reply: { open: false, reason: 'reply_window_closed', until, ...(ways ? { ways } : {}) },
      },
    });

    it('says so before anything is typed, and leaves no field to type in without a way', async () => {
      mockFetch(closedWith());
      renderAt('/inbox/conv-1');
      expect(await screen.findByTestId('reply-closed')).toHaveTextContent(/Closed .*24.*opens when they write/);
      expect(screen.queryByLabelText('Your reply')).not.toBeInTheDocument();
      expect(screen.queryByRole('button', { name: 'Send reply' })).not.toBeInTheDocument();
    });

    it('sends from the workspace phone, and links the conversation that is still open', async () => {
      const calls = await openConversation({
        ...closedWith([phone, { way: 'conversation', conversation_id: 'conv-2', channel: 'email' }]),
        'POST /api/devices/chat-send': { phone: 'phone-1', app: 'whatsapp', steps: [] },
        'POST /api/inbox/journeys/journey-1/notes': {},
      });
      expect(screen.getByRole('link', { name: 'Reply on Email' })).toHaveAttribute('href', '/inbox/conv-2');
      const user = userEvent.setup();
      await user.type(screen.getByLabelText('Your reply'), 'Merhaba');
      await user.click(screen.getByRole('button', { name: 'Send from phone' }));
      await waitFor(() => expect(screen.getByLabelText('Your reply')).toHaveValue(''));
      expect(calls.find((c) => c.path === '/api/devices/chat-send')?.body).toEqual({ app: 'whatsapp', to: phone.to, text: 'Merhaba', phone: 'phone-1' });
      expect(calls.some((c) => c.method === 'POST' && c.path.endsWith('/reply'))).toBe(false);
    });

    it('writes first with a template Meta approved, filled and shown before it goes', async () => {
      const template = (name: string, category: string, rest: object = {}) => ({ id: name, name, language: 'en', category, status: 'approved', body: 'Hello {{customer_name}}, your {{item}} is ready.', variables: ['customer_name', 'item'], usable: true, ...rest });
      const way = { way: 'template', tool: 'jeeta_inbox_reply', list_tool: 'jeeta_inbox_whatsapp_templates_list', categories: [
        { category: 'utility', intent: 'reply', open: true },
        { category: 'marketing', intent: 'commercial', open: false, reason: 'IZIN_YOK' },
      ] };
      const calls = mockFetch({
        ...closedWith([way]),
        'GET /api/inbox/whatsapp-templates': { accounts: [{ capability_id: conversation.capability_id, name: 'Support', templates: [
          template('new_year', 'marketing'),
          template('order_ready', 'utility'),
          template('review_me', 'utility', { status: 'pending', usable: false, reason: 'template_not_approved' }),
        ] }] },
        'POST /api/inbox/conversations/conv-1/reply': { message_id: 'message-9', state: 'sent' },
      });
      renderAt('/inbox/conv-1');
      const user = userEvent.setup();
      await user.click(await screen.findByRole('button', { name: 'Send a template' }));
      const dialog = await screen.findByRole('dialog');
      // The first look is at one that can go; one still at Meta is not offered.
      const pick = await within(dialog).findByLabelText('Template');
      expect(pick).toHaveValue('order_ready/en');
      expect(within(pick).getAllByRole('option')).toHaveLength(2);
      const send = within(dialog).getByRole('button', { name: 'Send' });
      expect(send).toBeDisabled();
      const name = (within(dialog).getByLabelText('customer name') as HTMLInputElement).value;
      expect(name).not.toBe('');
      await user.type(within(dialog).getByLabelText('item'), 'order');
      expect(within(dialog).getByTestId('template-preview')).toHaveTextContent(`Hello ${name}, your order is ready.`);

      // An offer to somebody silent for long says why it cannot go, before anybody presses.
      await user.selectOptions(pick, 'new_year/en');
      expect(within(dialog).getByText(/needs this person’s recorded consent/)).toBeVisible();
      expect(send).toBeDisabled();

      await user.selectOptions(pick, 'order_ready/en');
      await user.click(send);
      await waitFor(() => expect(screen.queryByRole('dialog')).not.toBeInTheDocument());
      expect(calls.filter((c) => c.method === 'POST').map((c) => c.body)).toEqual([
        { template: { name: 'order_ready', language: 'en', values: { customer_name: name, item: 'order' } }, intent: 'reply', request_key: expect.any(String) },
      ]);
    });

    it('keeps the text when the phone could not send it', async () => {
      await openConversation({
        ...closedWith([phone]),
        'POST /api/devices/chat-send': withStatus(409, { code: 'CONFLICT', message: 'internal', details: { reason: 'phone_send_failed', step: 'press_send' } }),
      });
      const user = userEvent.setup();
      await user.type(screen.getByLabelText('Your reply'), 'Merhaba');
      await user.click(screen.getByRole('button', { name: 'Send from phone' }));
      expect(await screen.findByText(/The phone did not confirm the send/)).toBeVisible();
      expect(screen.getByLabelText('Your reply')).toHaveValue('Merhaba');
    });

    it('offers no send on a held draft, and puts its words in the composer instead', async () => {
      const listed = inboxAnswers['GET /api/inbox/conversations/conv-1/messages'] as { items: object[] };
      const draft = { ...listed.items[0], id: 'message-2', direction: 'outbound', author: 'system', body: 'Hazır metin', status: 'queued', held: 'outbox-1' };
      await openConversation({
        ...closedWith([phone]),
        'GET /api/inbox/conversations/conv-1/messages': { items: [...listed.items, draft], next_cursor: null },
      });
      const held = await screen.findByTestId('held-in-thread');
      expect(within(held).getAllByRole('button').map((b) => b.textContent)).toEqual(['Use as my text', 'Discard']);
      await userEvent.click(within(held).getByRole('button', { name: 'Use as my text' }));
      expect(screen.getByLabelText('Your reply')).toHaveValue('Hazır metin');
    });

    it('offers no send on a draft the conversation moved on from', async () => {
      const listed = inboxAnswers['GET /api/inbox/conversations/conv-1/messages'] as { items: object[] };
      const draft = { ...listed.items[0], id: 'message-2', direction: 'outbound', author: 'system', body: 'Hazır metin', status: 'queued', held: 'outbox-1', held_stale: true };
      await openConversation({ ...inboxAnswers, 'GET /api/inbox/conversations/conv-1/messages': { items: [...listed.items, draft], next_cursor: null } });
      const held = await screen.findByTestId('held-in-thread');
      expect(within(held).getByText('The conversation moved on since this was written')).toBeVisible();
      expect(within(held).getAllByRole('button').map((b) => b.textContent)).toEqual(['Discard']);
    });

    it('is marked in the list while the customer waits', async () => {
      mockFetch({
        ...inboxAnswers,
        'GET /api/inbox/conversations': { items: [{ ...conversation, reply: { open: false, reason: 'reply_window_closed', until } }], next_cursor: null },
      });
      renderAt('/inbox');
      expect(await screen.findByTestId('mark-cannot-reply')).toHaveTextContent('Reply closed');
    });
  });

  it.each([true, false])('Lost inbound reopening obeys manager permission (%s)', async (manage) => {
    const lost = { ...journey, status: 'lost' };
    const calls = await openConversation({
      ...inboxAnswers,
      'GET /api/auth/me': manage
        ? inboxMe
        : {
            ...inboxMe,
            memberships: [
              { ...inboxMe.memberships[0], role_key: 'rep', permissions: ['workspace.read', 'inbox.work'] },
            ],
          },
      'GET /api/inbox/conversations/conv-1/context': { ...context, journey: lost, prohibitions: ['lost'] },
      'GET /api/inbox/journeys/journey-1': { journey: lost, events: [], tasks: [], notes: [] },
    });
    expect(screen.getByLabelText('Your reply')).toBeDisabled();
    await openDrawer();
    if (manage) {
      await userEvent.click(await screen.findByRole('button', { name: 'Reopen?' }));
      await waitFor(() =>
        expect(calls.find((c) => c.path.endsWith('/events'))?.body).toEqual({
          kind: 'reopened',
          idempotency_key: expect.any(String),
          payload: {},
        }),
      );
    } else expect(screen.queryByRole('button', { name: 'Reopen?' })).not.toBeInTheDocument();
  });
});

it('Inbox owner, task and note forms send exact bodies', async () => {
  const calls = await openConversation({
    ...inboxAnswers,
    'POST /api/inbox/journeys/journey-1/owner': journey,
    'POST /api/inbox/journeys/journey-1/tasks': {},
    'POST /api/inbox/journeys/journey-1/notes': {},
  }, { drawer: true });
  const user = userEvent.setup();
  await user.selectOptions(await screen.findByLabelText('Journey owner'), '');
  await waitFor(() => expect(calls.find((c) => c.path.endsWith('/owner'))?.body).toEqual({ user_id: null }));
  await user.click(screen.getByText('Add task', { selector: 'summary' }));
  await user.type(screen.getByLabelText('Task title'), 'Tekrar ara');
  fireEvent.change(screen.getByLabelText('Due date (local time)'), {
    target: { value: '2026-12-01T10:30' },
  });
  await user.click(screen.getByRole('button', { name: 'Add task' }));
  await waitFor(() =>
    expect(calls.find((c) => c.method === 'POST' && c.path.endsWith('/tasks'))?.body).toEqual({
      title: 'Tekrar ara',
      due_at: new Date('2026-12-01T10:30').toISOString(),
      assignee: null,
    }),
  );
  await user.click(screen.getByText('Add note', { selector: 'summary' }));
  await user.type(screen.getByLabelText('New note'), 'Öğleden sonra uygun.');
  await user.click(screen.getByRole('button', { name: 'Add note' }));
  await waitFor(() =>
    expect(calls.find((c) => c.path.endsWith('/notes'))?.body).toEqual({ text: 'Öğleden sonra uygun.' }),
  );
});

it('keeps existing follow-up work visible while secondary forms open on demand and retain drafts', async () => {
  await openConversation({ ...inboxAnswers,
    'GET /api/inbox/merges': [merge],
    'GET /api/inbox/journeys/journey-1': { journey, events: [], notes: [], tasks: [
      { id: 'task-open', title: 'Bugün teklif dönüşünü kontrol et', status: 'open', due_at: '2026-12-01T10:30:00Z', assignee: null },
    ] },
  }, { drawer: true });
  expect(await screen.findByText('Bugün teklif dönüşünü kontrol et')).toBeVisible();
  expect(screen.getByRole('button', { name: 'Complete' })).toBeVisible();
  expect(await screen.findByRole('button', { name: 'Merge' })).not.toBeVisible();
  expect(screen.getByRole('textbox', { name: 'Your reply' })).toBeVisible();
  expect(screen.getByRole('form', { name: 'Record event' })).not.toBeVisible();
  expect(screen.getByRole('form', { name: 'Add task' })).not.toBeVisible();
  const user = userEvent.setup();
  const addTask = screen.getByText('Add task', { selector: 'summary' });
  await user.click(addTask);
  await user.type(screen.getByLabelText('Task title'), 'Taslak takip işi');
  await user.click(addTask);
  expect(screen.getByRole('form', { name: 'Add task' })).not.toBeVisible();
  await user.click(addTask);
  expect(screen.getByLabelText('Task title')).toHaveValue('Taslak takip işi');
});

it('leads from an open conversation back to the list it came from, search kept', async () => {
  mockFetch(inboxAnswers);
  const { router } = renderAt('/inbox/conv-1?platform=whats_app');
  await screen.findByRole('textbox', { name: 'Your reply' });
  // On a phone the conversation covers the list: its arrow is the way back.
  await userEvent.setup().click(screen.getAllByRole('link', { name: 'Inbox' }).find((a) => !a.closest('aside'))!);
  expect(router.state.location.pathname + router.state.location.search).toBe('/inbox?platform=whats_app');
});

it('Inbox merges page refuses suggestions and reports guarded undo conflicts', async () => {
  const answers = {
    ...inboxAnswers,
    'GET /api/inbox/merges': [merge, { ...merge, id: 'merge-2', status: 'applied' }],
    'POST /api/inbox/merges/merge-1/refuse': { ...merge, status: 'refused' },
    'POST /api/inbox/merges/merge-2/undo': withStatus(409, {
      code: 'CONFLICT',
      message: 'internal',
      details: { reason: 'edited_after_merge' },
    }),
  };
  const calls = mockFetch(answers);
  renderAt('/inbox/merges');
  const user = userEvent.setup();
  await user.click(await screen.findByRole('button', { name: 'Refuse' }));
  await waitFor(() =>
    expect(calls.some((c) => c.method === 'POST' && c.path.endsWith('/refuse'))).toBe(true),
  );
  await user.click(screen.getByRole('button', { name: 'Undo merge' }));
  const dialog = await screen.findByRole('dialog');
  await user.type(within(dialog).getByRole('textbox'), 'UNDO');
  await user.click(within(dialog).getByRole('button', { name: 'Undo' }));
  expect(
    await within(dialog).findByText('The keeper changed, so this merge cannot be undone.'),
  ).toBeVisible();
});

it('Inbox task links resolve the actual journey and allow completion', async () => {
  const task = {
    id: 'task-1',
    journey_id: journey.id,
    title: 'Teklif takibi',
    due_at: '2026-10-23T10:00:00Z',
    assignee: null,
    status: 'open',
  };
  const calls = mockFetch({
    ...inboxAnswers,
    'GET /api/inbox/tasks': [task],
    'GET /api/inbox/journeys/journey-1': { journey, events: [], tasks: [task], notes: [] },
    'POST /api/inbox/tasks/task-1/complete': { ...task, status: 'done' },
  });
  renderAt('/inbox?task=task-1');
  await openDrawer();
  expect(await screen.findByText('Teklif takibi')).toBeVisible();
  await userEvent.click(screen.getByRole('button', { name: 'Complete' }));
  await waitFor(() =>
    expect(calls.some((c) => c.method === 'POST' && c.path === '/api/inbox/tasks/task-1/complete')).toBe(
      true,
    ),
  );
});

it('has no people list of its own: an old link to the Kişiler page opens the inbox', async () => {
  mockFetch(inboxAnswers);
  const { router } = renderAt('/people');
  await waitFor(() => expect(router.state.location.pathname).toBe('/inbox'));
  expect(router.state.location.search).toBe('');
  expect(await screen.findAllByTestId('conversation-row')).not.toHaveLength(0);
  expect(screen.queryByRole('link', { name: 'People' })).not.toBeInTheDocument();
});

it('Inbox search opens person conversations', async () => {
  const calls = mockFetch(inboxAnswers);
  renderAt('/inbox');
  const user = userEvent.setup();
  await user.type(await screen.findByLabelText('Search people'), 'Deniz');
  await waitFor(() =>
    expect(
      calls.some((c) => c.path === '/api/inbox/people' && new URLSearchParams(c.search).get('q') === 'Deniz'),
    ).toBe(true),
  );
  await user.click(await screen.findByRole('link', { name: /Deniz Örnek/ }));
  expect(await screen.findByRole('heading', { name: 'Deniz Örnek' })).toBeVisible();
  expect(
    screen
      .getAllByRole('link', { name: /Deniz Örnek.*WhatsApp/ })
      .some((link) => link.getAttribute('href') === '/inbox/conv-1'),
  ).toBe(true);
});

it('Inbox does not fetch protected resources without InboxWork', async () => {
  const calls = mockFetch({
    ...inboxAnswers,
    'GET /api/auth/me': {
      ...inboxMe,
      memberships: [{ ...inboxMe.memberships[0], permissions: ['workspace.read'] }],
    },
  });
  renderAt('/inbox/conv-1');
  await screen.findByRole('alert');
  expect(calls.filter((c) => c.path.startsWith('/api/inbox/'))).toEqual([]);
});

it('Inbox names an unnamed contact by its channel and the end of its id, never by a uuid', async () => {
  const unnamed = { ...person, display_name: '', first_touch: { ...person.first_touch, source: { channel: 'messenger' } } };
  const messenger = { ...conversation, kind_key: 'messenger' };
  const identity = {
    id: 'identity-1',
    workspace_id: WS_ID,
    person_id: person.id,
    channel: 'messenger',
    value_normalized: '1175657112297652:27325092857145601',
    value_display: '27325092857145601',
    active: true,
    first_seen_at: '2026-10-23T10:00:00Z',
  };
  await openConversation({
    ...inboxAnswers,
    'GET /api/inbox/conversations': { items: [messenger], next_cursor: null },
    'GET /api/inbox/conversations/conv-1': messenger,
    'GET /api/inbox/conversations/conv-1/context': { ...context, person: unnamed },
    'GET /api/inbox/people/person-1': { person: unnamed, identities: [identity], open_journey: journey, conversations: [messenger] },
  });
  const thread = await screen.findByRole('heading', { level: 2, name: 'Messenger contact · …5601' });
  expect(thread).toBeVisible();
  expect(await screen.findByRole('link', { name: /Messenger contact · …5601/ })).toBeVisible();
  expect(document.body.textContent).not.toContain(person.id);
});

describe('The inbox list, with comments', () => {
  const HOUR = 3_600_000;
  const inHours = (hours: number) => new Date(Date.now() + hours * HOUR).toISOString();
  const publicConversation = {
    ...conversation,
    id: 'conv-2',
    capability_id: 'cap-ig',
    kind_key: 'instagram',
    executor: 'agent',
    surface: 'public',
    channel: 'instagram_comment',
    owed_items: 2,
    next_deadline: null,
    held_replies: 0,
  };
  const rows = [
    { ...conversation, id: 'conv-dm', surface: 'private', channel: 'whats_app', owed_items: 0, next_deadline: null, held_replies: 0 },
    { ...publicConversation, id: 'conv-fb', kind_key: 'facebook_page', channel: 'facebook_comment', next_deadline: inHours(1), owed_items: 1 },
    { ...publicConversation, id: 'conv-c', next_deadline: inHours(30), held_replies: 1 },
  ];

  it('marks each row in Tümü with its platform and counts what the comments owe', async () => {
    mockFetch({ ...inboxAnswers, 'GET /api/inbox/conversations': { items: rows, next_cursor: null } });
    renderAt('/inbox');
    const list = await screen.findByRole('region', { name: 'All' });
    await within(list).findAllByText('Deniz Örnek');
    const links = within(list).getAllByTestId('conversation-row');
    expect(links.map((a) => a.textContent)).toEqual([
      expect.stringContaining('· WhatsApp'),
      expect.stringContaining('· Comments'),
      expect.stringContaining('· Comments'),
    ]);
    expect(within(list).getByText('1 waiting')).toBeInTheDocument();
    expect(within(list).getByText('1 awaiting approval')).toBeInTheDocument();
    expect(within(list).queryByText('DM')).not.toBeInTheDocument();
  });

  it('marks a conversation the agent keeps that needs the owner, in the newest-first list of everything', async () => {
    const kept = { ...rows[0], id: 'conv-kept', executor: 'agent', state: 'theirs', owner_items: 1 };
    const calls = mockFetch({ ...inboxAnswers, 'GET /api/inbox/conversations': { items: [kept, rows[0]], next_cursor: null } });
    renderAt('/inbox');
    await screen.findAllByText('Deniz Örnek');
    const marks = screen.getAllByTestId('needs-you');
    expect(marks).toHaveLength(1);
    expect(marks[0]).toHaveTextContent('Needs you');
    expect(marks[0].closest('a')).toHaveAttribute('href', '/inbox/conv-kept');
    const read = calls.find((c) => c.method === 'GET' && c.path === '/api/inbox/conversations');
    expect(Object.fromEntries(new URLSearchParams(read?.search))).toEqual({ queue: 'all', order: 'latest' });
  });

  it('deadline_countdown_turns_red_under_two_hours', async () => {
    mockFetch({ ...inboxAnswers, 'GET /api/inbox/conversations': { items: rows, next_cursor: null } });
    renderAt('/inbox');
    await screen.findAllByText('Deniz Örnek');
    const deadlines = screen.getAllByTestId('deadline');
    expect(deadlines.map((d) => d.dataset.urgent)).toEqual(['true', 'false']);
    expect(deadlines[0]).toHaveTextContent(/^\d+ min left$/);
    expect(deadlines[1]).toHaveTextContent(/^1 d \d+ h left$/);
  });

  it('opens the held replies from one control in the list header that shows their count', async () => {
    mockFetch({
      ...inboxAnswers,
      'GET /api/inbox/pending': {
        ours: [],
        reopen_questions: [],
        merges: [],
        tasks_due: [],
        public_due: [],
        approvals: [
          { outbox_id: 'held-1', conversation_id: 'conv-2', item_id: '1', deadline: inHours(5) },
          { outbox_id: 'held-2', conversation_id: 'conv-1', item_id: '2', deadline: null },
        ],
      },
    });
    renderAt('/inbox?platform=whats_app');
    const user = userEvent.setup();
    const control = await screen.findByTestId('approvals-control');
    expect(control).toHaveAccessibleName('Awaiting approval: 2');
    expect(control).toHaveAttribute('aria-pressed', 'false');
    // Not a category: the platform filter holds platforms only.
    const menu = await platformMenu(user);
    expect(within(menu).queryByText('Awaiting approval')).not.toBeInTheDocument();
    await user.keyboard('{Escape}');
    await user.click(control);
    expect(control).toHaveAttribute('aria-pressed', 'true');
    const approval = (await screen.findAllByTestId('approval'))[0];
    expect(approval).toHaveAttribute('href', '/inbox/conv-2?platform=whats_app');
    expect(within(approval).getByTestId('deadline')).toHaveTextContent(/left$/);
    expect(screen.getByRole('region', { name: 'Awaiting approval' })).toBeInTheDocument();
    // A platform closes the held replies again.
    await user.click(within(await platformMenu(user)).getByRole('menuitemcheckbox', { name: 'All' }));
    expect(await screen.findByRole('region', { name: 'All' })).toBeInTheDocument();
    expect(screen.queryByTestId('approval')).not.toBeInTheDocument();
  });

  it('shows no approvals control while nothing waits for approval', async () => {
    mockFetch(inboxAnswers);
    renderAt('/inbox');
    await screen.findAllByTestId('conversation-row');
    expect(screen.queryByTestId('approvals-control')).not.toBeInTheDocument();
  });
});

describe('The inbox by platform', () => {
  const platform = (key: string, connected = true, conversations = 1) => ({ platform: key, channels: [key], connected, conversations });
  const row = (id: string, extra: Record<string, unknown> = {}) => ({
    ...conversation,
    id,
    surface: 'private',
    channel: 'whats_app',
    owed_items: 0,
    next_deadline: null,
    held_replies: 0,
    ...extra,
  });
  const preview = (body: Partial<{ marker: string; text: string; direction: string }>) => ({
    direction: 'inbound',
    at: '2026-10-23T10:00:00Z',
    text: '',
    ...body,
  });
  const reads = (calls: { method: string; path: string; search: string }[]) =>
    calls.filter((c) => c.method === 'GET' && c.path === '/api/inbox/conversations').map((c) => Object.fromEntries(new URLSearchParams(c.search)));

  it('lists Tümü and then the platforms the server names, in its order, a new one included', async () => {
    mockFetch({
      ...inboxAnswers,
      'GET /api/inbox/platforms': { items: [platform('whats_app'), platform('email', false, 3), platform('comments'), platform('x_dm', true, 0)] },
    });
    renderAt('/inbox');
    // The platforms are a filter beside the list, not a column of their own.
    expect(screen.queryByRole('navigation', { name: 'Platforms' })).not.toBeInTheDocument();
    expect(await screen.findByTestId('platform-filter')).toHaveAccessibleName('Platform filter: All');
    const menu = await platformMenu(userEvent.setup());
    await within(menu).findByRole('menuitemcheckbox', { name: /^Comments/ });
    expect(within(menu).getAllByRole('menuitemcheckbox').map((b) => b.textContent)).toEqual(['All', 'WhatsApp', 'Email (Not connected)', 'Comments', 'x dm']);
    expect(within(menu).getByRole('menuitemcheckbox', { name: 'All' })).toHaveAttribute('aria-checked', 'true');
    expect(within(menu).queryByRole('menuitemcheckbox', { name: /Instagram/ })).not.toBeInTheDocument();
    expect(within(menu).queryByRole('menuitemcheckbox', { name: /Ours|Unassigned|Snoozed|Awaiting approval/ })).not.toBeInTheDocument();
  });

  it('lists TikTok after Messenger by its name and its own mark', async () => {
    mockFetch({
      ...inboxAnswers,
      'GET /api/inbox/platforms': { items: [platform('whats_app'), platform('messenger'), platform('tiktok_dm', true, 2), platform('email')] },
    });
    renderAt('/inbox');
    const menu = await platformMenu(userEvent.setup());
    const tiktok = await within(menu).findByRole('menuitemcheckbox', { name: 'TikTok' });
    expect(within(menu).getAllByRole('menuitemcheckbox').map((b) => b.textContent)).toEqual(['All', 'WhatsApp', 'Messenger', 'TikTok', 'Email']);
    // Its mark is TikTok's note, not the generic speech bubble a key without a mark gets.
    expect(tiktok.querySelector('svg')).toHaveClass('lucide-tiktok-mark');
  });

  it('filters by the platform chosen, keeps it in the address, and reads it back after a reload', async () => {
    const calls = mockFetch({ ...inboxAnswers, 'GET /api/inbox/platforms': { items: [platform('whats_app'), platform('comments')] } });
    const { router } = renderAt('/inbox');
    const user = userEvent.setup();
    await user.click(await within(await platformMenu(user)).findByRole('menuitemcheckbox', { name: 'Comments' }));
    await waitFor(() => expect(reads(calls)).toContainEqual({ queue: 'all', order: 'latest', platform: 'comments' }));
    expect(screen.getByTestId('platform-filter')).toHaveAccessibleName('Platform filter: Comments');
    expect(within(await platformMenu(user)).getByRole('menuitemcheckbox', { name: 'Comments' })).toHaveAttribute('aria-checked', 'true');
    await user.keyboard('{Escape}');
    expect(router.state.location.search).toBe('?platform=comments');
    expect(await screen.findByRole('region', { name: 'Comments' })).toBeInTheDocument();
    // A row keeps the platform on its link, so the list stays where it was.
    const link = (await screen.findAllByTestId('conversation-row'))[0];
    expect(link).toHaveAttribute('href', '/inbox/conv-1?platform=comments');
    // Inside one platform a row carries no platform mark.
    expect(link.textContent).not.toContain('· WhatsApp');
    // Back to everything: the parameter goes.
    await user.click(within(await platformMenu(user)).getByRole('menuitemcheckbox', { name: 'All' }));
    await waitFor(() => expect(router.state.location.search).toBe(''));

    // A reload of a deep link: the conversation opens and the platform is still the one chosen.
    const again = mockFetch({ ...inboxAnswers, 'GET /api/inbox/platforms': { items: [platform('whats_app'), platform('comments')] } });
    renderAt('/inbox/conv-1?platform=comments');
    await screen.findByRole('textbox', { name: 'Your reply' });
    await waitFor(() => expect(reads(again)).toContainEqual({ queue: 'all', order: 'latest', platform: 'comments' }));
  });

  it('is worked with the keyboard: a platform is chosen with Enter, a row opened from the list', async () => {
    const calls = mockFetch({ ...inboxAnswers, 'GET /api/inbox/platforms': { items: [platform('whats_app'), platform('sms')] } });
    const { router } = renderAt('/inbox');
    const user = userEvent.setup();
    const filter = await screen.findByTestId('platform-filter');
    filter.focus();
    await user.keyboard('{Enter}');
    const menu = await screen.findByRole('menu');
    await within(menu).findByRole('menuitemcheckbox', { name: 'SMS' });
    // Down from "Tümü": WhatsApp, then SMS.
    await user.keyboard('{ArrowDown}{ArrowDown}{Enter}');
    await waitFor(() => expect(reads(calls)).toContainEqual({ queue: 'all', order: 'latest', platform: 'sms' }));
    expect(filter).toHaveAccessibleName('Platform filter: SMS');
    const link = (await screen.findAllByTestId('conversation-row'))[0];
    link.focus();
    await user.keyboard('{Enter}');
    await waitFor(() => expect(router.state.location.pathname).toBe('/inbox/conv-1'));
    expect(router.state.location.search).toBe('?platform=sms');
  });

  it('refreshes only the head of the list every 30 seconds and puts a conversation that moved on top', async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    try {
      const [a, b, c, d, e, f] = ['a', 'b', 'c', 'd', 'e', 'f'].map((id) => row('conv-' + id, { preview: preview({ text: id.toUpperCase() }) }));
      const head = 'GET /api/inbox/conversations?queue=all&order=latest';
      const answers: Record<string, unknown> = {
        ...inboxAnswers,
        [head]: { items: [a, b], next_cursor: 'l2/conv-b' },
        'GET /api/inbox/conversations?queue=all&order=latest&cursor=l2%2Fconv-b': { items: [c, d], next_cursor: 'l2/conv-d' },
        'GET /api/inbox/conversations?queue=all&order=latest&cursor=l2%2Fconv-d': { items: [e, f], next_cursor: null },
      };
      const calls = mockFetch(answers);
      renderAt('/inbox');
      const order = () => screen.getAllByTestId('preview').map((p) => p.textContent);
      await screen.findByText('A');
      fireEvent.click(await screen.findByRole('button', { name: 'Load more' }));
      await screen.findByText('D');
      fireEvent.click(await screen.findByRole('button', { name: 'Load more' }));
      await screen.findByText('F');
      expect(order()).toEqual(['A', 'B', 'C', 'D', 'E', 'F']);
      // F's customer writes again: the head of the list has it on top.
      answers[head] = { items: [{ ...f, last_inbound_at: new Date().toISOString(), preview: preview({ text: 'Bir sorum daha var' }) }, a], next_cursor: 'l2/conv-a' };
      const before = reads(calls).length;
      await vi.advanceTimersByTimeAsync(30_000);
      await waitFor(() => expect(order()).toEqual(['Bir sorum daha var', 'A', 'B', 'C', 'D', 'E']));
      // One request, for the head; the three loaded pages stay.
      expect(reads(calls).slice(before)).toEqual([{ queue: 'all', order: 'latest' }]);
      expect(screen.queryByRole('button', { name: 'Load more' })).not.toBeInTheDocument();
    } finally {
      vi.useRealTimers();
    }
  });

  it('shows a conversation once when the next page repeats it, as the later read has it', async () => {
    const a = row('conv-a', { preview: preview({ text: 'A' }) });
    const b = row('conv-b', { preview: preview({ text: 'B' }) });
    const c = row('conv-c', { preview: preview({ text: 'C' }) });
    const calls = mockFetch({
      ...inboxAnswers,
      'GET /api/inbox/conversations?queue=all&order=latest': { items: [a, b], next_cursor: 'l2/conv-b' },
      // B's time went down meanwhile (an older message time written back): it comes again, lower.
      'GET /api/inbox/conversations?queue=all&order=latest&cursor=l2%2Fconv-b': {
        items: [{ ...b, preview: preview({ text: 'B, daha eski' }) }, c],
        next_cursor: null,
      },
    });
    renderAt('/inbox');
    const user = userEvent.setup();
    await screen.findByText('A');
    await user.click(await screen.findByRole('button', { name: 'Load more' }));
    await screen.findByText('C');
    expect(screen.getAllByTestId('preview').map((p) => p.textContent)).toEqual(['A', 'B, daha eski', 'C']);
    expect(reads(calls).at(-1)).toEqual({ queue: 'all', order: 'latest', cursor: 'l2/conv-b' });
  });

  it('previews the latest message in words, never as its stored marker', async () => {
    const rows = [
      row('p-image', { preview: preview({ marker: '[image]', text: 'Kırmızı olanı' }) }),
      row('p-photo', { preview: preview({ marker: '[image]' }) }),
      row('p-doc', { preview: preview({ marker: '[document: teklif.pdf]' }) }),
      row('p-reaction', { preview: preview({ marker: '[reaction: 👍]' }) }),
      row('p-deleted', { preview: preview({ marker: '[deleted]' }) }),
      row('p-story', { preview: preview({ marker: '[story mention]' }) }),
      row('p-reel', { preview: preview({ marker: '[reel: Yeni sezon]' }) }),
      row('p-place', { preview: preview({ marker: '[location: Atölye]' }) }),
      row('p-big', { preview: preview({ marker: '[email too large]', text: 'Merhaba' }) }),
      row('p-ours', { preview: preview({ direction: 'outbound', text: 'Tomorrow 14:00 uygun' }) }),
      row('p-brackets', { preview: preview({ marker: '[not a marker]', text: 've devamı' }) }),
      row('p-none', {}),
    ];
    mockFetch({ ...inboxAnswers, 'GET /api/inbox/conversations': { items: rows, next_cursor: null } });
    renderAt('/inbox');
    await screen.findByText('Photo · Kırmızı olanı');
    const previews = screen.getAllByTestId('preview');
    expect(previews.map((p) => p.textContent)).toEqual([
      'Photo · Kırmızı olanı',
      'Photo',
      'Document: teklif.pdf',
      'Reacted 👍',
      'The customer deleted this message',
      'Mentioned you in their story',
      'Reel: Yeni sezon',
      'Location: Atölye',
      'Email too large: only the text that could be read is here; its files were not kept · Merhaba',
      'Tomorrow 14:00 uygun',
      '[not a marker] ve devamı',
      'WhatsApp',
    ]);
    expect(document.body.textContent).not.toMatch(/\[(image|document|reaction|deleted)/);
    expect(within(previews[9]).getByLabelText('Outgoing message')).toBeInTheDocument();
    expect(within(previews[0]).queryByLabelText('Outgoing message')).not.toBeInTheDocument();
  });

  it('marks state on the row quietly, only where it applies', async () => {
    const soon = new Date(Date.now() + 30 * 60_000).toISOString();
    const rows = [
      row('s-ours', { state: 'ours' }),
      row('s-unassigned', { state: 'theirs', executor: { human: { user_id: null } } }),
      row('s-snoozed', { state: { snoozed: { until: '2026-12-01T09:00:00Z' } } }),
      row('s-closed', { state: 'closed', executor: { human: { user_id: null } } }),
      row('s-held', { state: 'theirs', held_replies: 1, next_deadline: soon }),
      row('s-quiet', { state: 'theirs' }),
    ];
    mockFetch({ ...inboxAnswers, 'GET /api/inbox/conversations': { items: rows, next_cursor: null } });
    renderAt('/inbox');
    await waitFor(() => expect(screen.getAllByTestId('conversation-row')).toHaveLength(6));
    const links = screen.getAllByTestId('conversation-row');
    const marks = (link: HTMLElement) =>
      Array.from(link.querySelectorAll('[data-testid^="mark"], [data-testid="deadline"], [data-testid="needs-you"]')).map((m) => m.textContent);
    expect(marks(links[0])).toEqual(['Awaits reply']);
    expect(marks(links[1])).toEqual(['Unassigned']);
    expect(marks(links[2])).toEqual([expect.stringMatching(/^Snoozed until 1 Dec/)]);
    expect(marks(links[3])).toEqual(['Closed']);
    expect(marks(links[4])).toEqual(['1 awaiting approval', expect.stringMatching(/left$/)]);
    expect(within(links[4]).getByTestId('deadline')).toHaveAttribute('data-urgent', 'true');
    expect(marks(links[5])).toEqual([]);
  });

  it('offers one filter, off by default: only the conversations waiting for a reply', async () => {
    const calls = mockFetch({
      ...inboxAnswers,
      'GET /api/inbox/conversations?queue=ours&order=latest': { items: [], next_cursor: null },
    });
    const { router } = renderAt('/inbox');
    const user = userEvent.setup();
    const toggle = await screen.findByRole('button', { name: 'Awaiting reply' });
    expect(toggle).toHaveAttribute('aria-pressed', 'false');
    await user.click(toggle);
    await waitFor(() => expect(reads(calls)).toContainEqual({ queue: 'ours', order: 'latest' }));
    expect(router.state.location.search).toBe('?waiting=1');
    expect(await screen.findByText('No conversation awaits a reply.')).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'Show everything' }));
    await waitFor(() => expect(router.state.location.search).toBe(''));
  });

  it('says nothing has arrived yet on a connected platform with no conversation', async () => {
    mockFetch({
      ...inboxAnswers,
      'GET /api/inbox/platforms': { items: [platform('whats_app'), platform('email', true, 0)] },
      'GET /api/inbox/conversations?queue=all&platform=email&order=latest': { items: [], next_cursor: null },
      'GET /api/inbox/conversations?queue=all&platform=sms&order=latest': { items: [], next_cursor: null },
    });
    renderAt('/inbox?platform=email');
    expect(await screen.findByText('Nothing has arrived on Email yet. When it does, the newest shows here on top.')).toBeInTheDocument();
    expect(screen.queryByRole('link', { name: 'Connect a channel' })).not.toBeInTheDocument();
  });

  it('says a platform that is not connected is so, and where to connect it', async () => {
    mockFetch({
      ...inboxAnswers,
      'GET /api/inbox/conversations?queue=all&platform=sms&order=latest': { items: [], next_cursor: null },
    });
    renderAt('/inbox?platform=sms');
    expect(await screen.findByText('SMS is not connected. Once you connect it, its messages show here.')).toBeInTheDocument();
    expect(screen.getByRole('link', { name: 'Connect a channel' })).toHaveAttribute('href', '/capabilities');
    // A platform the workspace does not have still shows as the chosen one.
    const sms = within(await platformMenu(userEvent.setup())).getByRole('menuitemcheckbox', { name: /^SMS/ });
    expect(sms).toHaveAttribute('aria-checked', 'true');
    expect(sms).toHaveTextContent('SMS (Not connected)');
  });

  it('does not say a platform is not connected before the platforms are known', async () => {
    mockFetch({
      ...inboxAnswers,
      'GET /api/inbox/platforms': withStatus(500, { code: 'INTERNAL', message: 'down', details: {} }),
      'GET /api/inbox/conversations?queue=all&platform=sms&order=latest': { items: [], next_cursor: null },
    });
    renderAt('/inbox?platform=sms');
    expect(await screen.findByTestId('list-empty')).toHaveTextContent('No conversations yet.');
    await within(await platformMenu(userEvent.setup())).findByRole('menuitem', { name: 'Platforms did not load, try again' });
    expect(screen.queryByText(/bağlı değil/)).not.toBeInTheDocument();
    expect(screen.queryByRole('link', { name: 'Connect a channel' })).not.toBeInTheDocument();
  });

  it('falls back to Tümü for a platform the server does not know, and drops it from the address', async () => {
    const calls = mockFetch({ ...inboxAnswers });
    const { router } = renderAt('/inbox?platform=tiktok&waiting=1');
    await waitFor(() => expect(router.state.location.search).toBe('?waiting=1'));
    const menu = await platformMenu(userEvent.setup());
    expect(within(menu).getByRole('menuitemcheckbox', { name: 'All' })).toHaveAttribute('aria-checked', 'true');
    expect(within(menu).queryByRole('menuitemcheckbox', { name: /tiktok/ })).not.toBeInTheDocument();
    await waitFor(() => expect(reads(calls)).toContainEqual({ queue: 'ours', order: 'latest' }));
    expect(reads(calls).some((q) => q.platform === 'tiktok')).toBe(false);
    expect(screen.queryByRole('alert')).not.toBeInTheDocument();
  });
});
