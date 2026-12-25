import { describe, expect, it, vi } from 'vitest';
import { fireEvent, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import i18n from '@/i18n/config';
import tr from '@/i18n/tr.json';
import { browser } from '@/lib/browser';
import { PAGE_ID, PENDING_ID, SMS_LINE_ID, capabilities, connectorHealth, lostPage, me, repMe, smsLine } from '@/test/fixtures';
import { delayed, mockFetch, renderAt, withStatus } from '@/test/render';

const started = {
  authorize_url: 'https://oauth.test/meta/authorize?state=signed-state',
  pending_id: PENDING_ID,
  expires_at: '2026-10-22T09:10:00Z',
};

/**
 * The platform tiles (owner request 2026-12-10): every provider's kinds on one page, in sections by
 * what they are for. `_provider` names the provider the test means, for the reader.
 */
function providerSection(_provider: string): HTMLElement {
  // From a chosen platform, back to all of them first.
  const back = screen.queryByRole('button', { name: tr.connect.back });
  if (back) fireEvent.click(back);
  return screen.getByRole('region', { name: tr.connect.picker });
}

it('shows every platform as a tile in its section, and one chosen platform alone with a way back', async()=>{
  const user=userEvent.setup();
  mockFetch({'GET /api/auth/me':me});
  renderAt('/connect');
  const picker=await screen.findByRole('region',{name:tr.connect.picker});
  for (const group of ['messages','ads','phone'] as const) expect(within(picker).getByRole('heading',{name:tr.connect.groups[group]})).toBeInTheDocument();
  expect(within(picker).getByRole('button',{name:'Instagram'})).toBeInTheDocument();
  expect(within(picker).getByRole('button',{name:tr.capabilities.kinds.google_ads})).toBeInTheDocument();
  expect(within(picker).getByRole('button',{name:tr.capabilities.kinds.mailbox})).toBeInTheDocument();
  await user.click(within(picker).getByRole('button',{name:'Facebook sayfası'}));
  expect(screen.getByRole('button',{name:i18n.t('connect.oauth.submit',{provider:'Meta'})})).toBeInTheDocument();
  expect(screen.queryByRole('region',{name:tr.connect.picker})).not.toBeInTheDocument();
  await user.click(screen.getByRole('button',{name:tr.connect.back}));
  expect(screen.queryByRole('button',{name:i18n.t('connect.oauth.submit',{provider:'Meta'})})).not.toBeInTheDocument();
  expect(await screen.findByRole('region',{name:tr.connect.picker})).toBeInTheDocument();
});

it('shows a sign-in the platform has not opened as closed, and offers no way into it', async()=>{
  const calls=mockFetch({'GET /api/auth/me':me,'GET /api/connectors/sign-ins':[
    {kind_key:'tiktok_dm',flow:null,available:false},{kind_key:'instagram',flow:null,available:true},{kind_key:'mailbox',flow:'microsoft_mail',available:false},
  ]});
  const {unmount}=renderAt('/connect');
  const picker=await screen.findByRole('region',{name:tr.connect.picker});
  const closed=within(picker).getByRole('button',{name:tr.capabilities.kinds.tiktok_dm});
  await waitFor(()=>expect(closed).toBeDisabled());
  expect(closed).toHaveAccessibleDescription(tr.connect.state.closed);
  expect(within(picker).getByRole('button',{name:'Instagram'})).toBeEnabled();
  unmount();
  // Asked for by link: said, with no button that could only fail.
  renderAt('/connect?kind=tiktok_dm');
  expect(await screen.findByText(i18n.t('providerSetup.notOpen',{provider:'TikTok'}))).toBeInTheDocument();
  expect(screen.queryByRole('button',{name:i18n.t('connect.oauth.submit',{provider:'TikTok'})})).not.toBeInTheDocument();
  expect(calls.some((c)=>c.method==='POST')).toBe(false);
});

it('marks a connection whose grant lacks its messages as one to reconnect, whatever its probe says', async()=>{
  const base=capabilities[0];
  const dm={effective_status:'verified' as const,capability:{...base.capability,id:'cap-dm',name:'atolye mesaj',kind_key:'instagram_dm',status:'verified' as const,connector_public:{}}};
  mockFetch({'GET /api/auth/me':me,'GET /api/capabilities':[dm],'GET /api/capabilities/cap-dm':dm,
    'GET /api/connectors/health':[{...connectorHealth[0],capability_id:'cap-dm',kind_key:'instagram_dm',ok:true,reconnect_required:false,messages:'reconnect'}]});
  renderAt('/connect');
  const picker=await screen.findByRole('region',{name:tr.connect.picker});
  const tile=within(picker).getByRole('button',{name:tr.capabilities.kinds.instagram_dm});
  await waitFor(()=>expect(tile).toHaveAccessibleDescription(new RegExp(tr.connect.state.attention)));
  await userEvent.setup().click(tile);
  expect(await screen.findByTestId('message-status')).toBeInTheDocument();
  expect(screen.getAllByText(tr.connections.standing.attention).length).toBeGreaterThan(0);
  expect(await screen.findByRole('button',{name:tr.connect.oauth.reconnectSubmit})).toBeInTheDocument();
});

it('marks the platforms already connected, and sends one that needs it to its reconnection', async()=>{
  const user=userEvent.setup();
  const base=capabilities[0];
  const live={effective_status:'verified' as const,capability:{...base.capability,id:'cap-ig',name:'atolye',kind_key:'instagram',status:'verified' as const}};
  const broken={effective_status:'verified' as const,capability:{...base.capability,id:'cap-ads',name:'Reklam hesabı',kind_key:'meta_ads',status:'verified' as const,connector_public:{reconnect_required:true}}};
  mockFetch({'GET /api/auth/me':me,'GET /api/capabilities':[live,broken],'GET /api/capabilities/cap-ads':broken});
  renderAt('/connect');
  const picker=await screen.findByRole('region',{name:tr.connect.picker});
  await waitFor(()=>expect(within(picker).getByRole('button',{name:'Instagram'})).toHaveAccessibleDescription(new RegExp(tr.connect.state.connected)));
  expect(within(picker).getByRole('button',{name:'Instagram'})).toHaveAccessibleDescription(new RegExp(tr.connect.state.connected));
  const ads=within(picker).getByRole('button',{name:tr.capabilities.kinds.meta_ads});
  expect(ads).toHaveAccessibleDescription(new RegExp(tr.connect.state.attention));
  await user.click(ads);
  // The one that needs reconnecting opens as that connection, where it is renewed.
  expect(await screen.findByRole('heading',{level:2,name:'Reklam hesabı'})).toBeInTheDocument();
});

describe('ConnectPage', () => {
  it('starts an OAuth flow for a Meta kind and sends the browser to the provider', async () => {
    const user = userEvent.setup();
    const assign = vi.spyOn(browser, 'assign').mockImplementation(() => {});
    const calls = mockFetch({ 'GET /api/auth/me': me, 'POST /api/connectors/oauth/start': started });
    renderAt('/connect');
    expect(await screen.findByRole('region', { name: tr.connect.picker })).toBeInTheDocument();
    await user.click(within(providerSection(tr.connect.providers.meta)).getByRole('button', { name: 'Facebook sayfası' }));
    // A Meta kind signs in at the provider: no credentials are asked for.
    expect(screen.queryByLabelText(tr.connect.credentials.password)).not.toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: i18n.t('connect.oauth.submit', { provider: 'Meta' }) }));
    await waitFor(() => expect(assign).toHaveBeenCalledWith(started.authorize_url));
    const start = calls.find((c) => c.method === 'POST');
    expect(start?.path).toBe('/api/connectors/oauth/start');
    expect(start?.body).toEqual({ kind_key: 'facebook_page' });
  });

  it('does not offer Facebook comments, which no sign-in can connect yet', async () => {
    mockFetch({ 'GET /api/auth/me': me });
    renderAt('/connect?kind=review_facebook');
    expect(await screen.findByRole('region', { name: tr.connect.picker })).toBeInTheDocument();
    const meta = within(providerSection(tr.connect.providers.meta));
    expect(meta.getByRole('button', { name: 'Messenger' })).toBeInTheDocument();
    expect(meta.queryByRole('button', { name: tr.capabilities.kinds.review_facebook })).not.toBeInTheDocument();
    // Asked for by link, it is not preselected either: no sign-in button appears.
    expect(screen.queryByRole('button', { name: i18n.t('connect.oauth.submit', { provider: 'Meta' }) })).not.toBeInTheDocument();
  });

  it('never sends the browser anywhere but an https provider page', async () => {
    const user = userEvent.setup();
    const assign = vi.spyOn(browser, 'assign').mockImplementation(() => {});
    mockFetch({
      'GET /api/auth/me': me,
      'POST /api/connectors/oauth/start': { ...started, authorize_url: 'javascript:alert(1)' },
    });
    renderAt('/connect?kind=x');
    await user.click(await screen.findByRole('button', { name: i18n.t('connect.oauth.submit', { provider: 'X' }) }));
    expect(await screen.findByText(tr.errors.unknown)).toBeInTheDocument();
    expect(assign).not.toHaveBeenCalled();
  });

  it('enters NetGSM credentials, never shows the password again, and shows the probe outcome', async () => {
    const user = userEvent.setup();
    const calls = mockFetch({ 'GET /api/auth/me': me, 'POST /api/connectors/credentials': smsLine, [`GET /api/capabilities/${SMS_LINE_ID}`]: smsLine });
    const { client } = renderAt('/connect');
    await screen.findByRole('region', { name: tr.connect.picker });
    await user.click(within(providerSection(tr.connect.providers.netgsm)).getByRole('button', { name: 'SMS hattı' }));
    const password = screen.getByLabelText(tr.connect.credentials.password);
    expect(password).toHaveAttribute('type', 'text');
    expect(password).toHaveClass('secret-masked');
    await user.type(screen.getByLabelText(tr.connect.credentials.name), 'Kampanya hattı');
    await user.type(screen.getByLabelText(tr.connect.credentials.usercode), '8508001234');
    await user.type(password, 'gizli-parola-1');
    await user.type(screen.getByLabelText(tr.connect.credentials.msgheader), 'ALFA');
    await user.click(screen.getByRole('button', { name: tr.connect.credentials.submit }));

    // Saved, the new connection opens as itself: the same panel every saved connection has.
    expect(await screen.findByRole('heading', { level: 2, name: 'Kampanya hattı' })).toBeInTheDocument();
    expect(screen.getByText(tr.connections.standing.ok)).toBeInTheDocument();
    const sent = calls.find((c) => c.method === 'POST');
    expect(sent?.path).toBe('/api/connectors/credentials');
    expect(sent?.body).toEqual({
      kind_key: 'sms_line',
      name: 'Kampanya hattı',
      credential: { kind: 'netgsm_sms', usercode: '8508001234', password: 'gizli-parola-1', msgheader: 'ALFA' },
    });
    // The password is gone from the page, and no query holds it.
    expect(document.body.innerHTML).not.toContain('gizli-parola-1');
    const cached = JSON.stringify(client.getQueryCache().getAll().map((q) => q.state.data));
    expect(cached).not.toContain('gizli-parola-1');
  });

  it("shows a failed probe in the panel's words", async () => {
    const user = userEvent.setup();
    const failed = {
      ...smsLine,
      capability: {
        ...smsLine.capability,
        status: 'unreachable' as const,
        connector_public: {
          ...smsLine.capability.connector_public,
          health: { ok: false, at: '2026-10-22T08:00:00Z', latency_ms: 30, error_kind: 'auth' },
          reconnect_required: true,
        },
      },
      effective_status: 'unreachable' as const,
    };
    mockFetch({ 'GET /api/auth/me': me, 'POST /api/connectors/credentials': failed, [`GET /api/capabilities/${SMS_LINE_ID}`]: failed });
    renderAt('/connect?kind=netgsm_pbx');
    await user.type(await screen.findByLabelText(tr.connect.credentials.name), 'Santral');
    await user.type(screen.getByLabelText(tr.connect.credentials.username), 'santral-kullanici');
    await user.type(screen.getByLabelText(tr.connect.credentials.trunk), '08500000000');
    await user.type(screen.getByLabelText(tr.connect.credentials.password), 'gizli-parola-2');
    await user.click(screen.getByRole('button', { name: tr.connect.credentials.submit }));
    expect(
      await screen.findByText(
        i18n.t('connect.result.failed', { reason: tr.capabilities.connector.errorKinds.auth }),
      ),
    ).toBeInTheDocument();
  });

  it('shows_probe_reason_line: the provider line under the kind sentence', async () => {
    const user = userEvent.setup();
    const line = 'auth: netgsm: HTTP 401 Kullanici dogrulanamadi';
    const failed = {
      ...smsLine,
      capability: {
        ...smsLine.capability,
        status: 'unreachable' as const,
        connector_public: {
          ...smsLine.capability.connector_public,
          health: { ok: false, at: '2026-10-22T08:00:00Z', latency_ms: 30, error_kind: 'auth', reason: line },
          reconnect_required: true,
        },
      },
      effective_status: 'unreachable' as const,
    };
    mockFetch({ 'GET /api/auth/me': me, 'POST /api/connectors/credentials': failed, [`GET /api/capabilities/${SMS_LINE_ID}`]: failed });
    renderAt('/connect?kind=netgsm_pbx');
    await user.type(await screen.findByLabelText(tr.connect.credentials.name), 'Santral');
    await user.type(screen.getByLabelText(tr.connect.credentials.username), 'santral-kullanici');
    await user.type(screen.getByLabelText(tr.connect.credentials.trunk), '08500000000');
    await user.type(screen.getByLabelText(tr.connect.credentials.password), 'gizli-parola-2');
    await user.click(screen.getByRole('button', { name: tr.connect.credentials.submit }));
    expect(
      await screen.findByText(
        i18n.t('connect.result.failed', { reason: tr.capabilities.connector.errorKinds.auth }),
      ),
    ).toBeInTheDocument();
    expect(
      screen.getByText(i18n.t('capabilities.connector.reasonLine', { reason: line })),
    ).toBeInTheDocument();
  });

  it('enters credentials for an existing line by its id', async () => {
    const user = userEvent.setup();
    const declared = {
      ...smsLine,
      capability: { ...smsLine.capability, status: 'declared' as const, has_sealed_config: false },
      effective_status: 'declared' as const,
    };
    const calls = mockFetch({
      'GET /api/auth/me': me,
      [`GET /api/capabilities/${SMS_LINE_ID}`]: declared,
      'POST /api/connectors/credentials': smsLine,
    });
    renderAt(`/connect?capability=${SMS_LINE_ID}`);
    // The old address opens that connection's own panel, where its credentials are entered.
    expect(await screen.findByRole('heading', { level: 2, name: 'Kampanya hattı' })).toBeInTheDocument();
    // The kind is the capability's; no name is asked for.
    expect(screen.queryByLabelText(tr.connect.credentials.name)).not.toBeInTheDocument();
    await user.type(screen.getByLabelText(tr.connect.credentials.usercode), '8508001234');
    await user.type(screen.getByLabelText(tr.connect.credentials.password), 'gizli-parola-3');
    await user.type(screen.getByLabelText(tr.connect.credentials.msgheader), 'ALFA');
    await user.click(screen.getByRole('button', { name: tr.connect.credentials.submit }));
    await waitFor(() => expect(calls.find((c) => c.method === 'POST')?.body).toEqual({
      capability_id: SMS_LINE_ID,
      credential: { kind: 'netgsm_sms', usercode: '8508001234', password: 'gizli-parola-3', msgheader: 'ALFA' },
    }));
  });

  it('signs a declared page that names its account in for that capability', async () => {
    const user = userEvent.setup();
    const assign = vi.spyOn(browser, 'assign').mockImplementation(() => {});
    const declared = {
      ...lostPage,
      capability: { ...lostPage.capability, status: 'declared' as const, has_sealed_config: false },
      effective_status: 'declared' as const,
    };
    const calls = mockFetch({
      'GET /api/auth/me': me,
      [`GET /api/capabilities/${PAGE_ID}`]: declared,
      [`POST /api/connectors/${PAGE_ID}/reconnect`]: started,
    });
    renderAt(`/connect?capability=${PAGE_ID}`);
    await user.click(await screen.findByRole('button', { name: i18n.t('connect.oauth.submit', { provider: 'Meta' }) }));
    await waitFor(() => expect(assign).toHaveBeenCalledWith(started.authorize_url));
    // Bound to the capability, so confirming renews it rather than adding a second one.
    expect(calls.find((c) => c.method === 'POST')?.path).toBe(`/api/connectors/${PAGE_ID}/reconnect`);
  });

  it('binds a declared account without an id: the first account chosen becomes it', async () => {
    const user = userEvent.setup();
    const assign = vi.spyOn(browser, 'assign').mockImplementation(() => {});
    const declared = capabilities[0];
    const id = declared.capability.id;
    const calls = mockFetch({
      'GET /api/auth/me': me,
      [`GET /api/capabilities/${id}`]: declared,
      [`POST /api/connectors/${id}/reconnect`]: started,
    });
    renderAt(`/connect?capability=${id}`);
    expect(await screen.findByText(tr.connect.oauth.firstBindsNote)).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: i18n.t('connect.oauth.submit', { provider: 'Meta' }) }));
    await waitFor(() => expect(assign).toHaveBeenCalledWith(started.authorize_url));
    expect(calls.filter((c) => c.method === 'POST').map((c) => c.path)).toEqual([`/api/connectors/${id}/reconnect`]);
  });

  it('shows X no credential form, and keeps a pasted Meta token behind Advanced', async () => {
    const user = userEvent.setup();
    const calls = mockFetch({ 'GET /api/auth/me': me, 'POST /api/connectors/credentials': smsLine });
    renderAt('/connect');
    await screen.findByRole('region', { name: tr.connect.picker });
    await user.click(within(providerSection(tr.connect.providers.x)).getByRole('button', { name: 'X' }));
    expect(screen.queryByLabelText(tr.connect.credentials.password)).not.toBeInTheDocument();
    expect(screen.queryByRole('button', { name: new RegExp(tr.connect.advanced) })).not.toBeInTheDocument();

    await user.click(within(providerSection(tr.connect.providers.meta)).getByRole('button', { name: 'Facebook sayfası' }));
    expect(screen.queryByLabelText(tr.connect.token.accessToken)).not.toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: new RegExp(tr.connect.advanced) }));
    const token = screen.getByLabelText(tr.connect.token.accessToken);
    expect(token).toHaveAttribute('type', 'text');
    expect(token).toHaveClass('secret-masked');
    await user.type(screen.getByLabelText(tr.connect.credentials.name), 'Atölye sayfası');
    await user.type(token, 'EAAB-yapistirilan');
    // A page token needs its page id.
    const submit = screen.getByRole('button', { name: tr.connect.token.submit });
    expect(submit).toBeDisabled();
    await user.type(screen.getByLabelText(tr.connect.token.externalId), 'page-1');
    await user.click(submit);
    await waitFor(() =>
      expect(calls.find((c) => c.method === 'POST')?.body).toEqual({
        kind_key: 'facebook_page',
        name: 'Atölye sayfası',
        external_id: 'page-1',
        credential: { kind: 'meta_token', access_token: 'EAAB-yapistirilan' },
      }),
    );
  });

  it('offers nothing to change to someone who may not', async () => {
    mockFetch({ 'GET /api/auth/me': repMe, 'GET /api/capabilities': [] });
    renderAt('/connect');
    expect(await screen.findByText(tr.capabilities.workbench.managerNeeded)).toBeInTheDocument();
    expect(screen.queryByRole('region', { name: tr.connect.picker })).not.toBeInTheDocument();
    expect(screen.queryByRole('group', { name: tr.connect.providers.meta })).not.toBeInTheDocument();
  });
});

 it('connects a mailbox on another host with its servers, and clears its password after probing', async () => {
    const user = userEvent.setup();
    const mailbox = { ...smsLine, capability: { ...smsLine.capability, kind_key: 'mailbox', name: 'Support' } };
    const calls = mockFetch({ 'GET /api/auth/me': me, 'POST /api/connectors/credentials': mailbox, [`GET /api/capabilities/${SMS_LINE_ID}`]: mailbox });
    const { client } = renderAt('/connect?kind=mailbox');
    await screen.findByText(tr.connect.mail.title);
    await user.click(screen.getByRole('button', { name: tr.connect.mail.other }));
    for (const [label, value] of [
      [tr.connect.mail.name, 'Support'], [tr.connect.mail.address, 'support@example.com'],
      [tr.connect.mail.password, 'private-mail-password'], [tr.connect.mail.smtp_host, 'smtp.example.com'],
      [tr.connect.mail.imap_host, 'imap.example.com'],
    ]) await user.type(screen.getByLabelText(label), value);
    expect(screen.getByLabelText(tr.connect.mail.password)).toHaveAttribute('type', 'text');
    expect(screen.getByLabelText(tr.connect.mail.password)).toHaveClass('secret-masked');
    await user.selectOptions(screen.getByLabelText(tr.connect.mail.tls), 'start_tls');
    await user.click(screen.getByRole('button', { name: tr.connect.credentials.submit }));
    expect(await screen.findByRole('heading', { level: 2, name: 'Support' })).toBeInTheDocument();
    expect(calls.find((c) => c.method === 'POST')?.body).toEqual({ kind_key: 'mailbox', name: 'Support', credential: {
      kind: 'mailbox', smtp_host: 'smtp.example.com', smtp_port: 587, imap_host: 'imap.example.com', imap_port: 143,
      username: 'support@example.com', password: 'private-mail-password', from_address: 'support@example.com', tls: 'start_tls',
    } });
    expect(document.body.innerHTML).not.toContain('private-mail-password');
    expect(JSON.stringify(client.getQueryCache().getAll().map((q) => q.state.data))).not.toContain('private-mail-password');
  });

 it('connects a Titan mailbox with only its address and password', async () => {
    const user = userEvent.setup();
    const mailbox = { ...smsLine, capability: { ...smsLine.capability, kind_key: 'mailbox', name: 'Atölye' } };
    const calls = mockFetch({ 'GET /api/auth/me': me, 'POST /api/connectors/credentials': mailbox, [`GET /api/capabilities/${SMS_LINE_ID}`]: mailbox });
    renderAt('/connect?kind=mailbox');
    await screen.findByText(tr.connect.mail.title);
    await user.click(screen.getByRole('button', { name: 'Titan' }));
    // The servers are known: folded away, never asked.
    expect(screen.queryByLabelText(tr.connect.mail.smtp_host)).not.toBeInTheDocument();
    await user.type(screen.getByLabelText(tr.connect.mail.name), 'Atölye');
    await user.type(screen.getByLabelText(tr.connect.mail.address), 'info@figurunica.com');
    await user.type(screen.getByLabelText(tr.connect.mail.password), 'titan-password');
    await user.click(screen.getByRole('button', { name: tr.connect.credentials.submit }));
    await waitFor(() => expect(calls.find((c) => c.method === 'POST')?.body).toEqual({ kind_key: 'mailbox', name: 'Atölye', credential: {
      kind: 'mailbox', smtp_host: 'smtp.titan.email', smtp_port: 465, imap_host: 'imap.titan.email', imap_port: 993,
      username: 'info@figurunica.com', password: 'titan-password', from_address: 'info@figurunica.com', tls: 'implicit',
    } }));
  });

 it('knows a Gmail address by itself, and asks for its app password', async () => {
    const user = userEvent.setup();
    mockFetch({ 'GET /api/auth/me': me });
    renderAt('/connect?kind=mailbox');
    await user.type(await screen.findByLabelText(tr.connect.mail.address), 'atolye@gmail.com');
    expect(screen.getByRole('button', { name: 'Gmail' })).toHaveAttribute('aria-pressed', 'true');
    expect(screen.getByLabelText(tr.connect.mail.appPassword)).toBeInTheDocument();
  });

 it('signs a Gmail mailbox in with Google, the app password tucked away', async () => {
    const user = userEvent.setup();
    const assign = vi.spyOn(browser, 'assign').mockImplementation(() => {});
    const calls = mockFetch({ 'GET /api/auth/me': me, 'POST /api/connectors/oauth/start': started });
    renderAt('/connect?kind=mailbox');
    await user.click(await screen.findByRole('button', { name: 'Gmail' }));
    expect(screen.queryByLabelText(tr.connect.mail.appPassword)).not.toBeInTheDocument();
    expect(screen.getByRole('button', { name: new RegExp(tr.connect.mail.withPassword) })).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: tr.connect.mail.signInGoogle }));
    await waitFor(() => expect(assign).toHaveBeenCalledWith(started.authorize_url));
    expect(calls.find((c) => c.method === 'POST')?.body).toEqual({ kind_key: 'mailbox', flow: 'google_mail' });
  });

 it('connects Outlook only by signing in with Microsoft', async () => {
    const user = userEvent.setup();
    vi.spyOn(browser, 'assign').mockImplementation(() => {});
    const calls = mockFetch({ 'GET /api/auth/me': me, 'POST /api/connectors/oauth/start': withStatus(409, { code: 'CONFLICT', message: 'x', details: { reason: 'provider_app_not_configured', app: 'microsoft_mail' } }) });
    renderAt('/connect?kind=mailbox');
    await user.click(await screen.findByRole('button', { name: 'Outlook' }));
    expect(screen.queryByLabelText(tr.connect.mail.password)).not.toBeInTheDocument();
    expect(screen.queryByRole('button', { name: new RegExp(tr.connect.mail.withPassword) })).not.toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: tr.connect.mail.signInMicrosoft }));
    expect(await screen.findByText(tr.connect.mail.signInNotSetUp)).toBeInTheDocument();
    expect(calls.find((c) => c.method === 'POST')?.body).toEqual({ kind_key: 'mailbox', flow: 'microsoft_mail' });
  });

 it('signs a signed-in mailbox in again instead of asking for a password', async () => {
    const user = userEvent.setup();
    const assign = vi.spyOn(browser, 'assign').mockImplementation(() => {});
    const mailbox = { ...smsLine, capability: { ...smsLine.capability, kind_key: 'mailbox', name: 'Gmail', has_sealed_config: true,
      connector_public: { access: { from_address: 'atolye@gmail.com', smtp_host: 'smtp.gmail.com', imap_host: 'imap.gmail.com', sign_in: 'google' } } } };
    const calls = mockFetch({ 'GET /api/auth/me': me, [`GET /api/capabilities/${SMS_LINE_ID}`]: mailbox, [`POST /api/connectors/${SMS_LINE_ID}/reconnect`]: started });
    renderAt(`/capabilities?open=${SMS_LINE_ID}`);
    await user.click(await screen.findByRole('button', { name: tr.connect.mail.signInAgain }));
    await waitFor(() => expect(assign).toHaveBeenCalledWith(started.authorize_url));
    expect(screen.queryByLabelText(tr.connect.mail.appPassword)).not.toBeInTheDocument();
    expect(calls.some((c) => c.path === `/api/connectors/${SMS_LINE_ID}/reconnect`)).toBe(true);
  });

 it('attaches optional IYS credentials to the existing SMS line without replacing SMS', async () => {
    const user = userEvent.setup();
    const calls = mockFetch({ 'GET /api/auth/me': me, [`GET /api/capabilities/${SMS_LINE_ID}`]: smsLine, 'POST /api/connectors/credentials': smsLine });
    const { client } = renderAt(`/connect?capability=${SMS_LINE_ID}`);
    await user.click(await screen.findByRole('button', { name: /İYS bağlantısı \(isteğe bağlı\)/ }));
    const code=screen.getByLabelText('İYS kullanıcı kodu');
    await user.clear(code);
    await user.type(code, '8508001234');
    await user.type(screen.getByLabelText('İYS parolası'), 'private-iys-password');
    await user.type(screen.getByLabelText('İYS marka kodu'), 'brand-42');
    expect(screen.getByLabelText('İYS parolası')).toHaveAttribute('type', 'text');
    expect(screen.getByLabelText('İYS parolası')).toHaveClass('secret-masked');
    await user.click(screen.getByRole('button', { name: 'İYS bağlantısını kaydet' }));
    expect(await screen.findByText('İYS bağlantısı kaydedildi.')).toBeInTheDocument();
    expect(calls.filter((c)=>c.method==='POST').map((c)=>c.body)).toEqual([{capability_id:SMS_LINE_ID,credential:{kind:'netgsm_iys',usercode:'8508001234',password:'private-iys-password',brand_code:'brand-42'}}]);
    expect(document.body.innerHTML).not.toContain('private-iys-password');
    await waitFor(()=>expect(JSON.stringify(client.getMutationCache().getAll().map((m)=>m.state.variables))).not.toContain('private-iys-password'));
  });

