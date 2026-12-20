import { useRef, useState } from 'react';
import { useQuery } from '@tanstack/react-query';
import { useTranslation } from 'react-i18next';
import * as api from '@/api/inbox';
import type { ConsentInput, ContactChannel, SendChannel, SendIntent } from '@/api/types';
import { useSession } from '@/auth/useSession';
import { can } from '@/lib/roles';
import { ErrorCallout } from '@/components/ErrorCallout';
import { QueryState } from '@/components/QueryState';
import { Badge, Button, Callout, Input, Textarea } from '@/components/ui';
import { InboxTime, selectClass, useInboxKey, useInboxMutation } from './InboxShared';

const channels: ContactChannel[] = ['email', 'sms', 'phone', 'whats_app', 'messenger', 'instagram_dm', 'tiktok_dm', 'telegram', 'webchat'];
export function ChannelField({ value, onChange, sending = false }: { value: ContactChannel; onChange: (value: ContactChannel) => void; sending?: boolean }) {
  const { t } = useTranslation();
  return <label className="flex min-w-0 flex-col gap-2 text-sm">{t('inbox.compliance.channel')}<select className={selectClass} value={value} onChange={e => onChange(e.target.value as ContactChannel)}>
    {channels.filter(c => !sending || (c !== 'phone' && c !== 'webchat')).map(c => <option key={c} value={c}>{t(`inbox.compliance.channels.${c}`)}</option>)}
  </select></label>;
}
export function IntentField({ value, onChange }: { value: SendIntent; onChange: (value: SendIntent) => void }) {
  const { t } = useTranslation();
  return <label className="flex min-w-0 flex-col gap-2 text-sm">{t('inbox.compliance.intent')}<select className={selectClass} value={value} onChange={e => onChange(e.target.value as SendIntent)}>
    {(['reply', 'commercial'] as const).map(v => <option key={v} value={v}>{t(`inbox.compliance.intents.${v}`)}</option>)}
  </select></label>;
}
export function DeliveryState({ state, notification = false }: { state: string; notification?: boolean }) {
  const { t } = useTranslation();
  return <Callout tone={state === 'unknown' || state === 'refused' || state === 'failed' ? 'warning' : state === 'sent' ? 'success' : 'info'}>{t(notification ? 'inbox.offers.notification' : 'inbox.offers.delivery')}: {t(`inbox.offers.deliveryState.${state}`, { defaultValue: state })}</Callout>;
}

