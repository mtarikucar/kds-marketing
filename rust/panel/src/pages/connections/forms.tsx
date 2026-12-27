import { isApiError } from '@/api/client';
import { useId, useRef, useState, type KeyboardEvent, type ReactNode } from 'react';
import { useMutation, useQueryClient } from '@tanstack/react-query';
import { Check, CheckCircle2, Eye, EyeOff, Hash, LogIn } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { Link } from 'react-router-dom';
import { reconnectConnector, setCredentials, startOAuth } from '@/api/connectors';
import type { Capability, CapabilityOut, CredentialInput, OAuthFlow, Provider } from '@/api/types';
import { ConnectorRenewal } from '@/components/ConnectorRenewal';
import { ErrorCallout } from '@/components/ErrorCallout';
import {
  Button,
  Callout,
  Card,
  CardContent,
  CardDescription,
  CardHeader,
  CardTitle,
  Disclosure,
  Field,
  IconButton,
  Input,
  Label,
  RadioGroup,
  RadioGroupItem,
} from '@/components/ui';
import { browser, providerUrl } from '@/lib/browser';
import {
  PROVIDER_NAMES,
  connectsByOAuth,
  isErrorKind,
  isMcpKind,
  netgsmCredentialKind,
  providerOf,
  tokenNeedsExternalId,
} from '@/lib/connectors';
import { phoneLabel } from '@/lib/phone';
import { rememberStart } from '@/lib/oauthFlow';
import { MAIL_HOSTS, hostOfAddress, hostOfServers, type MailSignIn } from '@/lib/mailHosts';
import { invalidateCapabilities } from '@/pages/capabilities/queries';
import { useSignIns } from './signIns';

// The forms every connection is entered and edited with, wherever it is: the connect page, the
// connections page and the canvas all render these (owner 2026-12-15: one to one, everywhere).

/** Where Verimor shows the PBX's API key. */
const VERIMOR_KEY_PAGE = 'https://oim.verimor.com.tr/switch/domain/edit';

/** Whether `capability` holds credentials already: its form edits them instead of asking anew. */
function isEditing(capability: Capability | null): capability is Capability {
  return capability !== null && capability.has_sealed_config;
}

/** The non-secret facts sealed with the credential (`connector_public.access`), as strings. */
function accessOf(capability: Capability | null): Record<string, string | undefined> {
  const access = capability?.connector_public.access;
  if (!access || typeof access !== 'object') return {};
  return Object.fromEntries(Object.entries(access as Record<string, unknown>)
    .filter(([, v]) => typeof v === 'string' || typeof v === 'number')
    .map(([k, v]) => [k, String(v)]));
}

/**
 * The answer to a save: new credentials of a working connection that failed their probe changed
 * nothing, which reads as such (with the provider's reason); anything else as any error does.
 */
function SaveError({ error }: { error: unknown }) {
  const { t } = useTranslation();
  if (isApiError(error) && error.details.probe_failed === true) {
    const kind = error.details.error_kind;
    const reason = typeof error.details.reason === 'string' ? error.details.reason : null;
    return <Callout tone="warning">
      <p>{t('connect.edit.refused', { reason: t(`capabilities.connector.errorKinds.${isErrorKind(kind) ? kind : 'unknown'}`) })}</p>
      {reason && <p className="mt-1 break-words text-caption" data-probe-reason="">{reason}</p>}
    </Callout>;
  }
  return <ErrorCallout error={error} />;
}

/**
 * One text field of a form, labelled. These are a provider's credentials, never the panel's
 * sign-in: neither the browser nor a password manager may fill them, or a saved panel e-mail and
 * password would quietly become the provider's. So a secret is not a password field but a text
 * field masked by CSS (`.secret-masked`), with a button to show it, and it is read-only until
 * it has focus, so nothing fills it while the owner is not in it.
 */
export function TextField({
  label,
  hint,
  value,
  onChange,
  secret = false,
  placeholder,
  type = 'text',
}: {
  label: string;
  hint?: string;
  value: string;
  onChange: (next: string) => void;
  secret?: boolean;
  placeholder?: string;
  type?: 'text' | 'url';
}) {
  const { t } = useTranslation();
  const [shown, setShown] = useState(false);
  const [locked, setLocked] = useState(secret);
  return (
    <Field label={label} hint={hint}>
      {(ids) => {
        const input = (
          <Input
            id={ids.id}
            aria-describedby={ids.describedBy}
            type={type}
            placeholder={placeholder}
            className={secret && !shown ? 'secret-masked' : undefined}
            readOnly={secret && locked}
            onFocus={secret ? () => setLocked(false) : undefined}
            onBlur={secret ? () => setLocked(true) : undefined}
            autoComplete={secret ? 'new-password' : 'off'}
            autoCapitalize="off"
            autoCorrect="off"
            data-1p-ignore="true"
            data-lpignore="true"
            data-bwignore="true"
            data-form-type="other"
            spellCheck={false}
            value={value}
            onChange={(e) => onChange(e.target.value)}
          />
        );
        if (!secret) return input;
        return (
          <div className="flex items-center gap-2">
            {input}
            <IconButton
              variant="outline"
              aria-label={t('connect.secret.show', { field: label })}
              aria-pressed={shown}
              onClick={() => setShown((s) => !s)}
            >
              {shown ? <EyeOff className="h-4 w-4" /> : <Eye className="h-4 w-4" />}
            </IconButton>
          </div>
        );
      }}
    </Field>
  );
}

/**
 * A credentials form that is not a `<form>`: a form holding a password-like field after a user
 * field is what password managers fill as a sign-in. It submits as a form would, by its button
 * or by Enter in one of its text fields.
 */