it('offers TikTok and LinkedIn kinds as sign-ins at their providers', async () => {
  const user = userEvent.setup();
  const assign = vi.spyOn(browser, 'assign').mockImplementation(() => {});
  const calls = mockFetch({ 'GET /api/auth/me': me, 'POST /api/connectors/oauth/start': started });
  renderAt('/connect');
  await screen.findByRole('region', { name: tr.connect.picker });
  const linkedin = within(providerSection(tr.connect.providers.linkedin));
  expect(linkedin.getByRole('button', { name: tr.capabilities.kinds.linkedin_page })).toBeInTheDocument();
  await user.click(linkedin.getByRole('button', { name: tr.capabilities.kinds.linkedin_member }));
  // No credentials are asked for, and no pasted token is offered.
  expect(screen.queryByLabelText(tr.connect.credentials.password)).not.toBeInTheDocument();
  expect(screen.queryByRole('button', { name: new RegExp(tr.connect.advanced) })).not.toBeInTheDocument();
  await user.click(screen.getByRole('button', { name: i18n.t('connect.oauth.submit', { provider: 'LinkedIn' }) }));
  await waitFor(() => expect(assign).toHaveBeenCalledWith(started.authorize_url));
  expect(calls.find((c) => c.method === 'POST')?.body).toEqual({ kind_key: 'linkedin_member' });

  await user.click(within(providerSection(tr.connect.providers.tiktok)).getByRole('button', { name: tr.capabilities.kinds.tiktok }));
  expect(screen.getByRole('button', { name: i18n.t('connect.oauth.submit', { provider: 'TikTok' }) })).toBeInTheDocument();
});

