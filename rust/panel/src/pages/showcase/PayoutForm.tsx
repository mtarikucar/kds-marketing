import { KeepForm } from '@/lib/keepForm';
import { useState } from 'react';
import { useTranslation } from 'react-i18next';
import { setPayout, type Payout } from '@/api/showcase';
import { Button, Field, Input } from '@/components/ui';
import { useDeal } from './shared';

const FIELDS = [['name', 120], ['iban', 40], ['address', 400], ['contact', 120]] as const;

/** Who is paid for what this workspace sells. */
export function PayoutForm({ payout, onDone }: { payout: Payout | null; onDone?: () => void }) {
  const { t } = useTranslation();
  const [v, setV] = useState<Payout>(payout ?? { name: '', iban: '', address: '', contact: '' });
  const save = useDeal((body: Payout) => setPayout(body), () => t('showcase.payoutSaved'), onDone);
  const ready = FIELDS.every(([key]) => v[key].trim());
  return (
    <KeepForm className="space-y-4" onSubmit={(e) => { e.preventDefault(); if (ready) save.mutate(v); }}>
      {FIELDS.map(([key, max]) => (
        <Field key={key} label={t(`showcase.payout.${key}`)} hint={key === 'iban' ? t('showcase.payout.ibanHint') : undefined}>
          {({ id, describedBy }) => <Input id={id} aria-describedby={describedBy} maxLength={max} value={v[key]} onChange={(e) => setV({ ...v, [key]: e.target.value })} />}
        </Field>
      ))}
      <Button type="submit" loading={save.isPending} disabled={!ready}>{t('common.save')}</Button>
    </KeepForm>
  );
}
