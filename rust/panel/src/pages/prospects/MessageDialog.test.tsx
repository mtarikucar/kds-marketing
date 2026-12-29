import { afterEach, describe, expect, it, vi } from 'vitest';
import { screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import en from '@/i18n/en.json';
import { delayed, mockFetch, renderAt, withStatus } from '@/test/render';
import { LOADED, agentsList, leadsManager, leadsMe, outreachSettings, prospectId, prospectOut, team } from '@/test/leads';
import { legacyModules } from '@/test/modules';
import { handoffUrl, isTurkishLandline } from './MessageDialog';

const ID = prospectId(1);
const live = (kind: string, name: string) => ({
  capability: { id: `cap-${kind}`, workspace_id: leadsMe.current_workspace, kind_key: kind, name, has_sealed_config: true },
  effective_status: 'verified',
});
const open = { ...outreachSettings, b2b_basis: ['email', 'sms'], b2b_channels_in_force: ['email', 'sms'] };
const promoted = {
  items: [{ outcome: 'promoted', prospect_id: ID, person_id: 'person-1', journey_id: 'journey-1', created_person: true, owner_id: null }],
};

function answers(extra: Record<string, unknown> = {}) {
  return {
    'GET /api/auth/me': leadsMe,
    'GET /api/agents': agentsList,
    'GET /api/team': team,
    'GET /api/prospects': { items: [], next: null },
    'GET /api/research/tasks': { items: [], next: null },
    [`GET /api/prospects/${ID}`]: prospectOut(1),
    'GET /api/capabilities': [live('mailbox', 'Satış posta kutusu'), live('sms_line', 'SMS line')],
    'GET /api/inbox/email-settings': open,
    'POST /api/prospects/promote': promoted,
    'POST /api/inbox/people/person-1/send': { message_id: 'm-1', state: 'sent' },
    'POST /api/inbox/journeys/journey-1/notes': { id: 'n-1' },
    // No model on the server: no draft, the field stays empty (as before drafts).
    [`POST /api/prospects/${ID}/draft`]: { draft: null, reason: 'no_model' },
    ...extra,
  };
}

async function openDialog(extra: Record<string, unknown> = {}) {
  const user = userEvent.setup();
  const calls = mockFetch(answers(extra));
  renderAt(`/prospects/${ID}`);
  await user.click(await screen.findByRole('button', { name: 'Send message' }, LOADED));
  const dialog = within(await screen.findByRole('dialog'));
  // The channels are judged once the workspace's accounts and its permission are read.
  await waitFor(() => expect(dialog.getByRole('radio', { name: 'Email' })).toBeEnabled());
  return { user, calls, dialog };
}

const posts = (calls: { method: string; path: string; body?: unknown }[], path: string) =>
  calls.filter((c) => c.method === 'POST' && c.path === path);

afterEach(() => vi.restoreAllMocks());

describe('MessageDialog', () => {
  it('sends the first email through the inbox: the prospect is taken into contact, then the message goes with its subject', async () => {
    const { user, calls, dialog } = await openDialog();
    expect(dialog.getByRole('radio', { name: 'Email' })).toBeChecked();
    expect(dialog.getByText('Sent through “Satış posta kutusu”')).toBeInTheDocument();
    const send = dialog.getByRole('button', { name: 'Send' });
    expect(send).toBeDisabled();
    await user.type(dialog.getByRole('textbox', { name: 'Message' }), 'Merhaba, sadakat kartımızı anlatmak isteriz.');
    // An email needs its subject too.
    expect(send).toBeDisabled();
    await user.type(dialog.getByRole('textbox', { name: 'Subject' }), 'Örnek Kafe için sadakat kartı');
    await user.click(send);
    await waitFor(() => expect(posts(calls, '/api/inbox/people/person-1/send')).toHaveLength(1));
    // A qualified prospect is not decided again; it is promoted, then written to.
    expect(calls.some((c) => c.path.endsWith('/decision'))).toBe(false);
    expect(posts(calls, '/api/prospects/promote')[0].body).toMatchObject({ prospect_ids: [ID] });
    const body = posts(calls, '/api/inbox/people/person-1/send')[0].body as Record<string, unknown>;
    expect(body).toMatchObject({
      channel: 'email',
      intent: 'commercial',
      text: 'Merhaba, sadakat kartımızı anlatmak isteriz.',
      subject: 'Örnek Kafe için sadakat kartı',
    });
    expect(typeof body.request_key).toBe('string');
    await waitFor(() => expect(screen.queryByRole('dialog')).not.toBeInTheDocument());
  });

  it('a new prospect is qualified by the act of writing to it, and an SMS carries no subject', async () => {
    const { user, calls, dialog } = await openDialog({
      [`GET /api/prospects/${ID}`]: prospectOut(1, { status: 'new' }),
      [`POST /api/prospects/${ID}/decision`]: { prospect: prospectOut(1).prospect, flags: [] },
    });
    await user.click(dialog.getByRole('radio', { name: 'SMS' }));
    expect(dialog.queryByRole('textbox', { name: 'Subject' })).not.toBeInTheDocument();
    await user.type(dialog.getByRole('textbox', { name: 'Message' }), 'Merhaba');
    await user.click(dialog.getByRole('button', { name: 'Send' }));
    await waitFor(() => expect(posts(calls, '/api/inbox/people/person-1/send')).toHaveLength(1));
    expect(posts(calls, `/api/prospects/${ID}/decision`)[0].body).toEqual({ decision: 'qualify', expected_revision: 3 });
    const order = calls.filter((c) => c.method === 'POST' && !c.path.endsWith('/draft')).map((c) => c.path);
    expect(order).toEqual([`/api/prospects/${ID}/decision`, '/api/prospects/promote', '/api/inbox/people/person-1/send']);
    const body = posts(calls, '/api/inbox/people/person-1/send')[0].body as Record<string, unknown>;
    expect(body).toMatchObject({ channel: 'sms', text: 'Merhaba', intent: 'commercial' });
    expect(body).not.toHaveProperty('subject');
  });

  it('a prospect already in contact is written to without promoting it again', async () => {
    const inContact = { person_id: 'person-1', journey_id: 'journey-1', at: '2026-11-02T10:00:00Z', score: 72, bucket: '50-74' as const };
    const { user, calls, dialog } = await openDialog({
      [`GET /api/prospects/${ID}`]: prospectOut(1, { status: 'promoted', promoted: inContact }),
    });
    await user.click(dialog.getByRole('radio', { name: 'SMS' }));
    await user.type(dialog.getByRole('textbox', { name: 'Message' }), 'Merhaba');
    await user.click(dialog.getByRole('button', { name: 'Send' }));
    await waitFor(() => expect(posts(calls, '/api/inbox/people/person-1/send')).toHaveLength(1));
    expect(posts(calls, '/api/prospects/promote')).toHaveLength(0);
  });

  it('a retry after a lost answer reuses the same request keys, so nothing is done twice', async () => {
    const { user, calls, dialog } = await openDialog({
      'POST /api/inbox/people/person-1/send': withStatus(500, { code: 'INTERNAL', message: 'boom', details: {} }),
    });
    await user.click(dialog.getByRole('radio', { name: 'SMS' }));
    await user.type(dialog.getByRole('textbox', { name: 'Message' }), 'Merhaba');
    const send = dialog.getByRole('button', { name: 'Send' });
    await user.click(send);
    await waitFor(() => expect(posts(calls, '/api/inbox/people/person-1/send')).toHaveLength(1));
    await waitFor(() => expect(send).toBeEnabled());
    await user.click(send);
    await waitFor(() => expect(posts(calls, '/api/inbox/people/person-1/send')).toHaveLength(2));
    const key = (path: string) => posts(calls, path).map((c) => (c.body as { request_key: string }).request_key);
    expect(new Set(key('/api/prospects/promote')).size).toBe(1);
    expect(new Set(key('/api/inbox/people/person-1/send')).size).toBe(1);
    // The dialog stays open with the error; the text typed is still there.
    expect(dialog.getByRole('textbox', { name: 'Message' })).toHaveValue('Merhaba');
  });

  it('says why a channel is closed and where it is opened, and falls to the first open one', async () => {
    const { dialog } = await openDialogWith({
      'GET /api/capabilities': [live('mailbox', 'Satış posta kutusu')],
      'GET /api/inbox/email-settings': { ...outreachSettings, b2b_basis: [], b2b_channels_in_force: [] },
    });
    const row = (name: string) => within(dialog.getByRole('radio', { name }).closest('label')!);
    await waitFor(() => expect(dialog.getByRole('radio', { name: 'Email' })).toBeDisabled());
    expect(row('Email').getByText(/First messages to businesses are off on this channel/)).toBeInTheDocument();
    // The permission is opened here, in the dialog, not on another page.
    expect(row('Email').queryByRole('link', { name: 'Open it' })).not.toBeInTheDocument();
    expect(row('Email').getByRole('button', { name: 'Open it' })).toBeInTheDocument();
    expect(dialog.getByRole('radio', { name: 'SMS' })).toBeDisabled();
    expect(row('SMS').getByText(/No connected, verified SMS line/)).toBeInTheDocument();
    expect(row('SMS').getByRole('link', { name: 'Connect a channel' })).toHaveAttribute('href', '/capabilities?new=1&for=inbox');
    expect(dialog.getByRole('radio', { name: 'Instagram' })).toBeDisabled();
    expect(row('Instagram').getByText('No Instagram account')).toBeInTheDocument();
    // WhatsApp needs only the number: it is what is left, and it is chosen.
    expect(dialog.getByRole('radio', { name: 'WhatsApp' })).toBeChecked();
    expect(dialog.getByRole('button', { name: 'Prepare and open WhatsApp' })).toBeInTheDocument();
  });

  it('hands WhatsApp off: takes the prospect into contact, notes it on the journey and opens the chat with the text', async () => {
    const tab = { opener: {} as unknown, location: { href: 'about:blank' }, close: vi.fn() };
    const opened = vi.spyOn(window, 'open').mockReturnValue(tab as unknown as Window);
    const { user, calls, dialog } = await openDialog();
    await user.click(dialog.getByRole('radio', { name: 'WhatsApp' }));
    await user.type(dialog.getByRole('textbox', { name: 'Message' }), 'Merhaba & hoş geldiniz');
    await user.click(dialog.getByRole('button', { name: 'Prepare and open WhatsApp' }));
    await waitFor(() => expect(tab.location.href).toBe('https://wa.me/905000000000?text=Merhaba%20%26%20ho%C5%9F%20geldiniz'));
    // The tab was opened inside the click, before anything was awaited, and cut loose from the panel.
    expect(opened).toHaveBeenCalledWith('about:blank', '_blank');
    expect(tab.opener).toBeNull();
    expect(posts(calls, '/api/prospects/promote')).toHaveLength(1);
    expect(posts(calls, '/api/inbox/journeys/journey-1/notes')[0].body).toEqual({ text: '↗ WhatsApp: Merhaba & hoş geldiniz' });
    // Jeeta itself sends nothing on WhatsApp.
    expect(posts(calls, '/api/inbox/people/person-1/send')).toHaveLength(0);
    await waitFor(() => expect(screen.queryByRole('dialog')).not.toBeInTheDocument());
  });

  it('with a phone online, WhatsApp goes from the phone on one press: nothing opens, nobody presses send there', async () => {
    const opened = vi.spyOn(window, 'open');
    const { user, calls, dialog } = await openDialog({
      'GET /api/devices': [{ capability_id: 'phone-1', name: 'Figurunica telefon', online: true, model: 'Pixel', features: [], unicode: false }],
      'POST /api/devices/chat-send': { phone: 'phone-1', app: 'whatsapp', steps: [] },
    });
    await user.click(dialog.getByRole('radio', { name: 'WhatsApp' }));
    const whatsapp = within(dialog.getByRole('radio', { name: 'WhatsApp' }).closest('label')!);
    expect(await whatsapp.findByText('Goes from the phone “Figurunica telefon”')).toBeInTheDocument();
    await user.type(dialog.getByRole('textbox', { name: 'Message' }), 'Merhaba & hoş geldiniz');
    await user.click(dialog.getByRole('button', { name: 'Send' }));
    await waitFor(() => expect(screen.queryByRole('dialog')).not.toBeInTheDocument());
    expect(opened).not.toHaveBeenCalled();
    expect(posts(calls, '/api/devices/chat-send')[0].body).toEqual({
      app: 'whatsapp',
      to: '+905000000000',
      text: 'Merhaba & hoş geldiniz',
      phone: 'phone-1',
    });
    expect(posts(calls, '/api/inbox/journeys/journey-1/notes')[0].body).toEqual({ text: '↗ WhatsApp: Merhaba & hoş geldiniz' });
  });

  it('a paired phone that is not connected is shown, and WhatsApp falls back to the chat', async () => {
    const { user, dialog } = await openDialog({
      'GET /api/devices': [{ capability_id: 'phone-1', name: 'Figurunica telefon', online: false, model: 'Pixel', features: [], unicode: false }],
    });
    await user.click(dialog.getByRole('radio', { name: 'WhatsApp' }));
    const whatsapp = within(dialog.getByRole('radio', { name: 'WhatsApp' }).closest('label')!);
    expect(await whatsapp.findByText('The phone “Figurunica telefon” is not connected · the chat opens')).toBeInTheDocument();
    expect(dialog.getByRole('button', { name: 'Prepare and open WhatsApp' })).toBeInTheDocument();
  });

  it('when the phone cannot send, the chat is offered to send by hand', async () => {
    const { user, calls, dialog } = await openDialog({
      'GET /api/devices': [{ capability_id: 'phone-1', name: 'Figurunica telefon', online: true, model: 'Pixel', features: [], unicode: false }],
      'POST /api/devices/chat-send': withStatus(409, { code: 'CONFLICT', message: 'the phone could not send the message', details: { reason: 'phone_send_failed', step: 'press_send' } }),
    });
    await user.click(dialog.getByRole('radio', { name: 'WhatsApp' }));
    await user.type(dialog.getByRole('textbox', { name: 'Message' }), 'Merhaba');
    await user.click(dialog.getByRole('button', { name: 'Send' }));
    const link = await dialog.findByRole('link', { name: 'Open the WhatsApp chat' });
    expect(link).toHaveAttribute('href', 'https://wa.me/905000000000?text=Merhaba');
    expect(dialog.getByText('The phone could not send it. Open the chat and send it yourself:')).toBeInTheDocument();
    expect(posts(calls, '/api/inbox/journeys/journey-1/notes')).toHaveLength(0);
  });

  it('a number with no WhatsApp says so, with no chat to open', async () => {
    const { user, calls, dialog } = await openDialog({
      'GET /api/devices': [{ capability_id: 'phone-1', name: 'Figurunica telefon', online: true, model: 'Pixel', features: [], unicode: false }],
      'POST /api/devices/chat-send': withStatus(409, { code: 'CONFLICT', message: 'this number has no WhatsApp account', details: { reason: 'not_on_whatsapp', field: 'to' } }),
    });
    await user.click(dialog.getByRole('radio', { name: 'WhatsApp' }));
    await user.type(dialog.getByRole('textbox', { name: 'Message' }), 'Merhaba');
    await user.click(dialog.getByRole('button', { name: 'Send' }));
    expect(await dialog.findByText('This number has no WhatsApp; the message was not sent.')).toBeInTheDocument();
    expect(dialog.queryByRole('link', { name: 'Open the WhatsApp chat' })).toBeNull();
    expect(posts(calls, '/api/inbox/journeys/journey-1/notes')).toHaveLength(0);
  });

  it('a blocked pop-up leaves a link to the chat instead', async () => {
    vi.spyOn(window, 'open').mockReturnValue(null);
    const { user, dialog } = await openDialog();
    await user.click(dialog.getByRole('radio', { name: 'WhatsApp' }));
    await user.type(dialog.getByRole('textbox', { name: 'Message' }), 'Merhaba');
    await user.click(dialog.getByRole('button', { name: 'Prepare and open WhatsApp' }));
    const link = await dialog.findByRole('link', { name: 'Open the WhatsApp chat' });
    expect(link).toHaveAttribute('href', 'https://wa.me/905000000000?text=Merhaba');
    expect(link).toHaveAttribute('rel', 'noopener noreferrer');
  });

  it('a refused promotion stops before anything is sent, says why and closes the tab it opened', async () => {
    const tab = { opener: {} as unknown, location: { href: 'about:blank' }, close: vi.fn() };
    vi.spyOn(window, 'open').mockReturnValue(tab as unknown as Window);
    const { user, calls, dialog } = await openDialog({
      'POST /api/prospects/promote': { items: [{ outcome: 'refused', prospect_id: ID, reason: 'daily_cap', details: {} }] },
    });
    await user.click(dialog.getByRole('radio', { name: 'WhatsApp' }));
    await user.type(dialog.getByRole('textbox', { name: 'Message' }), 'Merhaba');
    await user.click(dialog.getByRole('button', { name: 'Prepare and open WhatsApp' }));
    expect(await dialog.findByText(en.leads.promoteRefused.daily_cap)).toBeInTheDocument();
    expect(tab.close).toHaveBeenCalled();
    expect(tab.location.href).toBe('about:blank');
    expect(posts(calls, '/api/inbox/journeys/journey-1/notes')).toHaveLength(0);
  });

  it('explains a refusal by the commercial permission and points at the setting', async () => {
    const { user, dialog } = await openDialog({
      'POST /api/inbox/people/person-1/send': withStatus(403, { code: 'FORBIDDEN', message: 'IZIN_YOK', details: {} }),
    });
    await user.type(dialog.getByRole('textbox', { name: 'Subject' }), 'Subject');
    await user.type(dialog.getByRole('textbox', { name: 'Message' }), 'Merhaba');
    await user.click(dialog.getByRole('button', { name: 'Send' }));
    expect(await dialog.findByText(/There is no permission for a commercial message to this recipient on this channel/)).toBeInTheDocument();
  });

  it('builds the chat address of a hand-off', () => {
    expect(handoffUrl('whatsapp', '+90 500 000 00 02', 'Selam')).toBe('https://wa.me/905000000002?text=Selam');
    expect(handoffUrl('whatsapp', '0332 502 10 22', 'Selam')).toBe('https://wa.me/903325021022?text=Selam');
    for (const handle of ['mavifincan', '@mavifincan', 'https://www.instagram.com/mavifincan/', 'https://instagram.com/mavifincan?hl=tr']) {
      expect(handoffUrl('instagram', handle, 'yok sayılır')).toBe('https://ig.me/m/mavifincan');
    }
  });
});

describe('isTurkishLandline', () => {
  it('marks area-code numbers, not mobiles, 0850 lines or other countries', () => {
    expect(isTurkishLandline('0332 502 10 22')).toBe(true);
    expect(isTurkishLandline('+90 212 555 00 00')).toBe(true);
    expect(isTurkishLandline('0532 123 45 67')).toBe(false);
    expect(isTurkishLandline('0850 840 73 03')).toBe(false);
    expect(isTurkishLandline('+44 20 7946 0958')).toBe(false);
  });
});

/** [`openDialog`] without waiting for email to be open (a test about closed channels). */
async function openDialogWith(extra: Record<string, unknown>) {
  const user = userEvent.setup();
  const calls = mockFetch(answers(extra));
  renderAt(`/prospects/${ID}`);
  await user.click(await screen.findByRole('button', { name: 'Send message' }, LOADED));
  const dialog = within(await screen.findByRole('dialog'));
  return { user, calls, dialog };
}

/** The workspace's modules with Kampanyalar (`outreach`) installed or not. */
const modulesWith = (campaigns: boolean) => ({
  ...legacyModules,
  modules: legacyModules.modules.map((m) => ({ ...m, installed: m.blueprint.id !== 'outreach' || campaigns })),
});

describe('MessageDialog: what an email lacks is filled in where it is written', () => {
  for (const campaigns of [true, false]) {
    it(`completes the missing sender details in place and sends (campaigns module ${campaigns ? 'installed' : 'removed'})`, async () => {
      const user = userEvent.setup();
      const incomplete = { ...open, sender_address: '', privacy_notice_url: '', sender_identity_complete: false };
      const calls = mockFetch(answers({
        'GET /api/workspace/modules': modulesWith(campaigns),
        'GET /api/inbox/email-settings': incomplete,
        'PUT /api/inbox/email-settings': open,
      }));
      renderAt(`/prospects/${ID}`);
      await user.click(await screen.findByRole('button', { name: 'Send message' }, LOADED));
      const dialog = within(await screen.findByRole('dialog'));
      await waitFor(() => expect(dialog.getByRole('radio', { name: 'Email' })).toBeDisabled());
      const row = within(dialog.getByRole('radio', { name: 'Email' }).closest('label')!);
      expect(row.getByText(/Sender details missing/)).toBeInTheDocument();
      // No way out of the dialog: a button, not a link.
      expect(dialog.queryAllByRole('link').filter((a) => a.getAttribute('href')?.startsWith('/outreach'))).toHaveLength(0);
      await user.click(row.getByRole('button', { name: 'Complete it' }));
      const step = within(dialog.getByRole('group', { name: en.leads.settings.identity }));
      // Only what is missing is asked for.
      expect(step.queryByRole('textbox', { name: en.leads.settings.company })).not.toBeInTheDocument();
      await user.type(step.getByRole('textbox', { name: en.leads.settings.address }), 'Örnek Mah. 1, İzmir');
      await user.type(step.getByRole('textbox', { name: en.leads.settings.privacy }), 'https://alfa.example.invalid/kvkk');
      await user.click(step.getByRole('button', { name: en.common.save }));
      await waitFor(() => expect(calls.find((c) => c.method === 'PUT')?.body).toEqual({
        sender_address: 'Örnek Mah. 1, İzmir',
        privacy_notice_url: 'https://alfa.example.invalid/kvkk',
      }));
      expect(calls.find((c) => c.method === 'PUT')?.path).toBe('/api/inbox/email-settings');
      // The email can be written at once, in the same dialog.
      await waitFor(() => expect(dialog.getByRole('radio', { name: 'Email' })).toBeChecked());
      await user.type(dialog.getByRole('textbox', { name: 'Subject' }), 'Tanışma');
      await user.type(dialog.getByRole('textbox', { name: 'Message' }), 'Merhaba');
      await user.click(dialog.getByRole('button', { name: 'Send' }));
      await waitFor(() => expect(posts(calls, '/api/inbox/people/person-1/send')).toHaveLength(1));
      expect(calls.some((c) => c.path.startsWith('/api/outreach'))).toBe(false);
    });
  }

  it('the owner opens the first-message permission in place with one press', async () => {
    const user = userEvent.setup();
    const closed = { ...open, b2b_basis: [], b2b_channels_in_force: [] };
    const calls = mockFetch(answers({
      'GET /api/capabilities': [live('mailbox', 'Satış posta kutusu')],
      'GET /api/inbox/email-settings': closed,
      'PUT /api/inbox/email-settings': { ...open, b2b_basis: ['email'], b2b_channels_in_force: ['email'] },
    }));
    renderAt(`/prospects/${ID}`);
    await user.click(await screen.findByRole('button', { name: 'Send message' }, LOADED));
    const dialog = within(await screen.findByRole('dialog'));
    await waitFor(() => expect(dialog.getByRole('radio', { name: 'Email' })).toBeDisabled());
    await user.click(within(dialog.getByRole('radio', { name: 'Email' }).closest('label')!).getByRole('button', { name: 'Open it' }));
    const step = within(dialog.getByRole('group', { name: en.leads.settings.b2b.title }));
    // No lawyer's confirmation is asked for any more (owner, 2026-12-15).
    expect(step.queryByRole('checkbox')).not.toBeInTheDocument();
    await user.click(step.getByRole('button', { name: en.leads.settings.b2b.save }));
    await waitFor(() => expect(calls.find((c) => c.method === 'PUT')?.body).toEqual({ b2b_basis: ['email'] }));
    await waitFor(() => expect(dialog.getByRole('radio', { name: 'Email' })).toBeEnabled());
  });

  it('someone who is not the owner is told who opens the permission, with nowhere to go', async () => {
    const { dialog } = await openDialogWith({
      'GET /api/auth/me': leadsManager,
      'GET /api/capabilities': [live('mailbox', 'Satış posta kutusu')],
      'GET /api/inbox/email-settings': { ...open, b2b_basis: [], b2b_channels_in_force: [] },
    });
    await waitFor(() => expect(dialog.getByRole('radio', { name: 'Email' })).toBeDisabled());
    const row = within(dialog.getByRole('radio', { name: 'Email' }).closest('label')!);
    expect(row.getByText(/The owner opens it/)).toBeInTheDocument();
    expect(row.queryByRole('button', { name: 'Open it' })).not.toBeInTheDocument();
    expect(row.queryByRole('link')).not.toBeInTheDocument();
  });

  it('a member with no outreach permission writes the first email', async () => {
    const noOutreach = {
      ...leadsMe,
      memberships: [{ ...leadsMe.memberships[0], permissions: leadsMe.memberships[0].permissions.filter((p) => !p.startsWith('outreach.')) }],
    };
    const { user, calls, dialog } = await openDialog({ 'GET /api/auth/me': noOutreach, 'GET /api/workspace/modules': modulesWith(false) });
    await user.type(dialog.getByRole('textbox', { name: 'Subject' }), 'Tanışma');
    await user.type(dialog.getByRole('textbox', { name: 'Message' }), 'Merhaba');
    await user.click(dialog.getByRole('button', { name: 'Send' }));
    await waitFor(() => expect(posts(calls, '/api/inbox/people/person-1/send')).toHaveLength(1));
    expect(calls.some((c) => c.path.startsWith('/api/outreach'))).toBe(false);
  });
});

describe('MessageDialog: the first message comes ready', () => {
  const email = { draft: { subject: 'Örnek Kafe için tanışma', body: 'Merhaba,\n\nKısa bir tanışma.\n\nAlfa Atölye' }, reason: null };

  it('fills the subject and the message with the draft for email, and sends only when the person presses send', async () => {
    const { user, calls, dialog } = await openDialog({ [`POST /api/prospects/${ID}/draft`]: email });
    await waitFor(() => expect(dialog.getByRole('textbox', { name: 'Message' })).toHaveValue(email.draft.body));
    expect(dialog.getByRole('textbox', { name: 'Subject' })).toHaveValue(email.draft.subject);
    expect(posts(calls, `/api/prospects/${ID}/draft`)[0].body).toEqual({ channel: 'email' });
    // Nothing goes out, nothing is promoted, until the person presses send.
    expect(posts(calls, '/api/inbox/people/person-1/send')).toHaveLength(0);
    expect(posts(calls, '/api/prospects/promote')).toHaveLength(0);
    await user.type(dialog.getByRole('textbox', { name: 'Message' }), ' Görüşmek isteriz.');
    await user.click(dialog.getByRole('button', { name: 'Send' }));
    await waitFor(() => expect(posts(calls, '/api/inbox/people/person-1/send')).toHaveLength(1));
    // The same send as a written message: the person's text, intent commercial, the same path.
    expect(posts(calls, '/api/inbox/people/person-1/send')[0].body).toMatchObject({
      channel: 'email',
      intent: 'commercial',
      subject: email.draft.subject,
      text: `${email.draft.body} Görüşmek isteriz.`,
    });
  });

  it('a short-message channel gets its own short draft, with no subject', async () => {
    const short = { draft: { subject: null, body: 'Merhaba, Alfa Atölye’den yazıyoruz.' }, reason: null };
    // Email is closed without a mailbox: SMS is the first open way.
    const { calls, dialog } = await openDialogWith({
      'GET /api/capabilities': [live('sms_line', 'SMS line')],
      [`POST /api/prospects/${ID}/draft`]: short,
    });
    await waitFor(() => expect(dialog.getByRole('radio', { name: 'SMS' })).toBeChecked());
    await waitFor(() => expect(dialog.getByRole('textbox', { name: 'Message' })).toHaveValue(short.draft.body));
    expect(dialog.queryByRole('textbox', { name: 'Subject' })).not.toBeInTheDocument();
    expect(posts(calls, `/api/prospects/${ID}/draft`).map((c) => c.body)).toContainEqual({ channel: 'sms' });
  });

  it('with no draft the field is empty and the message is written by hand', async () => {
    const { dialog } = await openDialog();
    await waitFor(() => expect(dialog.getByRole('textbox', { name: 'Message' })).not.toHaveAttribute('aria-busy', 'true'));
    expect(dialog.getByRole('textbox', { name: 'Message' })).toHaveValue('');
    expect(dialog.getByRole('textbox', { name: 'Subject' })).toHaveValue('');
  });

  it('shows a short wait while the draft is written, and what the person typed meanwhile stays', async () => {
    const { user, dialog } = await openDialog({ [`POST /api/prospects/${ID}/draft`]: delayed(400, email) });
    const message = dialog.getByRole('textbox', { name: 'Message' });
    expect(message).toHaveAttribute('placeholder', 'Writing a draft…');
    await user.type(message, 'Kendi metnim');
    await new Promise((r) => setTimeout(r, 600));
    expect(message).toHaveValue('Kendi metnim');
  });
});