it('offers a Google Ads account as a sign-in at Google', async () => {
  const user = userEvent.setup();
  const assign = vi.spyOn(browser, 'assign').mockImplementation(() => {});
  const calls = mockFetch({ 'GET /api/auth/me': me, 'POST /api/connectors/oauth/start': started });
  renderAt('/connect');
  await screen.findByRole('region', { name: tr.connect.picker });
  await user.click(
    within(providerSection(tr.connect.providers.google)).getByRole('button', { name: tr.capabilities.kinds.google_ads }),
  );
  // Google's accounts come from its sign-in: no credentials are asked for.
  expect(screen.queryByLabelText(tr.connect.credentials.password)).not.toBeInTheDocument();
  await user.click(screen.getByRole('button', { name: i18n.t('connect.oauth.submit', { provider: 'Google' }) }));
  await waitFor(() => expect(assign).toHaveBeenCalledWith(started.authorize_url));
  expect(calls.find((c) => c.method === 'POST')?.body).toEqual({ kind_key: 'google_ads' });
});

it('says a LinkedIn page needs the provider product before it can connect', async () => {
  const user = userEvent.setup();
  const assign = vi.spyOn(browser, 'assign').mockImplementation(() => {});
  mockFetch({
    'GET /api/auth/me': me,
    'POST /api/connectors/oauth/start': withStatus(409, {
      code: 'CONFLICT',
      message: 'provider product not enabled',
      details: { reason: 'provider_product_not_enabled', provider: 'linkedin' },
    }),
  });
  renderAt('/connect?kind=linkedin_page');
  await user.click(await screen.findByRole('button', { name: i18n.t('connect.oauth.submit', { provider: 'LinkedIn' }) }));
  expect(await screen.findByText(i18n.t('providerSetup.notOpen', { provider: 'LinkedIn' }))).toBeInTheDocument();
  expect(assign).not.toHaveBeenCalled();
});

