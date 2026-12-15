import { describe, expect, it, vi } from 'vitest';
import { fireEvent, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import type { CapabilityOut, MeOut } from '@/api/types';
import i18n from '@/i18n/config';
import tr from '@/i18n/tr.json';
import { browser } from '@/lib/browser';
import { formatRelative } from '@/lib/format';
import { budgetItems, capabilities, connectorHealth, groups, hooks, me, repMe } from '@/test/fixtures';
import { delayed, mockFetch, renderAt, withStatus } from '@/test/render';

// Invented phones and computers; the serials are made up.

const ONLINE_ID = '0193a000-0000-7000-8000-0000000000d1';
const PLAIN_ID = '0193a000-0000-7000-8000-0000000000d2';
const UNLISTED_ID = '0193a000-0000-7000-8000-0000000000d3';
const SILENT_ID = '0193a000-0000-7000-8000-0000000000d4';
const NEVER_ID = '0193a000-0000-7000-8000-0000000000d5';
const BRIDGE_KEY_ID = '0193a000-0000-7000-8000-0000000000e1';

/** The owner, holding the phones' permissions too (`me` predates them). */
const deviceMe: MeOut = {
  ...me,
  memberships: [
    {
      ...me.memberships[0],
      permissions: [...me.memberships[0].permissions, 'devices.work', 'devices.bridge'],
    },
  ],
};

/** Holds `devices.bridge` but not `api_keys.manage`: may not issue a bridge's key. */
const bridgeOnlyMe: MeOut = {
  ...me,
  memberships: [
    {
      ...me.memberships[0],
      role_key: 'phones',
      permissions: ['workspace.read', 'capabilities.manage', 'devices.work', 'devices.bridge'],
    },
  ],
};

const KINDS = [
  'observe',
  'tap',
  'tap_on',
  'long_press',
  'swipe',
  'text',
  'key',
  'open_url',
  'launch_app',
  'shell',
  'push_file',
  'pull_file',
  'screenshot',
];

/** A phone a device bridge registered: `device` is what it reported (`connector_public.device`). */
function phone(
  id: string,
  name: string,
  status: CapabilityOut['capability']['status'],
  effective: CapabilityOut['effective_status'],
  lastSeen: string | null,
  device: Record<string, unknown> | null,
): CapabilityOut {
  return {
    capability: {
      ...capabilities[0].capability,
      id,
      kind_key: 'phone',
      name,
      reach: 'device',
      status,
      external_id: device ? `android:${String(device.serial)}` : null,
      last_verified_at: lastSeen,
      connector_public: device ? { device } : {},
    },
    effective_status: effective,
  };
}

function facts(serial: string, extra: Record<string, unknown> = {}): Record<string, unknown> {
  return {
    platform: 'android',
    serial,
    model: 'Galaxy A52',
    os_version: '13 (API 33)',
    screen: { w: 1080, h: 2400, rotation: 0 },
    features: [...KINDS, 'text.unicode'],
    bridge_id: 'ATOLYE-PC',
    version: '0.1.0',
    protocol: 1,
    listed_by: BRIDGE_KEY_ID,
    listed: true,
    ...extra,
  };
}

const seconds = (n: number) => new Date(Date.now() - n * 1000).toISOString();

/**
 * The canned answers, with phones last seen as of now: made in each test, so that the ages its
 * cards show are the ones it reads.
 */
function answers() {
  const online = phone(ONLINE_ID, 'Galaxy A52 (R58M00000XX)', 'verified', 'verified', seconds(12), facts('R58M00000XX'));
  const plain = phone(
    PLAIN_ID,
    'Redmi Note (R58M00000YY)',
    'verified',
    'stale',
    seconds(90),
    facts('R58M00000YY', { model: 'Redmi Note', features: KINDS }),
  );
  const unlisted = phone(
    UNLISTED_ID,
    'Pixel (R58M00000ZZ)',
    'verified',
    'verified',
    seconds(20),
    facts('R58M00000ZZ', { model: 'Pixel', listed: false }),
  );
  const silent = phone(
    SILENT_ID,
    'Tablet (R58M00000WW)',
    'unreachable',
    'unreachable',
    seconds(2 * 3600),
    facts('R58M00000WW', { model: 'Tablet' }),
  );
  const never = phone(NEVER_ID, 'Saha telefonu 2', 'declared', 'declared', null, null);

  return {
    'GET /api/auth/me': deviceMe,
    // One capability of another kind beside the phones.
    'GET /api/capabilities': [capabilities[0], online, plain, unlisted, silent, never],
    'GET /api/capability-groups': groups,
    'GET /api/budget/items': budgetItems,
    'GET /api/connectors/health': connectorHealth,
    'GET /api/connectors/hooks': hooks,
    ...Object.fromEntries([capabilities[0], online, plain, unlisted, silent, never].map((c) => [`GET /api/capabilities/${c.capability.id}`, c])),
    [`GET /api/devices/${ONLINE_ID}/commands`]: [],
    [`GET /api/devices/${PLAIN_ID}/commands`]: [],
    [`GET /api/devices/${UNLISTED_ID}/commands`]: [],
    [`GET /api/devices/${SILENT_ID}/commands`]: [],
  };
}

/**
 * Opens the connection named `name` from the list: its own panel, the same one the canvas shows.
 * An open panel is closed first, as a person would.
 */
async function cardOf(name: string): Promise<HTMLElement> {
  if (screen.queryByRole('dialog')) {
    fireEvent.keyDown(document.activeElement ?? document.body, { key: 'Escape' });
    await waitFor(() => expect(screen.queryByRole('dialog')).not.toBeInTheDocument());
  }
  const row = await screen.findByRole('button', { name: new RegExp(`^${name.replace(/[()]/g, '\\$&')}`) });
  fireEvent.click(row);
  const dialog = await screen.findByRole('dialog');
  await within(dialog).findByRole('heading', { level: 2, name });
  return dialog;
}

/** Narrow the list to devices (before the first connection there is no list to narrow). */
async function selectDevices(user: ReturnType<typeof userEvent.setup>) {
  const purpose = screen.queryByRole('combobox', { name: tr.capabilities.workbench.purposeLabel });
  if (purpose) await user.selectOptions(purpose, 'devices');
}

/** The phone panel of the named connection. */
async function panelOf(name: string, _user: ReturnType<typeof userEvent.setup>): Promise<HTMLElement> {
  const card = await cardOf(name);
  return within(card).getByRole('group', { name: tr.capabilities.phone.title });
}

/** The value of the row labelled `label` in `panel`. */
function row(panel: HTMLElement, label: string): string {
  const term = within(panel).getByText(label, { selector: 'dt' });
  return term.nextElementSibling?.textContent ?? '';
}

describe('PhoneCard', () => {
  it('renders_phone_facts_and_status', async () => {
    const user = userEvent.setup();
    mockFetch(answers());
    renderAt('/capabilities');
    const panel = await panelOf('Galaxy A52 (R58M00000XX)', user);
    expect(row(panel, tr.capabilities.phone.platform)).toBe(tr.capabilities.phone.platforms.android);
    expect(row(panel, tr.capabilities.phone.model)).toBe('Galaxy A52');
    expect(row(panel, tr.capabilities.phone.os)).toBe('13 (API 33)');
    expect(row(panel, tr.capabilities.phone.computer)).toBe('ATOLYE-PC');
    expect(row(panel, tr.capabilities.phone.version)).toBe('0.1.0');
    expect(row(panel, tr.capabilities.phone.unicode)).toBe(tr.capabilities.phone.yes);
    expect(row(panel, tr.capabilities.phone.commands)).toContain('tap_on');
    expect(row(panel, tr.capabilities.phone.commands)).not.toContain('text.unicode');
    // Online, with its heartbeat's age: seconds ago (12 when it was drawn).
    const seen = (ago: string) => i18n.t('capabilities.phone.seen', { ago });
    const status = row(panel, tr.capabilities.phone.status);
    const shown = `${tr.capabilities.phone.states.online} · ${seen('')}`;
    expect(status.startsWith(shown)).toBe(true);
    expect(status.slice(shown.length)).toMatch(/^\d+ saniye önce$/);

    // Verified, but its bridge's latest registration leaves it out: not online.
    const out = row(await panelOf('Pixel (R58M00000ZZ)', user), tr.capabilities.phone.status);
    expect(out.startsWith(`${tr.capabilities.phone.states.unlisted} · `)).toBe(true);
    // No registration listed it in the last minute: the card's badge and its panel say it alike.
    const lapsed = row(await panelOf('Redmi Note (R58M00000YY)', user), tr.capabilities.phone.status);
    expect(lapsed.startsWith(`${tr.capabilities.phone.states.stale} · `)).toBe(true);
    expect(tr.capabilities.phone.states.stale.startsWith(tr.status.capability.stale)).toBe(true);
    // Unreachable (by its silence, or marked so by hand), and how long ago it was last seen.
    const gone = row(await panelOf('Tablet (R58M00000WW)', user), tr.capabilities.phone.status);
    expect(gone).toBe(`${tr.status.capability.unreachable} · ${seen(formatRelative(seconds(2 * 3600), 'tr'))}`);
    // A phone declared by hand that no bridge registered yet says so.
    const declared = await panelOf('Saha telefonu 2', user);
    expect(within(declared).getByText(tr.capabilities.phone.never)).toBeInTheDocument();
    // Only its bridge's registrations verify a phone, and no verification age applies.
    const card = await cardOf('Galaxy A52 (R58M00000XX)');
    await user.click(within(card).getByRole('button', { name: new RegExp(tr.connections.more) }));
    expect(within(card).queryByRole('button', { name: tr.capabilities.actions.verify })).toBeNull();
    expect(within(card).queryByText(i18n.t('capabilities.policy.verifyAge', { days: 30 }))).toBeNull();
    // Another kind has no phone panel.
    const other = await cardOf('Atölye Instagram');
    expect(within(other).queryByRole('group', { name: tr.capabilities.phone.title })).toBeNull();
  });

  it('unicode_hint_when_feature_missing', async () => {
    const user = userEvent.setup();
    mockFetch(answers());
    renderAt('/capabilities');
    const source = tr.capabilities.phone.unicodeHint;
    const missing = await panelOf('Redmi Note (R58M00000YY)', user);
    expect(row(missing, tr.capabilities.phone.unicode)).toBe(tr.capabilities.phone.no);
    const shown = missing.querySelector('[data-unicode-hint]');
    expect(shown?.textContent).toBe(source.replace(/<\/?b>/g, ''));
    // "and enable" is the half people miss: it stands out.
    expect(shown?.querySelector('strong')?.textContent).toBe(source.match(/<b>(.*)<\/b>/)?.[1]);
    // A phone whose bridge lists text.unicode has no hint.
    const ready = await panelOf('Galaxy A52 (R58M00000XX)', user);
    expect(ready.querySelector('[data-unicode-hint]')).toBeNull();
  });

  it('pairing_shows_key_once', async () => {
    const user = userEvent.setup();
    const consoles = (['log', 'info', 'warn', 'error'] as const).map((level) => vi.spyOn(console, level));
    const secret = 'jt_ab12_cihaz_kopru_anahtari';
    // No phone yet: pairing is how the first one comes.
    const calls = mockFetch({
      ...answers(),
      'GET /api/capabilities': [],
      'POST /api/api-keys': {
        id: BRIDGE_KEY_ID,
        name: 'Atölye PC',
        prefix: 'jt_ab12',
        plaintext: secret,
        scopes: ['devices.bridge'],
        created_at: '2026-10-29T09:00:00Z',
      },
    });
    renderAt('/capabilities');
    await screen.findByRole('heading', { name: 'İlk yeteneğinizi ekleyin' });
    // Pairing is right there in the empty list.
    await user.click(await screen.findByRole('button', { name: tr.capabilities.phone.pair.open }));
    // A key by hand is one press past the code.
    await user.click(within(await screen.findByRole('dialog')).getByRole('button', { name: tr.capabilities.phone.pair.byKey }));
    const dialog = await screen.findByRole('dialog');
    const name = within(dialog).getByRole('textbox', { name: new RegExp(`^${tr.fields.name}`) });
    expect(name).toHaveValue(tr.capabilities.phone.pair.defaultName);
    await user.clear(name);
    await user.type(name, 'Atölye PC');
    await user.click(within(dialog).getByRole('button', { name: tr.apiKeys.dialog.submit }));

    // One key, with exactly devices.bridge, never an empty scope list (which means every
    // permission).
    expect(await within(dialog).findByDisplayValue(secret)).toBeInTheDocument();
    const posts = calls.filter((c) => c.method === 'POST');
    expect(posts).toHaveLength(1);
    expect(posts[0].path).toBe('/api/api-keys');
    expect(posts[0].body).toEqual({ name: 'Atölye PC', scopes: ['devices.bridge'] });
    expect(within(dialog).getByText(tr.apiKeys.dialog.plaintextWarning)).toBeInTheDocument();
    // The three steps, the configuration file ready with the key and this server, and the note
    // that each computer's bridge holds a key of its own.
    const steps = within(dialog).getByRole('list', { name: tr.capabilities.phone.pair.stepsLabel });
    expect(within(steps).getAllByRole('listitem')).toHaveLength(3);
    const config = within(dialog).getByLabelText(tr.capabilities.phone.pair.configLabel) as HTMLTextAreaElement;
    expect(config.value).toBe(`base_url = "${window.location.origin}"\nkey = "${secret}"\n`);
    // The same file, saved in one press.
    const createURL = vi.fn(() => 'blob:config');
    Object.assign(URL, { createObjectURL: createURL, revokeObjectURL: vi.fn() });
    const clicked = vi.spyOn(HTMLAnchorElement.prototype, 'click').mockImplementation(() => {});
    await user.click(within(dialog).getByRole('button', { name: tr.capabilities.phone.pair.download }));
    expect(clicked).toHaveBeenCalledTimes(1);
    expect(await (createURL.mock.calls[0] as unknown as [Blob])[0].text()).toBe(config.value);
    clicked.mockRestore();
    expect(within(dialog).getByText(tr.capabilities.phone.pair.ownKey)).toBeInTheDocument();

    // Neither Escape nor a click outside dismisses it while the key is shown.
    await user.keyboard('{Escape}');
    fireEvent.pointerDown(document.body);
    expect(screen.getByRole('dialog')).toBeInTheDocument();
    // Closing it reads the phones again: the bridge may be running by now.
    const listed = () => calls.filter((c) => c.method === 'GET' && c.path === '/api/capabilities').length;
    const before = listed();
    await user.click(within(dialog).getByRole('button', { name: tr.common.close }));
    await waitFor(() => expect(screen.queryByRole('dialog')).not.toBeInTheDocument());
    expect(screen.queryByDisplayValue(secret)).not.toBeInTheDocument();
    await waitFor(() => expect(listed()).toBeGreaterThan(before));
    // Opened again, it asks for a new key: the old one is gone.
    await user.click(screen.getByRole('button', { name: tr.capabilities.phone.pair.open }));
    expect(within(await screen.findByRole('dialog')).queryByDisplayValue(secret)).not.toBeInTheDocument();
    await user.click(within(await screen.findByRole('dialog')).getByRole('button', { name: tr.capabilities.phone.pair.byKey }));
    const again = await screen.findByRole('dialog');
    expect(within(again).getByRole('button', { name: tr.apiKeys.dialog.submit })).toBeInTheDocument();
    expect(calls.filter((c) => c.method === 'POST')).toHaveLength(1);
    for (const spy of consoles) expect(JSON.stringify(spy.mock.calls)).not.toContain(secret);
  });

  it('pairs_a_bridge_with_the_code_it_shows', async () => {
    const user = userEvent.setup();
    const calls = mockFetch({
      ...answers(),
      'GET /api/capabilities': [],
      'POST /api/devices/pair/approve': {
        key_id: BRIDGE_KEY_ID,
        name: 'Telefon köprüsü · atolye-pc',
        prefix: 'jt_live_abcd',
        bridge_id: 'atolye-pc',
      },
    });
    renderAt('/capabilities');
    await screen.findByRole('heading', { name: 'İlk yeteneğinizi ekleyin' });
    await user.click(await screen.findByRole('button', { name: tr.capabilities.phone.pair.open }));
    const dialog = await screen.findByRole('dialog');
    const pair = within(dialog).getByRole('button', { name: tr.capabilities.phone.pair.approve });
    const code = within(dialog).getByRole('textbox', { name: new RegExp(`^${tr.capabilities.phone.pair.codeLabel}`) });
    // Not a code yet: nothing to send.
    await user.type(code, 'k7qp');
    expect(pair).toBeDisabled();
    // Typed as a person would: lower case, with the dash.
    await user.type(code, '-3mx2');
    await user.click(pair);
    await waitFor(() => expect(screen.queryByRole('dialog')).not.toBeInTheDocument());
    const posts = calls.filter((c) => c.method === 'POST');
    expect(posts).toHaveLength(1);
    expect(posts[0].path).toBe('/api/devices/pair/approve');
    expect(posts[0].body).toEqual({ code: 'K7QP3MX2' });
  });

  it('offers pairing only to who holds api_keys.manage and devices.bridge', async () => {
    const user = userEvent.setup();
    // `me` manages API keys without devices.bridge; `bridgeOnlyMe` the other way round.
    for (const who of [me, bridgeOnlyMe, repMe]) {
      mockFetch({ ...answers(), 'GET /api/auth/me': who, 'GET /api/capabilities': [] });
      const { unmount } = renderAt('/capabilities');
      await screen.findByRole('heading', { name: 'İlk yeteneğinizi ekleyin' });
      await selectDevices(user);
      expect(screen.queryByRole('button', { name: tr.capabilities.phone.pair.open })).toBeNull();
      unmount();
    }
  });

  it('keeps pairing available with its own permissions even without capability management', async () => {
    const user = userEvent.setup();
    const who = { ...deviceMe, memberships: deviceMe.memberships.map(m => ({ ...m, permissions: m.permissions.filter(p => p !== 'capabilities.manage') })) };
    mockFetch({ ...answers(), 'GET /api/auth/me': who, 'GET /api/capabilities': [] });
    renderAt('/capabilities');
    await screen.findByRole('heading', { name: 'İlk yeteneğinizi ekleyin' });
    await selectDevices(user);
    expect(await screen.findByRole('button', { name: tr.capabilities.phone.pair.open })).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: tr.connections.new })).not.toBeInTheDocument();
  });

  it('command_log_expands_args', async () => {
    const user = userEvent.setup();
    const spies = (['log', 'info', 'debug', 'warn'] as const).map((level) => vi.spyOn(console, level));
    const typed = 'Merhaba dünya, şimdi geliyorum';
    const text = {
      command_id: '0193a000-0000-7000-8000-0000000000f1',
      capability_id: ONLINE_ID,
      kind: 'text',
      command: { kind: 'text', value: typed },
      status: 'done',
      attempts: 1,
      reason: null,
      detail: null,
      requested_by: { kind: 'agent', connection_id: '0193a000-0000-7000-8000-0000000000c1', user_id: me.user_id },
      created_at: '2026-10-29T09:00:00Z',
      expires_at: '2026-10-29T09:05:00Z',
      leased_at: '2026-10-29T09:00:01Z',
      done_at: '2026-10-29T09:00:02Z',
    };
    const shell = {
      ...text,
      command_id: '0193a000-0000-7000-8000-0000000000f2',
      kind: 'shell',
      command: { kind: 'shell', argv: ['getprop', 'ro.product.model'] },
      status: 'failed',
      reason: 'adb_error',
      detail: 'adb: device offline',
      created_at: '2026-10-29T08:59:00Z',
    };
    const calls = mockFetch({
      ...answers(),
      [`GET /api/devices/${ONLINE_ID}/commands`]: [text, shell],
      [`GET /api/devices/commands/${text.command_id}`]: {
        ...text,
        result: { kind: 'done', note: 'typed through ADBKeyBoard' },
        file_url: null,
      },
    });
    renderAt('/capabilities');
    const panel = await panelOf('Galaxy A52 (R58M00000XX)', user);
    const log = await within(panel).findByRole('list', { name: tr.capabilities.phone.log.title });
    const rows = within(log).getAllByRole('button', { expanded: false });
    expect(rows).toHaveLength(2);
    // The last 20, newest first as the server lists them.
    expect(calls.find((c) => c.path === `/api/devices/${ONLINE_ID}/commands`)?.search).toBe('?limit=20');
    expect(rows[0]).toHaveTextContent('text');
    expect(rows[0]).toHaveTextContent(tr.capabilities.phone.log.statuses.done);
    expect(rows[1]).toHaveTextContent('shell');
    expect(rows[1]).toHaveTextContent(tr.capabilities.phone.log.statuses.failed);
    // Arguments and results stay folded until asked for: nothing is fetched before, and a folded
    // row controls no region.
    expect(within(log).queryByText(new RegExp(typed))).toBeNull();
    expect(calls.some((c) => c.path.startsWith('/api/devices/commands/'))).toBe(false);
    expect(rows[0]).not.toHaveAttribute('aria-controls');

    await user.click(rows[0]);
    expect(rows[0]).toHaveAttribute('aria-expanded', 'true');
    expect(document.getElementById(rows[0].getAttribute('aria-controls') ?? '')).not.toBeNull();
    expect(within(log).getByText(new RegExp(typed))).toBeInTheDocument();
    // Its result, read at once (no wait on a command that ended).
    expect(await within(log).findByText(/typed through ADBKeyBoard/)).toBeInTheDocument();
    expect(calls.find((c) => c.path === `/api/devices/commands/${text.command_id}`)?.search).toBe('?wait_s=0');

    // A failed one shows why, beside its arguments.
    await user.click(rows[1]);
    expect(within(log).getByText(/"ro\.product\.model"/)).toBeInTheDocument();
    expect(within(log).getByText(tr.capabilities.phone.log.reasons.adb_error, { exact: false })).toBeInTheDocument();
    expect(within(log).getByText(/adb: device offline/)).toBeInTheDocument();
    // What was typed is shown, never written to the console.
    for (const spy of spies) expect(JSON.stringify(spy.mock.calls)).not.toContain(typed);
  });

  it('shows the command log only to who holds devices.work', async () => {
    const user = userEvent.setup();
    const calls = mockFetch({ ...answers(), 'GET /api/auth/me': me });
    renderAt('/capabilities');
    const panel = await panelOf('Galaxy A52 (R58M00000XX)', user);
    expect(within(panel).queryByRole('list', { name: tr.capabilities.phone.log.title })).toBeNull();
    expect(calls.some((c) => c.path.startsWith('/api/devices/'))).toBe(false);
  });

  it('follows an open phone and its log every 15 seconds, and stops once it is closed', async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    try {
      const user = userEvent.setup({ advanceTimers: vi.advanceTimersByTime });
      const calls = mockFetch(answers());
      renderAt('/capabilities');
      const count = (path: string) => calls.filter((c) => c.method === 'GET' && c.path === path).length;
      const ONE = `/api/capabilities/${ONLINE_ID}`;
      const LOG = `/api/devices/${ONLINE_ID}/commands`;
      await screen.findByRole('button', { name: /^Galaxy A52/ });
      // Every kind at once: the list is read once, never again on its own.
      const all = count('/api/capabilities');
      await vi.advanceTimersByTimeAsync(16_000);
      expect(count('/api/capabilities')).toBe(all);

      // An open phone: its heartbeat and its log, every 15 s.
      await panelOf('Galaxy A52 (R58M00000XX)', user);
      const [one, logged] = [count(ONE), count(LOG)];
      await vi.advanceTimersByTimeAsync(15_000);
      await waitFor(() => expect(count(ONE)).toBe(one + 1));
      await waitFor(() => expect(count(LOG)).toBeGreaterThan(logged));

      // Closed: the refresh stops.
      fireEvent.keyDown(document.activeElement ?? document.body, { key: 'Escape' });
      await waitFor(() => expect(screen.queryByRole('dialog')).not.toBeInTheDocument());
      const [still, stillLogged] = [count(ONE), count(LOG)];
      await vi.advanceTimersByTimeAsync(31_000);
      expect([count(ONE), count(LOG)]).toEqual([still, stillLogged]);
    } finally {
      vi.useRealTimers();
    }
  });

  it('follows a running command until it ends, and opens its file at a fresh address', async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    try {
      const user = userEvent.setup({ advanceTimers: vi.advanceTimersByTime });
      const FILE_ID = '0193a000-0000-7000-8000-0000000000a9';
      const pull = {
        command_id: '0193a000-0000-7000-8000-0000000000f3',
        capability_id: ONLINE_ID,
        kind: 'pull_file',
        command: { kind: 'pull_file', path: '/sdcard/Download/rapor.pdf' },
        status: 'leased',
        attempts: 1,
        reason: null,
        detail: null,
        requested_by: { kind: 'agent', connection_id: '0193a000-0000-7000-8000-0000000000c1', user_id: me.user_id },
        created_at: '2026-10-29T09:10:00Z',
        expires_at: '2026-10-29T09:15:00Z',
        leased_at: '2026-10-29T09:10:01Z',
        done_at: null,
      };
      const DETAIL = `/api/devices/commands/${pull.command_id}`;
      const base = { ...answers(), [`GET /api/devices/${ONLINE_ID}/commands`]: [pull] };
      mockFetch({ ...base, [`GET ${DETAIL}`]: { ...pull, result: null, file_url: null } });
      renderAt('/capabilities');
      const panel = await panelOf('Galaxy A52 (R58M00000XX)', user);
      const log = await within(panel).findByRole('list', { name: tr.capabilities.phone.log.title });
      await user.click(within(log).getByRole('button', { expanded: false }));
      expect(await within(log).findByText(tr.capabilities.phone.log.noResult)).toBeInTheDocument();

      // The bridge finishes it: the open row reads it again until it has ended.
      const done = {
        ...pull,
        status: 'done',
        done_at: '2026-10-29T09:10:09Z',
        result: { kind: 'file', file_id: FILE_ID, bytes: 2048 },
        file_url: 'https://files.jeeta.example/files/a9?sig=first',
      };
      const { result: _result, file_url: _url, ...doneLogged } = done;
      const ended = { ...base, [`GET /api/devices/${ONLINE_ID}/commands`]: [doneLogged] };
      let calls = mockFetch({ ...ended, [`GET ${DETAIL}`]: done });
      await vi.advanceTimersByTimeAsync(3_000);
      expect(await within(log).findByText(new RegExp(FILE_ID))).toBeInTheDocument();
      // The row's badge says what its details say: the log is read again once they differ.
      const row = within(log).getByRole('button', { expanded: true });
      await waitFor(() => expect(row).toHaveTextContent(tr.capabilities.phone.log.statuses.done));
      expect(calls.filter((c) => c.path === `/api/devices/${ONLINE_ID}/commands`)).toHaveLength(1);
      await vi.advanceTimersByTimeAsync(10_000);
      expect(calls.filter((c) => c.path === DETAIL)).toHaveLength(1);

      // Opening the file asks for an address signed now, not the one read before.
      const go = vi.fn();
      const close = vi.fn();
      vi.spyOn(browser, 'openPending').mockReturnValue({ go, close });
      calls = mockFetch({
        ...ended,
        [`GET ${DETAIL}`]: { ...done, file_url: 'https://files.jeeta.example/files/a9?sig=second' },
      });
      await user.click(within(log).getByRole('button', { name: tr.capabilities.phone.log.file }));
      await waitFor(() => expect(go).toHaveBeenCalledWith('https://files.jeeta.example/files/a9?sig=second'));
      expect(calls.filter((c) => c.path === DETAIL)).toHaveLength(1);
      expect(close).not.toHaveBeenCalled();

      // An address that is neither https nor this computer's is never opened.
      mockFetch({ ...ended, [`GET ${DETAIL}`]: { ...done, file_url: 'http://files.jeeta.example/files/a9?sig=third' } });
      await user.click(within(log).getByRole('button', { name: tr.capabilities.phone.log.file }));
      await waitFor(() => expect(close).toHaveBeenCalledTimes(1));
      expect(go).toHaveBeenCalledTimes(1);

      // A read that fails opens nothing, not even the address signed before: the tab closes.
      mockFetch({
        ...ended,
        [`GET ${DETAIL}`]: withStatus(503, { code: 'UNAVAILABLE', message: 'down', details: {} }),
      });
      await user.click(within(log).getByRole('button', { name: tr.capabilities.phone.log.file }));
      await waitFor(() => expect(close).toHaveBeenCalledTimes(2));
      expect(go).toHaveBeenCalledTimes(1);
    } finally {
      vi.useRealTimers();
    }
  });

  it('a failed refresh keeps the phones, their logs and an open row on screen', async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    try {
      const user = userEvent.setup({ advanceTimers: vi.advanceTimersByTime });
      const tap = {
        command_id: '0193a000-0000-7000-8000-0000000000f4',
        capability_id: ONLINE_ID,
        kind: 'tap',
        command: { kind: 'tap', x: 540, y: 1200 },
        status: 'done',
        attempts: 1,
        reason: null,
        detail: null,
        requested_by: { kind: 'agent', connection_id: '0193a000-0000-7000-8000-0000000000c1', user_id: me.user_id },
        created_at: '2026-10-29T09:20:00Z',
        expires_at: '2026-10-29T09:25:00Z',
        leased_at: '2026-10-29T09:20:01Z',
        done_at: '2026-10-29T09:20:02Z',
      };
      const working = {
        ...answers(),
        [`GET /api/devices/${ONLINE_ID}/commands`]: [tap],
        [`GET /api/devices/commands/${tap.command_id}`]: { ...tap, result: { kind: 'done' }, file_url: null },
      };
      mockFetch(working);
      renderAt('/capabilities');
      await selectDevices(user);
      const phonePanel = await panelOf('Galaxy A52 (R58M00000XX)', user);
      const log = await within(phonePanel).findByRole('list', {
        name: tr.capabilities.phone.log.title,
      });
      await user.click(within(log).getByRole('button', { expanded: false }));
      expect(await within(log).findByText(/"x": 540/)).toBeInTheDocument();

      // The server is down for a while: what was read stays, with a line that it is not fresh.
      const down = withStatus(503, { code: 'UNAVAILABLE', message: 'down', details: {} });
      mockFetch({
        ...working,
        'GET /api/capabilities': down,
        [`GET /api/capabilities/${ONLINE_ID}`]: down,
        [`GET /api/devices/${ONLINE_ID}/commands`]: down,
      });
      await vi.advanceTimersByTimeAsync(15_000);
      await waitFor(() => expect(screen.getAllByText(tr.common.refreshFailed).length).toBeGreaterThanOrEqual(2));
      // No error view in place of the content (it carries a retry button, and the role alert).
      const errorViews = screen
        .queryAllByRole('alert')
        .filter((el) => within(el).queryByRole('button', { name: tr.common.retry }));
      expect(errorViews).toHaveLength(0);
      expect(phonePanel).toBeInTheDocument();
      expect(within(log).getByRole('button', { expanded: true })).toBeInTheDocument();
      expect(within(log).getByText(/"x": 540/)).toBeInTheDocument();

      // Back up: the line goes, the row is still open.
      mockFetch(working);
      await vi.advanceTimersByTimeAsync(15_000);
      await waitFor(() => expect(screen.queryByText(tr.common.refreshFailed)).toBeNull());
      expect(within(log).getByRole('button', { expanded: true })).toBeInTheDocument();
    } finally {
      vi.useRealTimers();
    }
  });

  it('the last-seen age moves on with each refresh of a silent phone', async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    try {
      const user = userEvent.setup({ advanceTimers: vi.advanceTimersByTime });
      const routes = answers();
      // The Tablet's registration stays where it is: 100 seconds ago when the test starts.
      const tablet = (routes['GET /api/capabilities'] as CapabilityOut[]).find((c) => c.capability.id === SILENT_ID);
      const at = seconds(100);
      if (tablet) tablet.capability.last_verified_at = at;
      mockFetch(routes);
      renderAt('/capabilities');
      await selectDevices(user);
      const ago = (s: number) => formatRelative(at, 'tr', new Date(Date.parse(at) + s * 1000));
      const status = async () => row(await panelOf('Tablet (R58M00000WW)', user), tr.capabilities.phone.status);
      await waitFor(async () => expect(await status()).toContain(ago(100)));
      await vi.advanceTimersByTimeAsync(120_000);
      await waitFor(async () => expect(await status()).toContain(ago(220)));
      expect(ago(220)).not.toBe(ago(100));
    } finally {
      vi.useRealTimers();
    }
  });

  it('a key issued after the pairing dialog was closed is dropped', async () => {
    const user = userEvent.setup();
    const secret = 'jt_cd34_kapatildiktan_sonra';
    const calls = mockFetch({
      ...answers(),
      'GET /api/capabilities': [],
      'POST /api/api-keys': delayed(300, {
        id: BRIDGE_KEY_ID,
        name: tr.capabilities.phone.pair.defaultName,
        prefix: 'jt_cd34',
        plaintext: secret,
        scopes: ['devices.bridge'],
        created_at: '2026-10-29T09:00:00Z',
      }),
    });
    renderAt('/capabilities');
    await selectDevices(user);
    await user.click(await screen.findByRole('button', { name: tr.capabilities.phone.pair.open }));
    await user.click(within(await screen.findByRole('dialog')).getByRole('button', { name: tr.capabilities.phone.pair.byKey }));
    const dialog = await screen.findByRole('dialog');
    await user.click(within(dialog).getByRole('button', { name: tr.apiKeys.dialog.submit }));
    // Closed while the key is being issued: closing is always possible.
    await user.click(within(dialog).getByRole('button', { name: tr.common.cancel }));
    await waitFor(() => expect(screen.queryByRole('dialog')).not.toBeInTheDocument());
    await waitFor(() => expect(calls.filter((c) => c.method === 'POST')).toHaveLength(1));
    await new Promise((resolve) => setTimeout(resolve, 400));
    // Opened again: a fresh form, and the late key's plaintext nowhere.
    await user.click(screen.getByRole('button', { name: tr.capabilities.phone.pair.open }));
    await user.click(within(await screen.findByRole('dialog')).getByRole('button', { name: tr.capabilities.phone.pair.byKey }));
    const again = await screen.findByRole('dialog');
    expect(within(again).getByRole('button', { name: tr.apiKeys.dialog.submit })).toBeInTheDocument();
    expect(within(again).getByRole('textbox', { name: new RegExp(`^${tr.fields.name}`) })).toHaveValue(
      tr.capabilities.phone.pair.defaultName,
    );
    expect(screen.queryByDisplayValue(secret)).not.toBeInTheDocument();
    expect(document.body.textContent).not.toContain(secret);
  });
});
