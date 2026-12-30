import { describe, expect, it, vi } from 'vitest';
import { act, cleanup, screen, waitFor, within } from '@testing-library/react';
import type { CapabilityOut } from '@/api/types';
import userEvent from '@testing-library/user-event';
import en from '@/i18n/en.json';
import i18n from '@/i18n/config';
import { browser } from '@/lib/browser';
import { formatRelative } from '@/lib/format';
import { rememberedFlow } from '@/lib/oauthFlow';
import {
  PAGE_ID,
  PENDING_ID,
  SMS_LINE_ID,
  budgetItems,
  capabilities,
  connectorHealth,
  groups,
  hooks,
  lostPage,
  me,
  repMe,
  smsLine,
} from '@/test/fixtures';
import { mockFetch, renderAt, withStatus } from '@/test/render';
import { HOOKS_KEY } from './capabilities/queries';

const routes = {
  'GET /api/auth/me': me,
  'GET /api/capabilities': capabilities,
  'GET /api/capability-groups': groups,
  'GET /api/budget/items': budgetItems,
  'GET /api/connectors/health': connectorHealth,
  'GET /api/connectors/hooks': hooks,
};

/** Every fixture capability plus a verified NetGSM line and a Facebook page to reconnect. */
const withConnectors = {
  ...routes,
  'GET /api/capabilities': [...capabilities, smsLine, lostPage],
};

/** A connection's row in the list: a button named by the connection first. */
const row = (name: string) => screen.queryByRole('button', { name: new RegExp(`^${name}`) });

/** Opens the connection `out` as its own panel, the one the canvas shows too; returns the panel. */
async function opened(out: CapabilityOut, answers: Record<string, unknown> = {}, me_ = me) {
  const calls = mockFetch({
    ...withConnectors,
    'GET /api/auth/me': me_,
    [`GET /api/capabilities/${out.capability.id}`]: out,
    ...answers,
  });
  const view = renderAt(`/capabilities?open=${out.capability.id}`);
  const dialog = await screen.findByRole('dialog');
  await within(dialog).findByRole('heading', { level: 2, name: out.capability.name });
  return { panel: within(dialog), calls, ...view };
}

/** The verified line as the server answers it: its non-secret details beside it. */
const workingLine: CapabilityOut = {
  ...smsLine,
  capability: { ...smsLine.capability, connector_public: { ...smsLine.capability.connector_public, access: { usercode: '8508001234', msgheader: 'ALFA' } } },
};

const pbx: CapabilityOut = {
  ...smsLine,
  capability: {
    ...smsLine.capability,
    id: '0193a000-0000-7000-8000-0000000000b1',
    kind_key: 'netgsm_pbx',
    name: 'Santral',
    connector_public: { ...smsLine.capability.connector_public, provider: 'netgsm' },
  },
};