it('provider_missing_app_is_not_connection_success', async()=>{
  const user=userEvent.setup();
  const assign=vi.spyOn(browser,'assign').mockImplementation(()=>{});
  mockFetch({'GET /api/auth/me':me,'POST /api/connectors/oauth/start':withStatus(409,{code:'CONFLICT',message:'platform app missing',details:{reason:'provider_app_not_configured'}})});
  renderAt('/connect?kind=x');
  await user.click(await screen.findByRole('button',{name:i18n.t('connect.oauth.submit',{provider:'X'})}));
  expect(await screen.findByText('Sağlayıcı uygulaması yapılandırılmadı')).toBeInTheDocument();
  expect(assign).not.toHaveBeenCalled();
  expect(screen.queryByText(tr.connect.result.verified)).not.toBeInTheDocument();
});

it('says the TikTok messaging app is not set up on this server when it is missing', async () => {
  const user = userEvent.setup();
  const assign = vi.spyOn(browser, 'assign').mockImplementation(() => {});
  mockFetch({
    'GET /api/auth/me': me,
    'POST /api/connectors/oauth/start': withStatus(409, {
      code: 'CONFLICT',
      message: 'provider app not configured',
      details: { reason: 'provider_app_not_configured', provider: 'tiktok', app: 'tiktok_dm' },
    }),
  });
  renderAt('/connect?kind=tiktok_dm');
  await user.click(await screen.findByRole('button', { name: i18n.t('connect.oauth.submit', { provider: 'TikTok' }) }));
  expect(await screen.findByText(tr.providerSetup.missingTiktokDm)).toBeInTheDocument();
  expect(screen.queryByText(tr.providerSetup.missing)).not.toBeInTheDocument();
  expect(assign).not.toHaveBeenCalled();
});

