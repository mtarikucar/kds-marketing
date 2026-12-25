import { useState } from 'react';
import { useMutation, useQueryClient } from '@tanstack/react-query';
import { BellOff, BellRing, PhoneCall } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { isApiError } from '@/api/client';
import { confirmCallLine, testCallLine, type LineOut, type LineView } from '@/api/callLine';
import { Button, Callout, Field, Input, cn } from '@/components/ui';
import { errorMessage } from '@/lib/errors';
import { failureText } from './callFailure';
import { repLine } from './repLine';
import { keepLine } from './useCallLine';

const REASONS = ['no_line', 'own_phone', 'number_missing', 'just_tested'] as const;

/**
 * Rings the person's own phone through the line, then asks what only they know: whether it rang.
 * The line answering is never taken for a phone that rang.
 */
export function LineTest({ out, line, onRang }: { out: LineOut; line: LineView; onRang?: () => void }) {
  const { t } = useTranslation();
  const client = useQueryClient();
  const [typed, setTyped] = useState<string | null>(null);
  const phone = typed ?? out.me.phone ?? '';
  const test = useMutation({
    mutationFn: () => testCallLine({ capability_id: line.capability_id, phone: repLine(phone) }),
    onSuccess: (answer) => keepLine(client, answer.line),
  });
  const confirm = useMutation({
    mutationFn: confirmCallLine,
    onSuccess: (answer, rang) => {
      keepLine(client, answer);
      test.reset();
      if (rang) onRang?.();
    },
  });
  const last = out.me.tested?.line === line.capability_id ? out.me.tested : null;
  const asks = !test.isPending && !test.error && last !== null && last.rang === undefined;
  const silent = !test.isPending && !asks && last?.rang === false;
  const reason = isApiError(test.error) ? REASONS.find((r) => r === (test.error as { details?: { reason?: unknown } }).details?.reason) : undefined;
  if (asks) {
    return (
      <div className="flex flex-col items-center gap-6 rounded-2xl border border-border bg-surface px-6 py-10 text-center">
        <span aria-hidden="true" className="flex h-16 w-16 items-center justify-center rounded-full bg-brand-accent-subtle text-brand-accent"><BellRing className="h-8 w-8" /></span>
        <p className="text-h2">{t('calls.line.test.asks')}</p>
        <div className="flex flex-wrap justify-center gap-3">
          <Button size="lg" loading={confirm.isPending && confirm.variables === true} disabled={confirm.isPending} onClick={() => confirm.mutate(true)}>
            <BellRing aria-hidden="true" className="h-4 w-4" />{t('calls.line.test.rang')}
          </Button>
          <Button size="lg" variant="outline" loading={confirm.isPending && confirm.variables === false} disabled={confirm.isPending} onClick={() => confirm.mutate(false)}>
            <BellOff aria-hidden="true" className="h-4 w-4" />{t('calls.line.test.silent')}
          </Button>
        </div>
        {confirm.error && <Callout tone="warning">{errorMessage(t, confirm.error)}</Callout>}
      </div>
    );
  }
  return (
    <form
      className="flex flex-col gap-5 rounded-2xl border border-border bg-surface p-6"
      onSubmit={(e) => {
        e.preventDefault();
        if (repLine(phone) && !test.isPending) test.mutate();
      }}
    >
      <Field label={t('calls.line.test.phone')}>
        {(ids) => (
          <Input id={ids.id} aria-describedby={ids.describedBy} type="tel" autoComplete="tel" className="h-12 max-w-sm text-lg tabular-nums" placeholder="05xx xxx xx xx" value={phone} disabled={test.isPending} onChange={(e) => setTyped(e.target.value)} />
        )}
      </Field>
      {silent && !test.error && <Callout tone="warning">{test.data?.failure ? t('calls.place.failed', { reason: failureText(t, test.data.failure) }) : t('calls.line.test.notRang')}</Callout>}
      {test.error && <Callout tone="warning">{reason ? t(`calls.line.test.reasons.${reason}`) : errorMessage(t, test.error)}</Callout>}
      <Button type="submit" size="lg" className="self-start" loading={test.isPending} disabled={!repLine(phone)}>
        <PhoneCall aria-hidden="true" className={cn('h-4 w-4', test.isPending && 'hidden')} />
        {t(test.isPending ? 'calls.line.test.ringing' : silent ? 'calls.line.test.again' : 'calls.line.test.ring')}
      </Button>
    </form>
  );
}