export function CredentialForm({
  label,
  onSubmit,
  className,
  children,
}: {
  label: string;
  onSubmit: () => void;
  className?: string;
  children: ReactNode;
}) {
  const onKeyDown = (e: KeyboardEvent<HTMLDivElement>) => {
    if (e.key !== 'Enter' || e.defaultPrevented || e.nativeEvent.isComposing) return;
    if (!(e.target instanceof HTMLInputElement)) return;
    e.preventDefault();
    onSubmit();
  };
  return (
    <div role="form" aria-label={label} className={className} onKeyDown={onKeyDown}>
      {children}
    </div>
  );
}

/** Which WhatsApp number a new `whatsapp_cloud` connection is: one already in the WhatsApp Business app, or a new Cloud API one. */
type WhatsAppNumber = 'business_app' | 'cloud_api';

/**
 * The explicit choice of a new WhatsApp connection: a number the business already uses in the
 * WhatsApp Business app on its phone (Meta's coexistence sign-in, the app keeps working), or a new
 * Cloud API number. Nothing is chosen for the owner.
 */
function WhatsAppNumberChoice({
  value,
  onChange,
}: {
  value: WhatsAppNumber | null;
  onChange: (next: WhatsAppNumber) => void;
}) {
  const { t } = useTranslation();
  const id = useId();
  const options: { value: WhatsAppNumber; label: string; hint: string }[] = [
    { value: 'business_app', label: t('connect.whatsapp.businessApp'), hint: t('connect.whatsapp.businessAppHint') },
    { value: 'cloud_api', label: t('connect.whatsapp.cloudApi'), hint: t('connect.whatsapp.cloudApiHint') },
  ];
  return (
    <fieldset className="flex flex-col gap-2">
      <legend className="text-sm font-medium text-foreground">{t('connect.whatsapp.choice')}</legend>
      <RadioGroup
        value={value ?? ''}
        onValueChange={(next) => onChange(next as WhatsAppNumber)}
        aria-label={t('connect.whatsapp.choice')}
        className="flex flex-col gap-3"
      >
        {options.map((option) => (
          <div key={option.value} className="flex items-start gap-2">
            <RadioGroupItem
              value={option.value}
              id={`${id}-${option.value}`}
              aria-describedby={`${id}-${option.value}-hint`}
              className="mt-0.5"
            />
            <div className="flex flex-col gap-0.5">
              <Label htmlFor={`${id}-${option.value}`} className="font-normal">
                {option.label}
              </Label>
              <p id={`${id}-${option.value}-hint`} className="text-caption text-muted-foreground">
                {option.hint}
              </p>
            </div>
          </div>
        ))}
      </RadioGroup>
    </fieldset>
  );
}

/**
 * Sends the browser to a provider's sign-in page: a new flow for `kind`, or a reconnection of
 * `capability` when it names its account. Nothing is asked for here; the provider asks. A new
 * WhatsApp connection asks first which number it is ([`WhatsAppNumberChoice`]). A sign-in the
 * platform does not have open yet is said, not offered. `lacking`: a working connection whose
 * grant misses what it is there for, so that signing in again is a task.
 */
export function OAuthPanel({ kind, capability, lacking = false }: { kind: string; capability: Capability | null; lacking?: boolean }) {
  const { t } = useTranslation();
  const provider = providerOf(kind) as Provider;
  // An existing capability signs in through a flow bound to it: a renewal reads as a
  // reconnection; a declared one's first connection as a sign-in, whose first chosen account
  // becomes it.
  const bound = capability !== null;
  const reconnecting = bound && capability.status !== 'declared';
  // A working connection renews itself: signing in again is a choice, not a task.
  const optional = reconnecting && capability.status === 'verified' && !lacking;
  const closed = !useSignIns()(kind) && !bound;
  const choosesNumber = kind === 'whatsapp_cloud' && !bound;
  const [number, setNumber] = useState<WhatsAppNumber | null>(null);
  const flow: OAuthFlow | undefined = choosesNumber && number === 'business_app' ? 'whatsapp_business_app' : undefined;
  const [redirecting, setRedirecting] = useState(false);
  const start = useMutation({
    mutationFn: async () => {
      const out = bound ? await reconnectConnector(capability.id) : await startOAuth(kind, flow);
      const url = providerUrl(out.authorize_url);
      if (!url) throw new Error('the provider address is not an https address');
      rememberStart(out, bound ? capability.id : null);
      return url;
    },
    onSuccess: (url) => {
      setRedirecting(true);
      browser.assign(url);
    },
  });
  return (
    <Card>
      <CardHeader>
        <CardTitle>{t('connect.oauth.title')}</CardTitle>
        <CardDescription>{optional ? t('connect.oauth.reconnectOptionalBody') : reconnecting ? t('connect.oauth.reconnectBody') : t('connect.oauth.body')}</CardDescription>
      </CardHeader>
      <CardContent className="flex flex-col gap-3">
        {capability !== null && capability.external_id === null && (
          <Callout tone="info">{t('connect.oauth.firstBindsNote')}</Callout>
        )}
        {closed && <Callout tone="warning">{t('providerSetup.notOpen', { provider: PROVIDER_NAMES[provider] })}</Callout>}
        {choosesNumber && <WhatsAppNumberChoice value={number} onChange={setNumber} />}
        {isApiError(start.error) && start.error.code === 'CONFLICT' && start.error.details.reason === 'provider_app_not_configured' ? (
          <Callout tone="warning">
            {t(start.error.details.app === 'tiktok_dm' ? 'providerSetup.missingTiktokDm' : 'providerSetup.missing')}
          </Callout>
        ) : isApiError(start.error) && start.error.code === 'CONFLICT' && start.error.details.reason === 'provider_product_not_enabled' ? (
          <Callout tone="warning">
            {flow ? t('connect.whatsapp.notEnabled') : t('providerSetup.notOpen', { provider: PROVIDER_NAMES[provider] })}
          </Callout>
        ) : (
          <ErrorCallout error={start.error} />
        )}
        {redirecting ? (
          <p className="text-sm text-muted-foreground">{t('capabilities.connector.redirecting')}</p>
        ) : !closed && (
          <div>
            <Button
              onClick={() => start.mutate()}
              loading={start.isPending}
              disabled={choosesNumber && number === null}
            >
              <LogIn className="h-4 w-4" aria-hidden="true" />
              {optional
                ? t('connect.oauth.reconnectOptionalSubmit')
                : reconnecting
                ? t('connect.oauth.reconnectSubmit')
                : t('connect.oauth.submit', { provider: PROVIDER_NAMES[provider] })}
            </Button>
          </div>
        )}
      </CardContent>
    </Card>
  );
}