it('offers TikTok messages under TikTok, connected by signing in', async () => {
  const user = userEvent.setup();
  const assign = vi.spyOn(browser, 'assign').mockImplementation(() => {});
  const calls = mockFetch({
    'GET /api/auth/me': me,
    'POST /api/connectors/oauth/start': {
      authorize_url: 'https://www.tiktok.com/v2/auth/authorize/?client_key=dm-app',
      pending_id: 'pending-dm',
      expires_at: '2026-10-23T10:30:00Z',
    },
  });
  renderAt('/connect');
  await screen.findByRole('region', { name: tr.connect.picker });
  await user.click(within(providerSection(tr.connect.providers.tiktok)).getByRole('button', { name: tr.capabilities.kinds.tiktok_dm }));
  await user.click(await screen.findByRole('button', { name: i18n.t('connect.oauth.submit', { provider: 'TikTok' }) }));
  await waitFor(() => expect(assign).toHaveBeenCalledWith('https://www.tiktok.com/v2/auth/authorize/?client_key=dm-app'));
  expect(calls.find((c) => c.path === '/api/connectors/oauth/start')?.body).toMatchObject({ kind_key: 'tiktok_dm' });
});

it('reconnect_is_visible_and_says_alone_what_to_do',async()=>{
  mockFetch({'GET /api/auth/me':me,[`GET /api/capabilities/${PAGE_ID}`]:{...lostPage,capability:{...lostPage.capability,connector_public:{reconnect_required:true,access:{expires_at:'2026-10-24T12:00:00Z'}}}},
    'GET /api/connectors/hooks':{meta:{url:'https://public.jeeta.test/jeeta/hooks/meta',verify_token_hint:'operator'},netgsm:[]}});
  renderAt(`/connect?capability=${PAGE_ID}`);
  expect(await screen.findByText('Yeniden bağlantı gerekli')).toBeInTheDocument();
  // Asked to reconnect: no expiry beside it, and never the raw instant.
  expect(screen.queryByText(/2026-10-24T12:00:00Z/)).not.toBeInTheDocument();
  expect(document.querySelector('[data-renewal]')).toBeNull();
});

