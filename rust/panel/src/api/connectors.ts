import { request, seg } from './client';
import type {
  CapabilityOut,
  ConnectorHealth,
  CredentialInput,
  HooksOut,
  OAuthFlow,
  PbxPolicyInput,
  PbxPolicyOut,
  PendingAssetsOut,
  ProbeOut,
  SetCredentialsInput,
  ShopOrderOut,
  ShopOrderTemplate,
  SignInOut,
  StartOut,
} from './types';

// Connecting accounts (`/api/connectors`). Credentials and the provider's one-time code only ever
// travel in mutations, so none of them sits in the query cache. The webhook addresses
// (`connectorHooks`) are read by a query, but their URLs carry the workspace's hook tokens: the
// one panel that reads them (`WebhookPanel`) asks with `staleTime: 0, gcTime: 0`, so they are
// fetched afresh each time it shows and leave the cache as soon as it is gone.

/**
 * `PUT /api/connectors/{capability_id}/pbx-policy`: the NetGSM PBX's call mode and whether calls
 * are recorded; a field left out keeps its value.
 */
export function setPbxPolicy(capabilityId: string, input: PbxPolicyInput): Promise<PbxPolicyOut> {
  const body: Record<string, unknown> = {};
  if (input.call_mode !== undefined) body.call_mode = input.call_mode;
  if (input.recording_allowed !== undefined) body.recording_allowed = input.recording_allowed;
  if (input.recording_announced !== undefined) body.recording_announced = input.recording_announced;
  return request('PUT', `/api/connectors/${seg(capabilityId)}/pbx-policy`, { body });
}

/** `PUT /api/connectors/{capability_id}/shop-order`: a shop's order template, replaced whole. */
export function setShopOrder(capabilityId: string, template: ShopOrderTemplate): Promise<ShopOrderOut> {
  return request('PUT', `/api/connectors/${seg(capabilityId)}/shop-order`, { body: template });
}

/**
 * `POST /api/connectors/oauth/start`: an OAuth flow for a Meta kind or `x`; `flow`, when given,
 * a variant of the provider's sign-in (`whatsapp_business_app`: a `whatsapp_cloud` number the
 * business already uses in the WhatsApp Business app).
 */
export function startOAuth(kindKey: string, flow?: OAuthFlow): Promise<StartOut> {
  const body: Record<string, string> = { kind_key: kindKey };
  if (flow) body.flow = flow;
  return request('POST', '/api/connectors/oauth/start', { body });
}

/**
 * `GET /api/connectors/oauth/callback/{meta|instagram|x}?state=&code=`: completes the flow the
 * provider called back for, at the segment of the app it signed in with (the server refuses any
 * other parameter, and a flow of another app) and answers the assets it found.
 */
export function completeOAuth(provider: string, state: string, code: string): Promise<PendingAssetsOut> {
  return request('GET', `/api/connectors/oauth/callback/${seg(provider)}`, { query: { state, code } });
}

/** `POST /api/connectors/oauth/{pending_id}/confirm`: the chosen assets become capabilities. */
export function confirmAssets(pendingId: string, selected: string[], workspace?: string): Promise<CapabilityOut[]> {
  return request('POST', `/api/connectors/oauth/${seg(pendingId)}/confirm`, { body: { selected }, workspace });
}

/** The credential exactly as the server reads it: its kind and fields, an optional one only when set. */
function credentialBody(credential: CredentialInput): Record<string, string | number> {
  switch (credential.kind) {
    case 'mailbox':
      return { kind: credential.kind, smtp_host: credential.smtp_host, smtp_port: credential.smtp_port,
        imap_host: credential.imap_host, imap_port: credential.imap_port, username: credential.username,
        password: credential.password, from_address: credential.from_address, tls: credential.tls };
    case 'netgsm_iys':
      return { kind: credential.kind, usercode: credential.usercode, password: credential.password, brand_code: credential.brand_code };
    case 'netgsm_sms':
      return {
        kind: credential.kind,
        usercode: credential.usercode,
        password: credential.password,
        msgheader: credential.msgheader,
      };
    case 'netgsm_pbx': {
      const body: Record<string, string> = {
        kind: credential.kind,
        username: credential.username,
        password: credential.password,
      };
      if (credential.trunk) body.trunk = credential.trunk;
      if (credential.pbxnum) body.pbxnum = credential.pbxnum;
      return body;
    }
    case 'netsipp_pbx': {
      const body: Record<string, string> = { kind: credential.kind, service: credential.service, key: credential.key };
      if (credential.trunk) body.trunk = credential.trunk;
      return body;
    }
    case 'verimor_pbx':
      return credential.number ? { kind: credential.kind, key: credential.key, number: credential.number } : { kind: credential.kind, key: credential.key };
    case 'meta_token':
      return { kind: credential.kind, access_token: credential.access_token };
    case 'mcp_bearer':
      return { kind: credential.kind, endpoint: credential.endpoint, token: credential.token };
    case 'telegram_bot':
      return { kind: credential.kind, bot_token: credential.bot_token };
  }
}

/**
 * `POST /api/connectors/credentials`: seals and probes the credentials; answers the capability.
 * The server refuses unknown fields, so only known ones are sent.
 */
export function setCredentials(input: SetCredentialsInput): Promise<CapabilityOut> {
  const body: Record<string, unknown> =
    'capability_id' in input
      ? { capability_id: input.capability_id }
      : { kind_key: input.kind_key, name: input.name };
  if (input.external_id) body.external_id = input.external_id;
  body.credential = credentialBody(input.credential);
  return request('POST', '/api/connectors/credentials', { body });
}

/** `POST /api/connectors/{id}/probe`: the probe's outcome and the status after it. */
export function probeConnector(id: string): Promise<ProbeOut> {
  return request('POST', `/api/connectors/${seg(id)}/probe`);
}

/** `GET /api/connectors/health`: every connector capability that is not retired. */
export function connectorHealth(): Promise<ConnectorHealth[]> {
  return request('GET', '/api/connectors/health');
}

/** `POST /api/connectors/{id}/reconnect`: a flow bound to the capability, as `startOAuth` answers. */
export function reconnectConnector(id: string): Promise<StartOut> {
  return request('POST', `/api/connectors/${seg(id)}/reconnect`);
}

/**
 * `GET /api/connectors/hooks`: the webhook addresses to register at the providers. The NetGSM ones
 * carry the workspace's hook tokens; the server answers only `capabilities.manage`.
 */
export function connectorHooks(signal?: AbortSignal): Promise<HooksOut> {
  return request('GET', '/api/connectors/hooks', { signal });
}

/** `GET /api/connectors/sign-ins`: every sign-in, and whether the platform has it open. */
export function connectorSignIns(): Promise<SignInOut[]> {
  return request('GET', '/api/connectors/sign-ins');
}