const SHARING_STATES = ['due', 'requesting', 'requested', 'refused', 'unknown', 'expired'] as const;
type SharingState = (typeof SHARING_STATES)[number];

function isSharingState(value: unknown): value is SharingState {
  return typeof value === 'string' && (SHARING_STATES as readonly string[]).includes(value);
}

/**
 * Where the one-time sharing of a WhatsApp Business app's contacts and history stands
 * (`connector_public.business_app`), with Meta's reason when it refused.
 */
function BusinessAppSharing({ sharing }: { sharing: unknown }) {
  const { t } = useTranslation();
  if (!sharing || typeof sharing !== 'object') return null;
  const record = sharing as Record<string, unknown>;
  const until = typeof record.sync_until === 'string' ? record.sync_until : null;
  return (
    <div className="flex flex-col gap-1 text-sm" data-business-app="">
      <p className="font-medium text-foreground">{t('providerSetup.businessApp.title')}</p>
      <ul className="flex flex-col gap-1">
        {(['contacts', 'history'] as const).map((key) => {
          const entry = record[key] as { state?: unknown; reason?: unknown } | undefined;
          const state: SharingState = isSharingState(entry?.state) ? entry.state : 'due';
          const reason = typeof entry?.reason === 'string' ? entry.reason : null;
          return (
            <li key={key}>
              {t(`providerSetup.businessApp.${key}`)}: {t(`providerSetup.businessApp.states.${state}`)}
              {reason && (
                <span className="block break-words text-caption text-muted-foreground" data-probe-reason="">
                  {reason}
                </span>
              )}
            </li>
          );
        })}
      </ul>
      {until && (
        <p className="text-caption text-muted-foreground">
          {t('providerSetup.businessApp.until', { at: until })}
        </p>
      )}
    </div>
  );
}

/** Public access metadata is useful both immediately after a probe and on a later visit. */
export function ConnectorAccess({ capability }: { capability: Capability }) {
  const { t } = useTranslation();
  const access = capability.connector_public.access as { expires_at?: unknown } | undefined;
  const asset = capability.connector_public.asset as { onboarding?: unknown; login?: unknown } | undefined;
  const reconnect = capability.connector_public.reconnect_required === true;
  return <>
    {reconnect && <Callout tone="warning">{t('providerSetup.reconnect')}</Callout>}
    {/* Once it asks to be reconnected, that is all a person needs to know of its access. */}
    {!reconnect && typeof access?.expires_at === 'string' &&
      <ConnectorRenewal kind={capability.kind_key} expiresAt={access.expires_at} onboarding={asset?.onboarding} login={asset?.login} />}
    {capability.kind_key === 'whatsapp_cloud' && <BusinessAppSharing sharing={capability.connector_public.business_app} />}
  </>;
}

/** The probe's outcome as the capability carries it after its credentials were entered. */
/** The last probe's failure, in the panel's words with the provider's own line under it. */
export function ProbeOutcome({ capability }: { capability: Capability }) {
  const { t } = useTranslation();
  const health = capability.connector_public.health as
    | { ok?: unknown; error_kind?: unknown; reason?: unknown }
    | undefined;
  if (!health || health.ok !== false) return null;
  const reason = isErrorKind(health.error_kind)
    ? t(`capabilities.connector.errorKinds.${health.error_kind}`)
    : t('capabilities.connector.errorKinds.unknown');
  return (
    <Callout tone="warning">
      <p>{t('connect.result.failed', { reason })}</p>
      {typeof health.reason === 'string' && health.reason && (
        <p className="mt-1 break-words text-caption" data-probe-reason="">
          {t('capabilities.connector.reasonLine', { reason: health.reason })}
        </p>
      )}
    </Callout>
  );
}

/**
 * Credentials entered by hand and probed at once. Secrets live in this form's state only: the
 * mutation is dropped as soon as it answers, and the form is emptied, so no cache holds them.
 * Enter submits without passing the button's disabled state, so `mutate` itself refuses a
 * second submission while one is in flight.
 */
export function useCredentialsMutation(onDone: (out: CapabilityOut) => void) {
  const queryClient = useQueryClient();
  const inFlight = useRef(false);
  const mutation = useMutation({
    mutationFn: setCredentials,
    gcTime: 0,
    onSuccess: async (out) => {
      onDone(out);
      mutation.reset();
      await invalidateCapabilities(queryClient);
    },
    onSettled: () => {
      inFlight.current = false;
    },
  });
  const mutate = (input: Parameters<typeof setCredentials>[0], onError?: (error: unknown) => void) => {
    if (inFlight.current) return;
    inFlight.current = true;
    mutation.mutate(input, { onError });
  };
  return { ...mutation, mutate };
}

