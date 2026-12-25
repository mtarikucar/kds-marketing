import { useState } from 'react';
import { useMutation, useQueries, useQuery, useQueryClient } from '@tanstack/react-query';
import { useTranslation } from 'react-i18next';
import { UserPlus } from 'lucide-react';
import { createPerson, getPerson, recordConsent, searchPeople } from '@/api/inbox';
import type { ContactChannel, InboxPerson } from '@/api/types';
import { useSession } from '@/auth/useSession';
import { ErrorCallout } from '@/components/ErrorCallout';
import { Button, Checkbox, cn, Input, Tag } from '@/components/ui';

const PEOPLE_KEY = 'people-picker';
const NEW = { name: '', phone: '', email: '', consent: false };

/** A person written by hand, matched by the server to a known one when the phone or email is known. */
export function NewPerson({ asksConsent, bare = false, phone: known = '', onAdded }: { asksConsent: boolean; /** The number already typed elsewhere. */ phone?: string; /** Without a frame of its own, for a dialog. */ bare?: boolean; onAdded: (p: InboxPerson) => void }) {
  const { t } = useTranslation();
  const client = useQueryClient();
  const [form, setForm] = useState({ ...NEW, phone: known });
  const phone = form.phone.trim();
  const email = form.email.trim();
  const ready = !!form.name.trim() && (!!phone || !!email);
  const add = useMutation({
    mutationFn: async () => {
      const { person } = await createPerson({
        display_name: form.name.trim(),
        identities: [...(phone ? [{ channel: 'phone', value: phone }] : []), ...(email ? [{ channel: 'email', value: email }] : [])],
        source: 'import',
      });
      if (asksConsent && form.consent) {
        const channels: ContactChannel[] = [...(phone ? ['sms', 'phone'] as const : []), ...(email ? ['email'] as const : [])];
        const at = new Date().toISOString();
        for (const channel of channels) await recordConsent(person.id, { channel, kind: 'explicit', source: 'customer', at });
      }
      return person;
    },
    onSuccess: async (person) => {
      setForm(NEW);
      onAdded(person);
      await client.invalidateQueries({ queryKey: [PEOPLE_KEY] });
    },
  });
  const field = (name: 'name' | 'phone' | 'email', type: string) => (
    <Input type={type} aria-label={t(`peoplePicker.new.${name}`)} placeholder={t(`peoplePicker.new.${name}`)} value={form[name]} autoComplete="off" onChange={(e) => setForm({ ...form, [name]: e.target.value })} />
  );
  // Not a form of its own: the picker stands inside its page's form.
  return (
    <div role="group" aria-label={t('peoplePicker.new.title')} className={cn('flex flex-col gap-2', !bare && 'rounded-md border border-border p-3')}>
      {field('name', 'text')}
      <div className="grid gap-2 sm:grid-cols-2">{field('phone', 'tel')}{field('email', 'email')}</div>
      {asksConsent && (
        <label className="flex items-center gap-2 text-sm">
          <Checkbox checked={form.consent} onCheckedChange={(v) => setForm({ ...form, consent: v === true })} />
          {t('peoplePicker.new.consent')}
        </label>
      )}
      <ErrorCallout error={add.error} />
      <Button type="button" size="sm" className="self-start" loading={add.isPending} disabled={!ready} onClick={() => add.mutate()}>{t('peoplePicker.new.save')}</Button>
    </div>
  );
}

/**
 * People picked by hand: searched among the known ones, or written on the spot (owner 2026-12-22:
 * every module works without another, so no conversation or prospect has to bring them first).
 */
export function PeoplePicker({ ids, onChange, asksConsent = false }: { ids: string[]; onChange: (ids: string[]) => void; asksConsent?: boolean }) {
  const { t } = useTranslation();
  const workspaceId = useSession().data?.current_workspace;
  const [q, setQ] = useState('');
  const [adding, setAdding] = useState(false);
  const [names, setNames] = useState<Record<string, string>>({});
  const found = useQuery({ queryKey: [PEOPLE_KEY, workspaceId, q], queryFn: () => searchPeople(q.trim(), 20) });
  const people = (found.data ?? []).filter((p) => !p.erased_at && !p.merged_into);
  // The names of those picked earlier, which no search here showed.
  const unnamed = ids.filter((id) => !(id in names) && !people.some((p) => p.id === id));
  const read = useQueries({ queries: unnamed.map((id) => ({ queryKey: [PEOPLE_KEY, workspaceId, 'person', id], queryFn: () => getPerson(id), staleTime: 60_000 })) });
  const nameOf = (id: string) => names[id] ?? people.find((p) => p.id === id)?.display_name ?? read.find((r) => r.data?.person.id === id)?.data?.person.display_name ?? '…';
  const pick = (p: InboxPerson) => {
    setNames((now) => ({ ...now, [p.id]: p.display_name }));
    if (!ids.includes(p.id)) onChange([...ids, p.id]);
  };
  const drop = (id: string) => onChange(ids.filter((x) => x !== id));
  return (
    <div className="flex flex-col gap-3">
      <div className="flex gap-2">
        <Input aria-label={t('peoplePicker.search')} placeholder={t('peoplePicker.search')} value={q} onChange={(e) => setQ(e.target.value)} />
        <Button type="button" variant="outline" aria-expanded={adding} onClick={() => setAdding(!adding)}><UserPlus aria-hidden="true" className="h-4 w-4" />{t('peoplePicker.new.title')}</Button>
      </div>
      {adding && <NewPerson asksConsent={asksConsent} onAdded={(p) => { pick(p); setAdding(false); }} />}
      {ids.length > 0 && <div className="flex flex-wrap gap-1">{ids.map((id) => <Tag key={id} size="sm" label={nameOf(id)} onRemove={() => drop(id)} />)}</div>}
      {people.length > 0 && (
        <ul className="max-h-56 overflow-y-auto rounded-md border border-border" aria-label={t('peoplePicker.list')}>
          {people.map((p) => (
            <li key={p.id}>
              <label className="flex cursor-pointer items-center gap-3 px-3 py-2 text-sm hover:bg-surface-muted">
                <Checkbox checked={ids.includes(p.id)} onCheckedChange={(on) => (on === true ? pick(p) : drop(p.id))} />
                <span className="min-w-0 flex-1 truncate">{p.display_name}</span>
                <span className="truncate text-muted-foreground">{p.company}</span>
              </label>
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}
