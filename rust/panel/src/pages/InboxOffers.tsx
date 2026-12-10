import { useState } from 'react';
import { useTranslation } from 'react-i18next';
import * as api from '@/api/inbox';
import type { InboxAppointment, SendIntent } from '@/api/types';
import { ErrorCallout } from '@/components/ErrorCallout';
import { Badge, Button, Input } from '@/components/ui';
import { DeliveryState, IntentField } from './InboxCompliance';
import { InboxTime, useInboxMutation } from './InboxShared';

export function InboxAppointments({ journeyId, appointments, terminal }: { journeyId: string; appointments: InboxAppointment[]; terminal: boolean }) {
  const { t } = useTranslation();
  const [start, setStart] = useState('');
  const [end, setEnd] = useState('');
  const [location, setLocation] = useState('');
  const [intent, setIntent] = useState<SendIntent>('reply');
  const [notification, setNotification] = useState<string>();
  const book = useInboxMutation(async () => {
    const out = await api.bookAppointment(journeyId, { starts_at: new Date(start).toISOString(), ends_at: new Date(end).toISOString(), location: location.trim(), intent });
    setNotification(out.notification.state);
    setStart(''); setEnd(''); setLocation('');
  });
  const action = useInboxMutation(({ id, kind }: { id: string; kind: 'cancel' | 'held' }) => api.appointmentAction(id, kind));
  const valid = !terminal && !!location.trim() && new Date(end).getTime() > new Date(start).getTime();
  return <section className="flex min-w-0 flex-col gap-5">
    <p className="border-l-2 border-border-strong pl-3 text-sm leading-6 text-muted-foreground">{t('inbox.offers.internal')}</p>
    {appointments.length === 0 && <p className="rounded-lg bg-surface-muted px-3 py-4 text-sm text-muted-foreground">{t('inbox.offers.noAppointments')}</p>}
    <ul className="divide-y divide-border text-sm">{appointments.map(row => <li key={row.id} className="flex min-w-0 flex-col gap-3 py-4 first:pt-0">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <p className="min-w-0 break-words font-medium">{row.location}</p>
        <Badge size="sm" tone={row.state === 'held' ? 'success' : row.state === 'cancelled' ? 'neutral' : 'primary'}>{t(`inbox.offers.appointmentState.${row.state}`)}</Badge>
      </div>
      <dl className="grid grid-cols-[auto_minmax(0,1fr)] gap-x-3 gap-y-2 text-caption">
        <dt className="text-muted-foreground">{t('inbox.offers.start')}</dt><dd><InboxTime at={row.starts_at} /></dd>
        <dt className="text-muted-foreground">{t('inbox.offers.end')}</dt><dd><InboxTime at={row.ends_at} /></dd>
      </dl>
      {row.state === 'booked' && <div className="flex flex-wrap gap-2">
        <Button size="sm" variant="outline" loading={action.isPending} onClick={() => action.mutate({ id: row.id, kind: 'cancel' })}>{t('inbox.offers.cancel')}</Button>
        {!terminal && <Button size="sm" variant="outline" loading={action.isPending} onClick={() => action.mutate({ id: row.id, kind: 'held' })}>{t('inbox.offers.held')}</Button>}
      </div>}
    </li>)}</ul>
    <ErrorCallout error={action.error} />
    {!terminal && <form aria-label={t('inbox.offers.book')} className="flex min-w-0 flex-col gap-4 border-t border-border pt-4" onSubmit={e => { e.preventDefault(); if (valid) book.mutate(); }}>
      <h3 className="font-medium">{t('inbox.offers.book')}</h3>
      <label className="flex min-w-0 flex-col gap-2 text-sm">{t('inbox.offers.start')}<Input type="datetime-local" required value={start} onChange={e => setStart(e.target.value)} /></label>
      <label className="flex min-w-0 flex-col gap-2 text-sm">{t('inbox.offers.end')}<Input type="datetime-local" required value={end} onChange={e => setEnd(e.target.value)} /></label>
      <label className="flex min-w-0 flex-col gap-2 text-sm">{t('inbox.offers.location')}<Input required value={location} onChange={e => setLocation(e.target.value)} /></label>
      <IntentField value={intent} onChange={setIntent} />
      <ErrorCallout error={book.error} />
      {notification && <DeliveryState notification state={notification} />}
      <Button type="submit" disabled={!valid} loading={book.isPending}>{t('inbox.offers.book')}</Button>
    </form>}
  </section>;
}