/** The target of the credentials: the existing capability, or a new one of `kind` named `name`. */
function target(kind: string, capability: Capability | null, name: string) {
  return capability ? { capability_id: capability.id } : { kind_key: kind, name: name.trim() };
}

/** The NetGSM credentials form of `kind` (`sms_line` or `netgsm_pbx`). */
function NetgsmForm({
  kind,
  capability,
  name,
  onDone,
}: {
  kind: string;
  capability: Capability | null;
  name?: string;
  onDone: (out: CapabilityOut) => void;
}) {
  const { t } = useTranslation();
  const shape = netgsmCredentialKind(kind);
  const editing = isEditing(capability);
  const held = accessOf(capability);
  const empty = {
    name: name ?? '', usercode: held.usercode ?? '', password: '', msgheader: held.msgheader ?? '',
    username: held.username ?? '', trunk: held.trunk ?? '', pbxnum: held.pbxnum ?? '',
  };
  const [form, setForm] = useState(empty);
  const save = useCredentialsMutation((out) => {
    setForm({ ...form, password: '' });
    onDone(out);
  });
  const set = (key: keyof typeof form) => (value: string) => setForm((f) => ({ ...f, [key]: value }));
  const credential: CredentialInput =
    shape === 'netgsm_sms'
      ? { kind: 'netgsm_sms', usercode: form.usercode.trim(), password: form.password, msgheader: form.msgheader.trim() }
      : {
          kind: 'netgsm_pbx',
          username: form.username.trim(),
          password: form.password,
          trunk: form.trunk.trim() || undefined,
          pbxnum: form.pbxnum.trim() || undefined,
        };
  const complete =
    (capability !== null || form.name.trim() !== '') &&
    (editing || form.password !== '') &&
    (!editing || JSON.stringify(form) !== JSON.stringify(empty)) &&
    (shape === 'netgsm_sms'
      ? form.usercode.trim() !== '' && form.msgheader.trim() !== ''
      : form.username.trim() !== '' && (form.trunk.trim() !== '' || form.pbxnum.trim() !== ''));
  const onSubmit = () => {
    if (complete) save.mutate({ ...target(kind, capability, form.name), credential });
  };
  return (
    <Card>
      {!editing && <CardHeader>
        <CardTitle>{t('connect.credentials.title')}</CardTitle>
        <CardDescription>{t('connect.credentials.body')}</CardDescription>
      </CardHeader>}
      <CardContent className={editing ? 'pt-4 sm:pt-6' : undefined}>
        <CredentialForm label={t('connect.credentials.title')} className="flex flex-col gap-4" onSubmit={onSubmit}>
          <SaveError error={save.error} />
          {capability === null && name === undefined && (
            <TextField
              label={t('connect.credentials.name')}
              hint={t('connect.credentials.nameHint')}
              value={form.name}
              onChange={set('name')}
            />
          )}
          {shape === 'netgsm_sms' ? (
            <>
              <TextField label={t('connect.credentials.usercode')} value={form.usercode} onChange={set('usercode')} />
              <TextField label={t('connect.credentials.password')} value={form.password} onChange={set('password')} secret placeholder={editing ? t('connect.edit.keep') : undefined} />
              <TextField
                label={t('connect.credentials.msgheader')}
                hint={t('connect.credentials.msgheaderHint')}
                value={form.msgheader}
                onChange={set('msgheader')}
              />
            </>
          ) : (
            <>
              <TextField label={t('connect.credentials.username')} value={form.username} onChange={set('username')} />
              <TextField label={t('connect.credentials.password')} value={form.password} onChange={set('password')} secret placeholder={editing ? t('connect.edit.keep') : undefined} />
              <TextField label={t('connect.credentials.trunk')} hint={t('connect.credentials.trunkHint')} value={form.trunk} onChange={set('trunk')} />
              <TextField label={t('connect.credentials.pbxnum')} value={form.pbxnum} onChange={set('pbxnum')} />
            </>
          )}
          <div>
            <Button type="button" loading={save.isPending} disabled={!complete} onClick={onSubmit}>
              {t(editing ? 'connect.edit.submit' : 'connect.credentials.submit')}
            </Button>
          </div>
        </CredentialForm>
        {shape === 'netgsm_sms' && <div className="mt-4">
          {capability ? <IysForm capability={capability} /> : <p className="text-sm text-muted-foreground">{t('connect.iys.first')}</p>}
        </div>}
      </CardContent>
    </Card>
  );
}

/** A separate optional form: attaching IYS never resubmits or replaces SMS credentials. */
export function IysForm({ capability }: { capability: Capability }) {
  const { t } = useTranslation();
  const empty = { usercode: capability.external_id ?? '', password: '', brand_code: '' };
  const [form, setForm] = useState(empty);
  const [saved, setSaved] = useState(false);
  const save = useCredentialsMutation(() => { setForm(empty); setSaved(true); });
  const complete = form.usercode.trim() !== '' && form.password !== '' && form.brand_code.trim() !== '';
  const submit = () => {
    if (complete) save.mutate({ capability_id: capability.id, credential: {
      kind: 'netgsm_iys', usercode: form.usercode.trim(), password: form.password, brand_code: form.brand_code.trim(),
    } });
  };
  return <Disclosure title={t('connect.iys.title')}>
    {saved ? <Callout tone="success">{t('connect.iys.saved')}</Callout> :
      <CredentialForm label={t('connect.iys.title')} className="flex flex-col gap-4" onSubmit={submit}>
        <p className="text-sm text-muted-foreground">{t('connect.iys.body')}</p>
        <ErrorCallout error={save.error} />
        <TextField label={t('connect.iys.usercode')} value={form.usercode} onChange={(usercode) => setForm((f) => ({ ...f, usercode }))} />
        <TextField label={t('connect.iys.password')} value={form.password} secret onChange={(password) => setForm((f) => ({ ...f, password }))} />
        <TextField label={t('connect.iys.brandCode')} value={form.brand_code} onChange={(brand_code) => setForm((f) => ({ ...f, brand_code }))} />
        <Button type="button" loading={save.isPending} disabled={!complete} onClick={submit}>{t('connect.iys.submit')}</Button>
      </CredentialForm>}
  </Disclosure>;
}