describe('CapabilitiesPage', () => {
  it('lists every connection as one row with where it stands', async () => {
    mockFetch(withConnectors);
    renderAt('/capabilities');
    expect(await screen.findByRole('heading', { level: 1, name: 'Connections' })).toBeInTheDocument();
    await waitFor(() => expect(row('Atölye Instagram')).toBeInTheDocument());
    expect(row('Kampanya hattı')).toHaveTextContent(en.connections.standing.ok);
    expect(row('Atölye Instagram')).toHaveTextContent(en.connections.standing.pending);
    // What is wrong is said in place of the plain "Needs you".
    expect(row('Atölye sayfası')).toHaveTextContent(en.capabilities.connector.health.reconnect);
    expect(row('Eski hat')).toBeNull();
    expect(screen.getByRole('button', { name: en.connections.new })).toBeInTheDocument();
  });

  it('puts what needs the person first', async () => {
    mockFetch(withConnectors);
    renderAt('/capabilities');
    await waitFor(() => expect(row(lostPage.capability.name)).toBeInTheDocument());
    const asks = screen.getAllByRole('button').filter((b) => b.closest('[data-capability-id]')).map((b) => [en.connections.standing.attention, en.capabilities.connector.health.reconnect].some((w) => b.textContent!.includes(w)));
    expect(asks).toContain(false);
    expect(asks.indexOf(false)).toBeGreaterThan(asks.lastIndexOf(true));
    expect(asks[0]).toBe(true);
  });

  it('keeps a removed connection out of the list until it is asked for', async () => {
    const user = userEvent.setup();
    mockFetch(withConnectors);
    renderAt('/capabilities');
    await waitFor(() => expect(row('Kampanya hattı')).toBeInTheDocument());
    expect(row('Eski hat')).toBeNull();
    await user.selectOptions(screen.getByRole('combobox', { name: en.capabilities.workbench.statusLabel }), 'retired');
    expect(row('Eski hat')).toHaveTextContent(en.connections.standing.retired);
    expect(row('Kampanya hattı')).toBeNull();
  });

  it('opens a row as the connection itself, and the address keeps it', async () => {
    const user = userEvent.setup();
    mockFetch({ ...withConnectors, [`GET /api/capabilities/${SMS_LINE_ID}`]: smsLine });
    const { router } = renderAt('/capabilities');
    await waitFor(() => expect(row('Kampanya hattı')).toBeInTheDocument());
    await user.click(row('Kampanya hattı') as HTMLElement);
    expect(router.state.location.search).toBe(`?open=${SMS_LINE_ID}`);
    const panel = within(await screen.findByRole('dialog'));
    expect(await panel.findByRole('heading', { level: 2, name: 'Kampanya hattı' })).toBeInTheDocument();
    expect(panel.getByText(en.connections.standing.ok)).toBeInTheDocument();
  });

  it('renames a connection in place, sending only what changed, padded stored text included', async () => {
    const user = userEvent.setup();
    const inbox = { ...capabilities[3], capability: { ...capabilities[3].capability, description: 'Campaign\n', external_id: ' destek@acme.example ' } };
    const { panel, calls } = await opened(inbox, {
      [`PATCH /api/capabilities/${inbox.capability.id}`]: { capability: { ...inbox.capability, name: 'Yardım kutusu' }, effective_status: inbox.effective_status, verification_reset: false },
    });
    await user.click(panel.getByRole('button', { name: en.connections.rename }));
    const name = panel.getByRole('textbox', { name: en.fields.name });
    const save = panel.getByRole('button', { name: en.common.save });
    expect(save).toBeDisabled();
    await user.clear(name);
    await user.type(name, '  Yardım kutusu ');
    await user.click(save);
    await waitFor(() => expect(calls.find((c) => c.method === 'PATCH')?.body).toEqual({ name: 'Yardım kutusu' }));
  });

  it('offers nothing to change on a removed connection', async () => {
    const { panel } = await opened(capabilities[4]);
    expect(panel.queryByRole('button', { name: en.connections.rename })).not.toBeInTheDocument();
    expect(panel.queryByRole('button', { name: en.connections.remove })).not.toBeInTheDocument();
    expect(panel.queryByRole('heading', { name: en.connections.credentials })).not.toBeInTheDocument();
  });

  it('edits a working line in place: its details filled in, its password kept unless typed', async () => {
    const user = userEvent.setup();
    const { panel, calls } = await opened(workingLine, { 'POST /api/connectors/credentials': workingLine });
    expect(panel.getByRole('heading', { name: en.connections.credentials })).toBeInTheDocument();
    const password = panel.getByLabelText(en.connect.credentials.password);
    expect(password).toHaveValue('');
    expect(password).toHaveAttribute('placeholder', en.connect.edit.keep);
    const submit = panel.getByRole('button', { name: en.connect.edit.submit });
    expect(submit).toBeDisabled();
    const header = panel.getByLabelText(en.connect.credentials.msgheader);
    await user.clear(header);
    await user.type(header, 'BETA');
    await user.click(submit);
    await waitFor(() => expect(calls.find((c) => c.method === 'POST')?.body).toMatchObject({
      capability_id: SMS_LINE_ID, credential: { kind: 'netgsm_sms', usercode: '8508001234', msgheader: 'BETA' },
    }));
    // No password typed: none is sent, and the server keeps the sealed one.
    expect(JSON.stringify(calls.find((c) => c.method === 'POST')?.body)).not.toMatch(/"password":"[^"]/);
    // IYS stays beside it, optional.
    expect(panel.getByRole('button', { name: /IYS connection \(optional\)/ })).toBeInTheDocument();
  });

  it('says the working connection was kept when the new details do not pass the probe', async () => {
    const user = userEvent.setup();
    const { panel } = await opened(workingLine, {
      'POST /api/connectors/credentials': withStatus(422, { code: 'VALIDATION', message: 'refused', details: { field: 'credential', probe_failed: true, error_kind: 'auth' } }),
    });
    const header = panel.getByLabelText(en.connect.credentials.msgheader);
    await user.clear(header);
    await user.type(header, 'BETA');
    await user.click(panel.getByRole('button', { name: en.connect.edit.submit }));
    expect(await panel.findByText(i18n.t('connect.edit.refused', { reason: en.capabilities.connector.errorKinds.auth }))).toBeInTheDocument();
  });

  it('probes a connection and refreshes the list', async () => {
    const user = userEvent.setup();
    const { panel, calls } = await opened(smsLine, {
      [`POST /api/connectors/${SMS_LINE_ID}/probe`]: {
        result: { ok: true, latency_ms: 87, error_kind: null, error_reason: null, facts: { account_id: '8508001234' } },
        status: 'verified',
      },
    });
    const listed = () => calls.filter((c) => c.method === 'GET' && c.path === '/api/capabilities').length;
    const before = listed();
    await user.click(panel.getByRole('button', { name: en.connections.probe }));
    expect(await screen.findByText(en.connections.probeOk)).toBeInTheDocument();
    await waitFor(() => expect(listed()).toBeGreaterThan(before));
  });

  it('shows the comment and measuring lines the platform reports', async () => {
    for (const [comments, measure] of [['off', 'reconnect'], ['on', null]] as const) {
      const { panel, unmount } = await opened(capabilities[0], {
        'GET /api/connectors/health': connectorHealth.map((h) => (h.kind_key === 'instagram' ? { ...h, comments, measure } : h)),
      });
      expect(await panel.findByTestId('comment-status')).toHaveTextContent(en.capabilities.connector.comments[comments]);
      if (measure) expect(panel.getByTestId('measure-status')).toHaveTextContent(en.capabilities.connector.measureReconnect);
      else expect(panel.queryByTestId('measure-status')).toBeNull();
      unmount();
      cleanup();
    }
  });

  it('reconnects a Meta page by sending the browser to the provider, bound to it', async () => {
    const user = userEvent.setup();
    const assign = vi.spyOn(browser, 'assign').mockImplementation(() => {});
    const { panel, calls } = await opened(lostPage, {
      [`POST /api/connectors/${PAGE_ID}/reconnect`]: { authorize_url: 'https://oauth.test/meta/authorize?state=again', pending_id: PENDING_ID, expires_at: '2026-10-22T09:10:00Z' },
    });
    await user.click(await panel.findByRole('button', { name: en.connect.oauth.reconnectSubmit }));
    await waitFor(() => expect(assign).toHaveBeenCalledWith('https://oauth.test/meta/authorize?state=again'));
    expect(calls.some((c) => c.method === 'POST' && c.path === '/api/connectors/oauth/start')).toBe(false);
  });

  it('connects a declared Meta account through a sign-in bound to it, leaving no orphan', async () => {
    const user = userEvent.setup();
    const assign = vi.spyOn(browser, 'assign').mockImplementation(() => {});
    const instagramId = capabilities[0].capability.id;
    const { panel, calls } = await opened(capabilities[0], {
      [`POST /api/connectors/${instagramId}/reconnect`]: { authorize_url: 'https://oauth.test/meta/authorize?state=bound', pending_id: PENDING_ID, expires_at: '2099-10-22T09:10:00Z' },
    });
    expect(capabilities[0].capability.external_id).toBeNull();
    await user.click(await panel.findByRole('button', { name: i18n.t('connect.oauth.submit', { provider: 'Meta' }) }));
    await waitFor(() => expect(assign).toHaveBeenCalledWith('https://oauth.test/meta/authorize?state=bound'));
    expect(calls.some((c) => c.method === 'POST' && c.path === '/api/connectors/oauth/start')).toBe(false);
    expect(rememberedFlow()).toMatchObject({ pending_id: PENDING_ID, capability_id: instagramId, expires_at: '2099-10-22T09:10:00Z' });
  });

  it('lets a rep probe but change nothing', async () => {
    const { panel } = await opened(smsLine, {}, repMe);
    expect(panel.getByRole('button', { name: en.connections.probe })).toBeInTheDocument();
    expect(panel.queryByRole('heading', { name: en.connections.credentials })).not.toBeInTheDocument();
    expect(panel.queryByRole('button', { name: en.connections.remove })).not.toBeInTheDocument();
    expect(panel.queryByRole('button', { name: en.connections.rename })).not.toBeInTheDocument();
  });

  it('pbx_policy_toggle: saves recording on the PBX', async () => {
    const user = userEvent.setup();
    const { panel: sheet, calls } = await opened(pbx, {
      [`PUT /api/connectors/${pbx.capability.id}/pbx-policy`]: { capability_id: pbx.capability.id, call_mode: 'originate', recording_allowed: true },
    });
    const panel = within(sheet.getByRole('group', { name: en.capabilities.pbx.title }));
    const recording = panel.getByRole('switch', { name: en.capabilities.pbx.recording });
    expect(recording).toHaveAttribute('aria-checked', 'false');
    await user.click(recording);
    await waitFor(() => expect(calls.filter((c) => c.method === 'PUT').map((c) => c.body)).toEqual([{ recording_allowed: true }]));
  });

  it('offers a verified PBX\'s "Place a call" only to whoever holds calls.work', async () => {
    const caller = { ...repMe, memberships: [{ ...repMe.memberships[0], permissions: [...repMe.memberships[0].permissions, 'calls.work' as const] }] };
    const first = await opened(pbx, {}, caller);
    expect(first.panel.getByRole('link', { name: en.calls.place.open })).toHaveAttribute('href', '/calls');
    first.unmount();
    cleanup();
    const second = await opened(pbx, {}, repMe);
    expect(second.panel.queryByRole('link', { name: en.calls.place.open })).toBeNull();
  });

  it('voice_bridge_shows_engines_extension_and_heartbeat_age', async ({ onTestFinished }) => {
    vi.useFakeTimers({ toFake: ['Date'] });
    onTestFinished(() => { vi.useRealTimers(); });
    vi.setSystemTime(new Date('2026-11-09T12:00:00Z'));
    const at = new Date(Date.now() - 30_000).toISOString();
    const bridge: CapabilityOut = {
      ...smsLine,
      capability: {
        ...smsLine.capability, id: '0193a000-0000-7000-8000-0000000000b3', kind_key: 'voice_bridge', name: 'Voice bridge 101',
        reach: 'device', external_id: '101', has_sealed_config: false, last_verified_at: at,
        connector_public: { bridge: { extension: '101', codecs: ['PCMA', 'PCMU'], max_calls: 1,
          stt: { engine: 'vosk', model: 'vosk-model-small-tr-0.3' }, tts: { engine: 'piper', voice: 'tr_TR-fahrettin-medium' }, version: '0.1.0' } },
      },
    };
    const { panel: sheet } = await opened(bridge);
    const panel = within(sheet.getByRole('group', { name: en.capabilities.bridge.title }));
    expect(panel.getByText('vosk · vosk-model-small-tr-0.3')).toBeInTheDocument();
    expect(panel.getByText('piper · tr_TR-fahrettin-medium')).toBeInTheDocument();
    expect(panel.getByText('PCMA, PCMU')).toBeInTheDocument();
    expect(panel.getByText(formatRelative(at))).toBeInTheDocument();
    // Only its own registration verifies it: no verification by evidence, no verification age.
    await userEvent.click(sheet.getByRole('button', { name: new RegExp(en.connections.more) }));
    expect(sheet.queryByRole('button', { name: en.capabilities.actions.verify })).toBeNull();
    expect(sheet.queryByText(i18n.t('capabilities.policy.verifyAge', { days: 30 }))).toBeNull();
  });

  it('verifies a device by evidence, and says how long a verification lasts', async () => {
    const user = userEvent.setup();
    const { panel } = await opened(capabilities[2]);
    await user.click(panel.getByRole('button', { name: new RegExp(en.connections.more) }));
    expect(panel.getByRole('button', { name: en.capabilities.actions.verify })).toBeInTheDocument();
    expect(panel.getByText(i18n.t('capabilities.policy.verifyAge', { days: 30 }))).toBeInTheDocument();
  });

  it('shows the webhook addresses to register at the providers, each one to copy', async () => {
    const user = userEvent.setup();
    const writeText = vi.fn(async () => {});
    Object.defineProperty(navigator, 'clipboard', { value: { writeText }, configurable: true });
    mockFetch(routes);
    renderAt('/capabilities');
    await userEvent.click(await screen.findByRole('tab', { name: en.capabilities.workbench.technicalTab }));
    const section = (await screen.findByRole('heading', { name: en.capabilities.hooks.title })).closest(
      'section',
    ) as HTMLElement;
    expect(await within(section).findByText(en.capabilities.hooks.netgsmHelp)).toBeInTheDocument();
    for (const hook of hooks.netgsm) {
      const field = within(section).getByRole('textbox', {
        name: i18n.t(`capabilities.hooks.purposes.${hook.purpose}`),
      });
      expect(field).toHaveValue(hook.url);
    }
    const meta = within(section).getByRole('textbox', { name: en.capabilities.hooks.metaUrl });
    expect(meta).toHaveValue(hooks.meta?.url);
    expect(within(section).getByText(en.capabilities.hooks.verifyTokenHint)).toBeInTheDocument();
    // The TikTok app's callback URL, with the events it acts on.
    const tiktok = within(section).getByRole('textbox', { name: en.capabilities.hooks.tiktokUrl });
    expect(tiktok).toHaveValue(hooks.tiktok?.url);
    expect(within(section).getByText(/authorization\.removed, post\.publish\.failed/)).toBeInTheDocument();
    // The first copy button copies the incoming-SMS address.
    await user.click(within(section).getAllByRole('button', { name: en.common.copy })[0]);
    await waitFor(() => expect(writeText).toHaveBeenCalledWith(hooks.netgsm[0].url));
  });

  it('says so when the platform has no Meta app yet', async () => {
    mockFetch({ ...routes, 'GET /api/connectors/hooks': { ...hooks, meta: null } });
    renderAt('/capabilities');
    await userEvent.click(await screen.findByRole('tab', { name: en.capabilities.workbench.technicalTab }));
    expect(await screen.findByText(en.capabilities.hooks.metaMissing)).toBeInTheDocument();
    expect(screen.queryByRole('textbox', { name: en.capabilities.hooks.metaUrl })).not.toBeInTheDocument();
  });

  it('shows the TikTok messaging webhook beside the posting one, registered by the operator through TikTok\'s API', async () => {
    const dm = { url: 'https://panel.example.invalid/hooks/tiktok_dm', events: ['im_receive_msg', 'im_send_msg', 'im_referral_msg'] };
    mockFetch({ ...routes, 'GET /api/connectors/hooks': { ...hooks, tiktok_dm: dm } });
    renderAt('/capabilities');
    await userEvent.click(await screen.findByRole('tab', { name: en.capabilities.workbench.technicalTab }));
    const field = await screen.findByRole('textbox', { name: en.capabilities.hooks.tiktokDmUrl });
    expect(field).toHaveValue(dm.url);
    expect(screen.getByRole('heading', { name: en.capabilities.hooks.tiktokDmTitle })).toBeInTheDocument();
    expect(screen.getByText(/im_receive_msg, im_send_msg, im_referral_msg/)).toBeInTheDocument();
    expect(screen.getByText(/TikTok's webhook API/)).toBeInTheDocument();
    // The posting app's address stays as it was.
    expect(screen.getByRole('textbox', { name: en.capabilities.hooks.tiktokUrl })).toHaveValue(hooks.tiktok?.url);
  });

  it('shows no TikTok messaging address while the platform has no TikTok messaging app', async () => {
    for (const tiktok_dm of [null, undefined]) {
      mockFetch({ ...routes, 'GET /api/connectors/hooks': { ...hooks, tiktok_dm } });
      const view = renderAt('/capabilities');
      await userEvent.click(await screen.findByRole('tab', { name: en.capabilities.workbench.technicalTab }));
      expect(await screen.findByText(en.capabilities.hooks.netgsmHelp)).toBeInTheDocument();
      expect(screen.queryByRole('textbox', { name: en.capabilities.hooks.tiktokDmUrl })).not.toBeInTheDocument();
      view.unmount();
    }
  });

  it('shows no TikTok address while the platform has no TikTok app', async () => {
    for (const tiktok of [null, undefined]) {
      mockFetch({ ...routes, 'GET /api/connectors/hooks': { ...hooks, tiktok } });
      const view = renderAt('/capabilities');
    await userEvent.click(await screen.findByRole('tab', { name: en.capabilities.workbench.technicalTab }));
      expect(await screen.findByText(en.capabilities.hooks.netgsmHelp)).toBeInTheDocument();
      expect(screen.queryByRole('textbox', { name: en.capabilities.hooks.tiktokUrl })).not.toBeInTheDocument();
      view.unmount();
    }
  });

  it('never shows nor asks for the hook tokens without capabilities.manage', async () => {
    const calls = mockFetch({ ...routes, 'GET /api/auth/me': repMe });
    renderAt('/capabilities');
    await waitFor(() => expect(row('Atölye Instagram')).toBeInTheDocument());
    expect(screen.queryByRole('heading', { name: en.capabilities.hooks.title })).not.toBeInTheDocument();
    expect(calls.some((c) => c.path === '/api/connectors/hooks')).toBe(false);
  });

  it('drops the hook addresses from the query cache once they leave the screen', async () => {
    mockFetch(routes);
    const { router, client } = renderAt('/capabilities');
    await userEvent.click(await screen.findByRole('tab', { name: en.capabilities.workbench.technicalTab }));
    expect(
      await screen.findByRole('textbox', { name: i18n.t('capabilities.hooks.purposes.mo') }),
    ).toHaveValue(hooks.netgsm[0].url);
    expect(client.getQueryData(HOOKS_KEY)).toEqual(hooks);
    await act(async () => {
      await router.navigate('/budget');
    });
    await waitFor(() => expect(client.getQueryCache().find({ queryKey: HOOKS_KEY })).toBeUndefined());
  });
});