export function InboxCompliance({ personId }: { personId: string }) {
  const { t } = useTranslation();
  const session = useSession();
  const manage = can(session.data, 'inbox.manage');
  const key = useInboxKey();
  const data = useQuery({ queryKey: [...key, 'consents', personId], queryFn: () => api.listConsents(personId) });
  const [channel, setChannel] = useState<ContactChannel>('email');
  const [kind, setKind] = useState<ConsentInput['kind']>('explicit');
  const [source, setSource] = useState<ConsentInput['source']>('customer');
  const [at, setAt] = useState('');
  const save = useInboxMutation(() => api.recordConsent(personId, { channel, kind, source, at: new Date(at).toISOString() }));
  const add = useInboxMutation(() => api.addSuppression(personId, channel));
  const remove = useInboxMutation((row: { channel: ContactChannel; reason: Parameters<typeof api.removeSuppression>[2] }) => api.removeSuppression(personId, row.channel, row.reason));
  const valid = !!at && Number.isFinite(new Date(at).getTime()) && new Date(at).getTime() <= Date.now();
  return <section className="flex min-w-0 flex-col gap-6">
    <QueryState query={data}>{data.data && <>
      <section className="space-y-3" aria-label={t('inbox.compliance.consents')}>
      <h3 className="text-sm font-medium">{t('inbox.compliance.consents')}</h3>
      {data.data.consents.length === 0 && <p className="text-sm text-muted-foreground">{t('inbox.compliance.noConsents')}</p>}
      <ul className="divide-y divide-border text-sm">{data.data.consents.map(row => <li key={row.id} className="flex flex-col gap-2 py-3 first:pt-0">
        <div className="flex flex-wrap items-center justify-between gap-2"><strong className="font-medium">{t(`inbox.compliance.channels.${row.channel}`)}</strong><Badge size="sm" tone={row.kind === 'withdrawn' ? 'warning' : 'neutral'}>{t(`inbox.compliance.kinds.${row.kind}`)}</Badge></div>
        <p className="text-caption text-muted-foreground">{t(`inbox.compliance.sources.${row.source}`)}</p>
        <div className="flex flex-wrap justify-between gap-2"><InboxTime at={row.at} /><span className="text-caption text-muted-foreground">{t(`inbox.compliance.sync.${row.sync_state}`)}</span></div>
      </li>)}</ul>
      </section>
      <section className="space-y-3" aria-label={t('inbox.compliance.suppressions')}>
      <h3 className="text-sm font-medium">{t('inbox.compliance.suppressions')}</h3>
      {data.data.suppressions.length === 0 && <p className="text-sm text-muted-foreground">{t('inbox.compliance.noSuppressions')}</p>}
      <ul className="space-y-2 text-sm">{data.data.suppressions.map(row => <li key={`${row.channel}:${row.reason}`} className="flex flex-wrap items-center justify-between gap-3 rounded-lg border-l-2 border-warning bg-warning-subtle p-3">
        <span className="flex min-w-0 flex-col gap-1"><strong className="font-medium">{t(`inbox.compliance.channels.${row.channel}`)}</strong><span className="text-caption">{t(`inbox.compliance.reasons.${row.reason}`)}</span></span>
        {manage && <Button variant="outline" size="sm" loading={remove.isPending} onClick={() => remove.mutate(row)} aria-label={t('inbox.compliance.removeNamed', { channel: t(`inbox.compliance.channels.${row.channel}`), reason: t(`inbox.compliance.reasons.${row.reason}`) })}>{t('inbox.compliance.remove')}</Button>}
      </li>)}</ul>
      </section>
    </>}</QueryState>
    <form aria-label={t('inbox.compliance.record')} className="flex min-w-0 flex-col gap-4 border-t border-border pt-4" onSubmit={e => { e.preventDefault(); if (valid) save.mutate(); }}>
      <h3 className="font-medium">{t('inbox.compliance.record')}</h3>
      <ChannelField value={channel} onChange={setChannel} />
      <label className="flex min-w-0 flex-col gap-2 text-sm">{t('inbox.compliance.kind')}<select className={selectClass} value={kind} onChange={e => setKind(e.target.value as typeof kind)}>{(['explicit', 'implied_by_contract', 'withdrawn'] as const).map(v => <option key={v} value={v}>{t(`inbox.compliance.kinds.${v}`)}</option>)}</select></label>
      <label className="flex min-w-0 flex-col gap-2 text-sm">{t('inbox.compliance.source')}<select className={selectClass} value={source} onChange={e => setSource(e.target.value as typeof source)}>{(['form', 'agent', 'import', 'iys_sync', 'customer'] as const).map(v => <option key={v} value={v}>{t(`inbox.compliance.sources.${v}`)}</option>)}</select></label>
      <label className="flex min-w-0 flex-col gap-2 text-sm">{t('inbox.compliance.at')}<Input required type="datetime-local" value={at} onChange={e => setAt(e.target.value)} /></label>
      <ErrorCallout error={save.error} />
      {save.isSuccess && <p role="status">{t('inbox.saved')}</p>}
      <Button type="submit" disabled={!valid} loading={save.isPending}>{t('inbox.compliance.record')}</Button>
      {manage && <Button type="button" variant="outline" loading={add.isPending} onClick={() => add.mutate()}>{t('inbox.compliance.add')}</Button>}
    </form>
    <ErrorCallout error={add.error ?? remove.error} />
    <CommercialForm personId={personId} />
  </section>;
}

function CommercialForm({ personId }: { personId: string }) {
  const { t } = useTranslation();
  const [channel, setChannel] = useState<SendChannel>('email');
  const [text, setText] = useState('');
  const [delivery, setDelivery] = useState<string>();
  const attempt = useRef<{ body: string; key: string }>();
  const send = useInboxMutation(async () => {
    const input = { channel, text: text.trim(), intent: 'commercial' as const };
    const body = JSON.stringify(input);
    if (attempt.current?.body !== body) attempt.current = { body, key: crypto.randomUUID() };
    const out = await api.sendCommercial(personId, { ...input, request_key: attempt.current.key });
    setDelivery(out.state);
    setText('');
    // Retain the key until the payload changes, including an uncertain delivery.
  });
  return <form aria-label={t('inbox.compliance.send')} className="flex min-w-0 flex-col gap-4 border-t border-border pt-4" onSubmit={e => { e.preventDefault(); if (text.trim()) send.mutate(); }}>
    <h3 className="font-medium">{t('inbox.compliance.send')}</h3>
    <p className="text-sm text-muted-foreground">{t('inbox.compliance.sendHint')}</p>
    <ChannelField sending value={channel} onChange={v => setChannel(v as SendChannel)} />
    <label className="flex min-w-0 flex-col gap-2 text-sm">{t('inbox.offers.text')}<Textarea required value={text} onChange={e => setText(e.target.value)} /></label>
    <ErrorCallout error={send.error} />
    {delivery && <DeliveryState state={delivery} />}
    <Button type="submit" disabled={!text.trim()} loading={send.isPending}>{t('inbox.compliance.send')}</Button>
  </form>;
}