/** Which sign-in a saved mailbox was connected with, if any (`access.sign_in`). */
const SIGN_IN_FLOWS: Record<string, MailSignIn> = { google: 'google_mail', microsoft: 'microsoft_mail' };

/**
 * Connects a mailbox by signing in with Google or Microsoft: a new mailbox, or (`capability`, one
 * connected that way) the same mailbox signed in again. The provider asks; nothing is typed here.
 */
function MailSignInButton({ flow, capability }: { flow: MailSignIn; capability: Capability | null }) {
  const { t } = useTranslation();
  const closed = !useSignIns()('mailbox', flow) && !capability;
  const [redirecting, setRedirecting] = useState(false);
  const start = useMutation({
    mutationFn: async () => {
      const out = capability ? await reconnectConnector(capability.id) : await startOAuth('mailbox', flow);
      const url = providerUrl(out.authorize_url);
      if (!url) throw new Error('the provider address is not an https address');
      rememberStart(out, capability ? capability.id : null);
      return url;
    },
    onSuccess: (url) => {
      setRedirecting(true);
      browser.assign(url);
    },
  });
  const notSetUp = isApiError(start.error) && start.error.code === 'CONFLICT' && start.error.details.reason === 'provider_app_not_configured';
  return <div className="flex flex-col gap-2">
    {notSetUp || closed ? <Callout tone="warning">{t('connect.mail.signInNotSetUp')}</Callout> : <ErrorCallout error={start.error} />}
    {!closed && <div><Button type="button" variant={capability ? 'outline' : 'primary'} onClick={() => start.mutate()} loading={start.isPending || redirecting}>
      <LogIn className="h-4 w-4" aria-hidden="true" />
      {t(capability ? 'connect.mail.signInAgain' : flow === 'google_mail' ? 'connect.mail.signInGoogle' : 'connect.mail.signInMicrosoft')}
    </Button></div>}
  </div>;
}

/** SMTP/IMAP credentials use the same mutation and secret-clearing lifecycle. */
function MailboxForm({ capability, onDone }: { capability: Capability | null; onDone: (out: CapabilityOut) => void }) {
  const { t } = useTranslation();
  const editing = isEditing(capability);
  const held = accessOf(capability);
  const heldTls: 'implicit' | 'start_tls' = held.smtp_port === '587' ? 'start_tls' : 'implicit';
  const heldHost = editing ? hostOfServers(held.smtp_host, held.imap_host) : null;
  const empty = { name: '', address: held.from_address ?? '', password: '', smtp_host: held.smtp_host ?? '', imap_host: held.imap_host ?? '', username: '' };
  const [form, setForm] = useState(empty);
  const [tls, setTls] = useState<'implicit' | 'start_tls'>(heldTls);
  // The host: chosen, guessed from the address, or none ("Diğer": every server field shown).
  const [chosen, setChosen] = useState<string | null>(editing ? (heldHost?.key ?? 'other') : null);
  const guessed = hostOfAddress(form.address);
  const hostKey = chosen ?? guessed?.key ?? null;
  const host = MAIL_HOSTS.find((h) => h.key === hostKey) ?? null;
  const other = hostKey === 'other';
  const set = (key: keyof typeof form) => (value: string) => setForm((f) => ({ ...f, [key]: value }));
  const choose = (key: string) => {
    setChosen(key);
    const next = MAIL_HOSTS.find((h) => h.key === key);
    if (next) { setTls('implicit'); setForm((f) => ({ ...f, smtp_host: next.smtp_host, imap_host: next.imap_host })); }
  };
  const smtp = (host && !other ? (form.smtp_host.trim() || host.smtp_host) : form.smtp_host).trim();
  const imap = (host && !other ? (form.imap_host.trim() || host.imap_host) : form.imap_host).trim();
  const save = useCredentialsMutation((out) => { setForm((f) => ({ ...f, password: '', username: '' })); onDone(out); });
  const changed = !editing || tls !== heldTls || JSON.stringify(form) !== JSON.stringify(empty);
  const complete = changed && (capability !== null || form.name.trim() !== '') && form.address.includes('@')
    && (editing || form.password !== '') && smtp !== '' && imap !== '' && (host !== null || other);
  const submit = () => {
    if (!complete) return;
    const address = form.address.trim();
    save.mutate({ ...target('mailbox', capability, form.name), credential: {
      kind: 'mailbox', smtp_host: smtp, smtp_port: tls === 'implicit' ? 465 : 587,
      imap_host: imap, imap_port: tls === 'implicit' ? 993 : 143,
      // Editing with no new password, the login stays the sealed one too.
      username: editing && form.password === '' && form.username.trim() === '' ? '' : (form.username.trim() || address),
      password: form.password, from_address: address, tls,
    } });
  };
  const chip = (key: string, label: string) => <button key={key} type="button" aria-pressed={hostKey === key} onClick={() => choose(key)}
    className={`rounded-full border px-3 py-1 text-sm transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring ${hostKey === key ? 'border-foreground bg-foreground text-background' : 'border-border hover:bg-surface-muted'}`}>{label}</button>;
  const servers = <div className="flex flex-col gap-4">
    <TextField label={t('connect.mail.smtp_host')} value={other ? form.smtp_host : smtp} onChange={set('smtp_host')} />
    <TextField label={t('connect.mail.imap_host')} value={other ? form.imap_host : imap} onChange={set('imap_host')} />
    <TextField label={t('connect.mail.username')} value={form.username} placeholder={form.address || undefined} onChange={set('username')} />
    <Field label={t('connect.mail.tls')}>{(ids) => <select id={ids.id} className="rounded-md border border-border bg-surface p-2" value={tls} onChange={(e) => setTls(e.target.value as typeof tls)}>
      <option value="implicit">TLS (SMTP 465 / IMAP 993)</option><option value="start_tls">STARTTLS (SMTP 587 / IMAP 143)</option>
    </select>}</Field>
  </div>;
  // A host that signs in offers that first; a saved password mailbox keeps its password form.
  const signIn = !editing && capability === null ? (host?.signIn ?? null) : null;
  const passwordFields = <div className="flex flex-col gap-4">
    {capability === null && <TextField label={t('connect.mail.name')} value={form.name} onChange={set('name')} />}
    <TextField label={t('connect.mail.address')} value={form.address} onChange={set('address')} />
    <TextField label={t(host?.appPassword ? 'connect.mail.appPassword' : 'connect.mail.password')} value={form.password} secret
      placeholder={editing ? t('connect.edit.keep') : undefined} onChange={set('password')} />
    {other ? servers : host && <Disclosure title={t('connect.mail.servers', { host: host.label })}>{servers}</Disclosure>}
    <Button type="button" loading={save.isPending} disabled={!complete} onClick={submit}>{t(editing ? 'connect.edit.submit' : 'connect.credentials.submit')}</Button>
  </div>;
  return <Card>{!editing && <CardHeader><CardTitle>{t('connect.mail.title')}</CardTitle></CardHeader>}
    <CardContent className={editing ? 'pt-4 sm:pt-6' : undefined}><CredentialForm label={t('connect.mail.title')} className="flex flex-col gap-4" onSubmit={submit}>
      <SaveError error={save.error} />
      <div role="group" aria-label={t('connect.mail.host')} className="flex flex-wrap gap-2">
        {MAIL_HOSTS.map((h) => chip(h.key, h.label))}
        {chip('other', t('connect.mail.other'))}
      </div>
      {signIn && <MailSignInButton flow={signIn} capability={null} />}
      {/* Picked by its chip, the host's sign-in stands alone; guessed from a typed address, the
          fields being typed in stay open. */}
      {signIn && chosen === host?.key ? (host?.signInOnly ? null : <Disclosure title={t('connect.mail.withPassword')}>{passwordFields}</Disclosure>) : passwordFields}
    </CredentialForm></CardContent></Card>;
}