it('keeps provider-app setup folded away under the technical tab until opened',async()=>{
  mockFetch({'GET /api/auth/me':me,'GET /api/connectors/hooks':{meta:{url:'https://public.jeeta.test/jeeta/hooks/meta',verify_token_hint:'operator'},netgsm:[]}});
  renderAt('/capabilities');
  fireEvent.mouseDown(await screen.findByRole('tab',{name:tr.capabilities.workbench.technicalTab}));
  fireEvent.click(await screen.findByRole('tab',{name:tr.capabilities.workbench.technicalTab}));
  fireEvent.click(await screen.findByRole('button',{name:new RegExp(tr.providerSetup.title)}));
  expect(await screen.findByDisplayValue('https://public.jeeta.test/jeeta/oauth/callback/meta')).toBeInTheDocument();
  // The webhook addresses are listed once, above it, not again here.
  expect(screen.getAllByDisplayValue('https://public.jeeta.test/jeeta/hooks/meta')).toHaveLength(1);
});

it('shows access metadata on the freshly connected result as well as on revisit',async()=>{
  const user=userEvent.setup();
  const fresh={...smsLine,capability:{...smsLine.capability,connector_public:{reconnect_required:true,access:{expires_at:'2026-10-24T12:00:00Z'}}}};
  mockFetch({'GET /api/auth/me':me,'POST /api/connectors/credentials':fresh,[`GET /api/capabilities/${SMS_LINE_ID}`]:fresh});
  renderAt('/connect?kind=sms_line');
  await user.type(await screen.findByLabelText(tr.connect.credentials.name),'SMS');
  await user.type(screen.getByLabelText(tr.connect.credentials.usercode),'8508001234');
  await user.type(screen.getByLabelText(tr.connect.credentials.password),'synthetic');
  await user.type(screen.getByLabelText(tr.connect.credentials.msgheader),'ALFA');
  await user.click(screen.getByRole('button',{name:tr.connect.credentials.submit}));
  expect(await screen.findByText('Yeniden bağlantı gerekli')).toBeInTheDocument();
  expect(screen.queryByText(/2026-10-24T12:00:00Z/)).not.toBeInTheDocument();
});