/**
 * A tool or shop reached over MCP: its https address and bearer token. Editing, the address is
 * shown as held and the token may stay blank (the sealed one is kept).
 */
function McpForm({ kind, capability, onDone }: { kind: string; capability: Capability | null; onDone: (out: CapabilityOut) => void }) {
  const { t } = useTranslation();
  const editing = isEditing(capability);
  const heldEndpoint = typeof capability?.connector_public.endpoint === 'string' ? capability.connector_public.endpoint : '';
  const empty = { name: '', endpoint: heldEndpoint, token: '' };
  const [form, setForm] = useState(empty);
  const save = useCredentialsMutation((out) => { setForm({ ...form, token: '' }); onDone(out); });
  const set = (key: keyof typeof form) => (value: string) => setForm((f) => ({ ...f, [key]: value }));
  const complete = (capability !== null || form.name.trim() !== '') && form.endpoint.trim() !== ''
    && (editing || form.token !== '') && (!editing || JSON.stringify(form) !== JSON.stringify(empty));
  const submit = () => {
    if (complete) save.mutate({ ...target(kind, capability, form.name), credential: { kind: 'mcp_bearer', endpoint: form.endpoint.trim(), token: form.token } });
  };
  return <Card><CardContent className="pt-4 sm:pt-6">
    <CredentialForm label={t('connect.mcp.title')} className="flex flex-col gap-4" onSubmit={submit}>
      <SaveError error={save.error} />
      {capability === null && <TextField label={t('connect.credentials.name')} value={form.name} onChange={set('name')} />}
      <TextField label={t('connect.mcp.endpoint')} type="url" placeholder="https://…/mcp" value={form.endpoint} onChange={set('endpoint')} />
      <TextField label={t('connect.mcp.token')} secret value={form.token} onChange={set('token')} placeholder={editing ? t('connect.edit.keep') : undefined} />
      <div><Button type="button" loading={save.isPending} disabled={!complete} onClick={submit}>{t(editing ? 'connect.edit.submit' : 'connect.credentials.submit')}</Button></div>
    </CredentialForm>
  </CardContent></Card>;
}

/**
 * A Telegram bot: the token BotFather gave. Jeeta sets the bot's webhook itself; editing, the
 * token may stay blank (the sealed one is kept).
 */
function TelegramForm({ capability, onDone }: { capability: Capability | null; onDone: (out: CapabilityOut) => void }) {
  const { t } = useTranslation();
  const editing = isEditing(capability);
  const empty = { name: '', token: '' };
  const [form, setForm] = useState(empty);
  const save = useCredentialsMutation((out) => { setForm(empty); onDone(out); });
  const set = (key: keyof typeof form) => (value: string) => setForm((f) => ({ ...f, [key]: value }));
  const complete = (capability !== null || form.name.trim() !== '') && form.token.trim() !== '';
  const submit = () => {
    if (complete) save.mutate({ ...target('telegram', capability, form.name), credential: { kind: 'telegram_bot', bot_token: form.token.trim() } });
  };
  return <Card><CardContent className="pt-4 sm:pt-6">
    <CredentialForm label={t('connect.telegram.title')} className="flex flex-col gap-4" onSubmit={submit}>
      <SaveError error={save.error} />
      {capability === null && <TextField label={t('connect.credentials.name')} value={form.name} onChange={set('name')} />}
      <TextField label={t('connect.telegram.token')} secret value={form.token} onChange={set('token')} placeholder={editing ? t('connect.edit.keep') : '123456789:AA…'} />
      <div className="flex flex-wrap items-center gap-3">
        <Button type="button" loading={save.isPending} disabled={!complete} onClick={submit}>{t(editing ? 'connect.edit.submit' : 'connect.credentials.submit')}</Button>
        <a className="text-sm text-primary underline-offset-4 hover:underline" href="https://t.me/BotFather" target="_blank" rel="noreferrer">{t('connect.telegram.botfather')}</a>
      </div>
    </CredentialForm>
  </CardContent></Card>;
}

/** The numbers a refused save lists when the account has several and none was named. */
function numbersOffered(error: unknown): string[] {
  if (!isApiError(error) || error.details.reason !== 'number_needed' || !Array.isArray(error.details.numbers)) return [];
  return error.details.numbers.filter((n): n is string => typeof n === 'string');
}

const NETSIPP_KEY_PAGE = 'https://portal.netsipp.com';
/** What the API user must be allowed at Netsipp, as its page names it. */
const NETSIPP_PERMISSIONS = ['crm', 'lines', 'records'] as const;

/**
 * A cloud PBX taken by its API key (Verimor; Netsipp with the account's service number too), and
 * the number to call with. Jeeta reads the account's numbers with the key, so the number (at
 * Netsipp the outside line, by name) is chosen, never typed, and only when there are several.
 * Editing, the line keeps its number: another number is another line.
 */
function PbxKeyForm({ kind, capability, name, onDone }: { kind: 'verimor_pbx' | 'netsipp_pbx'; capability: Capability | null; name?: string; onDone: (out: CapabilityOut) => void }) {
  const { t } = useTranslation();
  const id = useId();
  const editing = isEditing(capability);
  const held = accessOf(capability);
  const netsipp = kind === 'netsipp_pbx';
  const [form, setForm] = useState({ name: name ?? '', key: '', service: held.service ?? '' });
  const [number, setNumber] = useState('');
  const [numbers, setNumbers] = useState<string[]>([]);
  const save = useCredentialsMutation((out) => { setForm({ ...form, key: '' }); setNumbers([]); onDone(out); });
  const service = form.service.replace(/\s/g, '');
  const retyped = netsipp && editing && service !== '' && service !== held.service;
  const complete = (capability !== null || form.name.trim() !== '') && (form.key.trim() !== '' || retyped) && (!netsipp || service !== '') && (numbers.length === 0 || number !== '');
  const submit = () => {
    if (!complete) return;
    const key = form.key.trim();
    save.mutate(
      {
        ...target(kind, capability, form.name),
        credential: netsipp ? { kind: 'netsipp_pbx', service, key, ...(number ? { trunk: number } : {}) } : { kind: 'verimor_pbx', key, ...(number ? { number } : {}) },
      },
      (error) => { const offered = numbersOffered(error); if (offered.length) { setNumbers(offered); setNumber(''); } },
    );
  };
  const type = (field: 'key' | 'service') => (value: string) => { setForm((f) => ({ ...f, [field]: value })); setNumbers([]); setNumber(''); };
  const noNumber = isApiError(save.error) && save.error.details.reason === 'no_number';
  const line = netsipp ? held.trunk : held.number;
  const pick = t(netsipp ? 'connect.netsipp.pick' : 'connect.verimor.pick');
  return <Card>
    {name !== undefined && <CardHeader><CardTitle>{t('connect.verimor.title')}</CardTitle></CardHeader>}
    <CardContent className={name === undefined ? 'pt-4 sm:pt-6' : undefined}>
    <CredentialForm label={t('connect.verimor.title')} className="flex flex-col gap-4" onSubmit={submit}>
      {noNumber ? <Callout tone="warning">{t(netsipp ? 'connect.netsipp.noNumber' : 'connect.verimor.noNumber')}</Callout> : numbersOffered(save.error).length === 0 && <SaveError error={save.error} />}
      {capability === null && name === undefined && <TextField label={t('connect.credentials.name')} value={form.name} onChange={(value) => setForm((f) => ({ ...f, name: value }))} />}
      {editing && line && <p className="flex items-center gap-2 text-body"><Hash aria-hidden="true" className="h-4 w-4 text-muted-foreground" />{phoneLabel(line)}</p>}
      {netsipp && <TextField label={t('connect.netsipp.service')} value={form.service} onChange={type('service')} placeholder="850…" />}
      <TextField
        label={t('connect.verimor.key')}
        secret
        value={form.key}
        onChange={type('key')}
        placeholder={editing ? t('connect.edit.keep') : netsipp ? undefined : 'K12345678-…'}
      />
      {netsipp && !editing && (
        <div className="flex flex-col gap-2">
        <p className="text-sm font-medium">{t('connect.netsipp.permissions')}</p>
        <ul aria-label={t('connect.netsipp.permissions')} className="flex flex-wrap gap-2">
          {NETSIPP_PERMISSIONS.map((p) => (
            <li key={p} className="flex items-center gap-1.5 rounded-full border border-border px-3 py-1 text-sm"><Check aria-hidden="true" className="h-3.5 w-3.5 text-success" />{t(`connect.netsipp.permission.${p}`)}</li>
          ))}
        </ul>
        </div>
      )}
      {numbers.length > 0 && (
        <fieldset className="flex flex-col gap-3">
          <legend className="mb-3 text-sm font-medium">{pick}</legend>
          <RadioGroup value={number} onValueChange={setNumber} aria-label={pick} className="grid gap-2 sm:grid-cols-2">
            {numbers.map((n) => (
              <Label key={n} htmlFor={`${id}-${n}`} className="flex cursor-pointer items-center gap-3 rounded-xl border border-border bg-surface px-4 py-3 text-body font-medium has-[[data-state=checked]]:border-brand-accent has-[[data-state=checked]]:bg-brand-accent-subtle">
                <RadioGroupItem id={`${id}-${n}`} value={n} />
                {phoneLabel(n)}
              </Label>
            ))}
          </RadioGroup>
        </fieldset>
      )}
      <div className="flex flex-wrap items-center gap-3">
        <Button type="button" loading={save.isPending} disabled={!complete} onClick={submit}>{t(editing ? 'connect.edit.submit' : numbers.length ? (netsipp ? 'connect.netsipp.useLine' : 'connect.verimor.useNumber') : 'connect.verimor.submit')}</Button>
        <a className="text-sm text-primary underline-offset-4 hover:underline" href={netsipp ? NETSIPP_KEY_PAGE : VERIMOR_KEY_PAGE} target="_blank" rel="noreferrer">{t(netsipp ? 'connect.netsipp.where' : 'connect.verimor.where')}</a>
      </div>
    </CredentialForm>
    </CardContent>
  </Card>;
}