describe('what an access expiry means', () => {
  const at = '2026-11-20T07:24:46.127254514Z';
  const connected = (kind_key: string, extra: Record<string, unknown> = {}) => ({
    ...lostPage,
    capability: { ...lostPage.capability, kind_key, status: 'verified', connector_public: { reconnect_required: false, access: { expires_at: at }, ...extra } },
  });
  const shown = new Intl.DateTimeFormat('tr-TR', { dateStyle: 'medium', timeStyle: 'short' }).format(new Date(at));

  it.each([
    ['tiktok', {}, 'Bu bağlantı kendini yeniler; sizin bir şey yapmanız gerekmez. TikTok yılda bir kez yeniden bağlanmanızı ister.'],
    ['x', {}, 'Bu bağlantı kendini yeniler; sizin bir şey yapmanız gerekmez.'],
    ['facebook_page', {}, `Erişim ${shown} tarihinde sona erer. Jeeta bundan önce yenilemeyi dener; yenileyemezse yeniden bağlamanızı ister.`],
    ['whatsapp_cloud', { asset: { onboarding: 'whatsapp_business_app' } }, `Bu bağlantı ${shown} tarihinde sona erer; o zaman yeniden bağlamanız gerekir.`],
  ])('%s', async (kind, extra, sentence) => {
    mockFetch({ 'GET /api/auth/me': me, [`GET /api/capabilities/${PAGE_ID}`]: connected(kind, extra), 'GET /api/connectors/hooks': { meta: null, netgsm: [] } });
    renderAt(`/connect?capability=${PAGE_ID}`);
    expect(await screen.findByText(sentence)).toBeInTheDocument();
    expect(screen.queryByText(/2026-11-20T07:24/)).not.toBeInTheDocument();
  });

  it('offers a working connection’s sign-in again as a choice, not a task', async () => {
    mockFetch({ 'GET /api/auth/me': me, [`GET /api/capabilities/${PAGE_ID}`]: connected('tiktok'), 'GET /api/connectors/hooks': { meta: null, netgsm: [] } });
    renderAt(`/connect?capability=${PAGE_ID}`);
    expect(await screen.findByText(tr.connect.oauth.reconnectOptionalBody)).toBeInTheDocument();
    expect(screen.getByRole('button', { name: tr.connect.oauth.reconnectOptionalSubmit })).toBeInTheDocument();
    expect(screen.queryByText(tr.connect.oauth.reconnectBody)).not.toBeInTheDocument();
  });
});

it('keeps the browser and password managers from filling any provider credential', async () => {
  mockFetch({ 'GET /api/auth/me': me });
  for (const [kind, heading] of [
    ['sms_line', tr.connect.credentials.usercode],
    ['netgsm_pbx', tr.connect.credentials.username],
    ['mailbox', tr.connect.mail.address],
  ] as const) {
    const { unmount } = renderAt(`/connect?kind=${kind}`);
    await screen.findByLabelText(heading);
    const fields = [...document.querySelectorAll<HTMLInputElement>('[role=form] input')];
    const secrets = fields.filter((input) => input.classList.contains('secret-masked'));
    expect(secrets.length).toBeGreaterThan(0);
    for (const input of fields) {
      // A saved panel password must never land in a provider's password, nor the e-mail in its user.
      expect(input).toHaveAttribute('type', 'text');
      expect(input).toHaveAttribute('autocomplete', secrets.includes(input) ? 'new-password' : 'off');
      expect(input).not.toHaveAttribute('name');
      expect(input).toHaveAttribute('data-form-type', 'other');
      for (const ignore of ['data-1p-ignore', 'data-lpignore', 'data-bwignore']) {
        expect(input).toHaveAttribute(ignore, 'true');
      }
    }
    unmount();
  }
});

it('secret_inputs_are_not_type_password', async () => {
  const user = userEvent.setup();
  mockFetch({ 'GET /api/auth/me': me, [`GET /api/capabilities/${SMS_LINE_ID}`]: smsLine });
  /** A secret field of a credentials form, inside its named `form` region, and no sign-in shape. */
  const expectNoSignInShape = (secret: HTMLElement, formName: string) => {
    expect(secret).toHaveAttribute('type', 'text');
    expect(secret).toHaveClass('secret-masked');
    expect(screen.getByRole('form', { name: formName })).toContainElement(secret);
    expect(document.querySelector('input[type=password]')).toBeNull();
    // Not a <form> either: a form with a user field before a password one reads as a sign-in.
    expect(document.querySelector('form')).toBeNull();
  };
  for (const [path, label, formName] of [
    ['/connect?kind=sms_line', tr.connect.credentials.password, tr.connect.credentials.title],
    ['/connect?kind=netgsm_pbx', tr.connect.credentials.password, tr.connect.credentials.title],
    ['/connect?kind=mailbox', tr.connect.mail.password, tr.connect.mail.title],
  ] as const) {
    const { unmount } = renderAt(path);
    expectNoSignInShape(await screen.findByLabelText(label), formName);
    unmount();
  }
  const meta = renderAt('/connect?kind=facebook_page');
  await user.click(await screen.findByRole('button', { name: new RegExp(tr.connect.advanced) }));
  expectNoSignInShape(screen.getByLabelText(tr.connect.token.accessToken), tr.connect.token.title);
  meta.unmount();
  renderAt(`/connect?capability=${SMS_LINE_ID}`);
  await user.click(await screen.findByRole('button', { name: /İYS bağlantısı \(isteğe bağlı\)/ }));
  expectNoSignInShape(screen.getByLabelText(tr.connect.iys.password), tr.connect.iys.title);
});