/** A Meta access token pasted by hand: an advanced way in, kept out of sight until asked for. */
function TokenForm({
  kind,
  capability,
  onDone,
}: {
  kind: string;
  capability: Capability | null;
  onDone: (out: CapabilityOut) => void;
}) {
  const { t } = useTranslation();
  const needsAccount = tokenNeedsExternalId(kind) && !capability?.external_id;
  const empty = { name: '', token: '', externalId: '' };
  const [form, setForm] = useState(empty);
  const save = useCredentialsMutation((out) => {
    setForm(empty);
    onDone(out);
  });
  const set = (key: keyof typeof form) => (value: string) => setForm((f) => ({ ...f, [key]: value }));
  const complete =
    (capability !== null || form.name.trim() !== '') &&
    form.token.trim() !== '' &&
    (!needsAccount || form.externalId.trim() !== '');
  const onSubmit = () => {
    if (!complete) return;
    const externalId = form.externalId.trim();
    save.mutate({
      ...target(kind, capability, form.name),
      ...(externalId ? { external_id: externalId } : {}),
      credential: { kind: 'meta_token', access_token: form.token.trim() },
    });
  };
  return (
    <CredentialForm label={t('connect.token.title')} className="flex flex-col gap-4" onSubmit={onSubmit}>
      <p className="text-sm text-muted-foreground">{t('connect.token.body')}</p>
      <SaveError error={save.error} />
      {capability === null && (
        <TextField
          label={t('connect.credentials.name')}
          hint={t('connect.credentials.nameHint')}
          value={form.name}
          onChange={set('name')}
        />
      )}
      <TextField label={t('connect.token.accessToken')} value={form.token} onChange={set('token')} secret />
      {!capability?.external_id && (
        <TextField
          label={needsAccount ? t('connect.token.externalId') : t('connect.token.externalIdOptional')}
          hint={t('connect.token.externalIdHint')}
          value={form.externalId}
          onChange={set('externalId')}
        />
      )}
      <div>
        <Button type="button" variant="outline" loading={save.isPending} disabled={!complete} onClick={onSubmit}>
          {t('connect.token.submit')}
        </Button>
      </div>
    </CredentialForm>
  );
}

/** How `kind` connects: by signing in (Meta, X, TikTok, LinkedIn; Meta also by a pasted token), or by credentials (NetGSM, Netsipp, Verimor, a mailbox, MCP, a Telegram bot). */
export function ConnectKind({
  kind,
  capability,
  name,
  lacking,
  onDone,
}: {
  kind: string;
  capability: Capability | null;
  /** The new connection's name, when the caller already knows a good one: it is not asked then. */
  name?: string;
  /** Its grant misses what the connection is there for ([`OAuthPanel`]). */
  lacking?: boolean;
  onDone: (out: CapabilityOut) => void;
}) {
  const { t } = useTranslation();
  if (kind === 'mailbox') {
    const signedIn = SIGN_IN_FLOWS[accessOf(capability).sign_in ?? ''];
    if (signedIn && capability) return <Card><CardContent className="pt-4 sm:pt-6"><MailSignInButton flow={signedIn} capability={capability} /></CardContent></Card>;
    return <MailboxForm capability={capability} onDone={onDone} />;
  }
  if (isMcpKind(kind)) return <McpForm kind={kind} capability={capability} onDone={onDone} />;
  if (kind === 'telegram') return <TelegramForm capability={capability} onDone={onDone} />;
  if (kind === 'verimor_pbx' || kind === 'netsipp_pbx') return <PbxKeyForm kind={kind} capability={capability} name={name} onDone={onDone} />;
  if (netgsmCredentialKind(kind)) return <NetgsmForm kind={kind} capability={capability} name={name} onDone={onDone} />;
  if (!connectsByOAuth(kind)) return <Callout tone="info">{t('connect.unsupported')}</Callout>;
  return (
    <div className="flex flex-col gap-4">
      <OAuthPanel kind={kind} capability={capability} lacking={lacking} />
      {providerOf(kind) === 'meta' && (
        <Disclosure title={t('connect.advanced')}>
          <TokenForm kind={kind} capability={capability} onDone={onDone} />
        </Disclosure>
      )}
    </div>
  );
}