it('secret_input_is_readonly_until_focus', async () => {
  const user = userEvent.setup();
  mockFetch({ 'GET /api/auth/me': me });
  renderAt('/connect?kind=sms_line');
  const password = await screen.findByLabelText(tr.connect.credentials.password);
  // Nothing can fill it on load: it takes input only once the owner is in it.
  expect(password).toHaveAttribute('readonly');
  await user.click(screen.getByLabelText(tr.connect.credentials.usercode));
  await user.tab();
  expect(password).toHaveFocus();
  expect(password).not.toHaveAttribute('readonly');
  await user.keyboard('gizli-parola-5');
  expect(password).toHaveValue('gizli-parola-5');
  await user.tab();
  expect(password).toHaveAttribute('readonly');
  expect(password).toHaveValue('gizli-parola-5');
});

it('secret_toggle_shows_and_hides_the_value', async () => {
  const user = userEvent.setup();
  mockFetch({ 'GET /api/auth/me': me });
  renderAt('/connect?kind=sms_line');
  const password = await screen.findByLabelText(tr.connect.credentials.password);
  const toggle = screen.getByRole('button', {
    name: i18n.t('connect.secret.show', { field: tr.connect.credentials.password }),
  });
  expect(toggle).toHaveAttribute('aria-pressed', 'false');
  await user.click(toggle);
  expect(toggle).toHaveAttribute('aria-pressed', 'true');
  expect(password).not.toHaveClass('secret-masked');
  expect(password).toHaveAttribute('type', 'text');
  await user.click(toggle);
  expect(toggle).toHaveAttribute('aria-pressed', 'false');
  expect(password).toHaveClass('secret-masked');
});

it('enter_submits_netgsm_form', async () => {
  const user = userEvent.setup();
  const calls = mockFetch({
    'GET /api/auth/me': me,
    'POST /api/connectors/credentials': delayed(50, smsLine),
    [`GET /api/capabilities/${SMS_LINE_ID}`]: smsLine,
  });
  renderAt('/connect?kind=sms_line');
  await user.type(await screen.findByLabelText(tr.connect.credentials.name), 'Kampanya hattı');
  // An incomplete form is not sent by Enter, as its button is disabled.
  await user.type(screen.getByLabelText(tr.connect.credentials.usercode), '8508001234{Enter}');
  expect(calls.filter((c) => c.method === 'POST')).toHaveLength(0);
  await user.type(screen.getByLabelText(tr.connect.credentials.password), 'gizli-parola-6');
  // A second Enter while the first submission is in flight sends nothing more.
  await user.type(screen.getByLabelText(tr.connect.credentials.msgheader), 'ALFA{Enter}{Enter}');
  expect(await screen.findByRole('heading', { level: 2, name: 'Kampanya hattı' })).toBeInTheDocument();
  const posts = calls.filter((c) => c.method === 'POST');
  expect(posts).toHaveLength(1);
  expect(posts[0].body).toEqual({
    kind_key: 'sms_line',
    name: 'Kampanya hattı',
    credential: { kind: 'netgsm_sms', usercode: '8508001234', password: 'gizli-parola-6', msgheader: 'ALFA' },
  });
});

it('asks which WhatsApp number it is before signing in, and signs a business app number in its own way', async () => {
  const user = userEvent.setup();
  const assign = vi.spyOn(browser, 'assign').mockImplementation(() => {});
  const calls = mockFetch({ 'GET /api/auth/me': me, 'POST /api/connectors/oauth/start': started });
  renderAt('/connect?kind=whatsapp_cloud');
  const submit = await screen.findByRole('button', { name: i18n.t('connect.oauth.submit', { provider: 'Meta' }) });
  // Nothing is chosen for the owner.
  expect(screen.getByRole('radiogroup', { name: tr.connect.whatsapp.choice })).toBeInTheDocument();
  expect(submit).toBeDisabled();
  await user.click(screen.getByRole('radio', { name: tr.connect.whatsapp.businessApp }));
  await user.click(submit);
  await waitFor(() => expect(assign).toHaveBeenCalledWith(started.authorize_url));
  const start = calls.find((c) => c.method === 'POST');
  expect(start?.body).toEqual({ kind_key: 'whatsapp_cloud', flow: 'whatsapp_business_app' });
});

it('signs a new Cloud API number in as before', async () => {
  const user = userEvent.setup();
  const assign = vi.spyOn(browser, 'assign').mockImplementation(() => {});
  const calls = mockFetch({ 'GET /api/auth/me': me, 'POST /api/connectors/oauth/start': started });
  renderAt('/connect?kind=whatsapp_cloud');
  await user.click(await screen.findByRole('radio', { name: tr.connect.whatsapp.cloudApi }));
  await user.click(screen.getByRole('button', { name: i18n.t('connect.oauth.submit', { provider: 'Meta' }) }));
  await waitFor(() => expect(assign).toHaveBeenCalledWith(started.authorize_url));
  expect(calls.find((c) => c.method === 'POST')?.body).toEqual({ kind_key: 'whatsapp_cloud' });
});

it('says the WhatsApp Business app sign-in waits for the platform configuration', async () => {
  const user = userEvent.setup();
  mockFetch({
    'GET /api/auth/me': me,
    'POST /api/connectors/oauth/start': withStatus(409, {
      code: 'CONFLICT',
      message: 'provider product not enabled',
      details: { reason: 'provider_product_not_enabled', provider: 'meta' },
    }),
  });
  renderAt('/connect?kind=whatsapp_cloud');
  await user.click(await screen.findByRole('radio', { name: tr.connect.whatsapp.businessApp }));
  await user.click(screen.getByRole('button', { name: i18n.t('connect.oauth.submit', { provider: 'Meta' }) }));
  expect(await screen.findByText(tr.connect.whatsapp.notEnabled)).toBeInTheDocument();
});
