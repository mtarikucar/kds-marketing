import { useState, type FormEvent } from 'react';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { useTranslation } from 'react-i18next';
import { Download, ShieldCheck, ShieldOff } from 'lucide-react';
import { confirmTwoStep, getTwoStep, startTwoStep, stopTwoStep } from '@/api/auth';
import { isApiError } from '@/api/client';
import { useSession } from '@/auth/useSession';
import { CopyField } from '@/components/CopyField';
import { ErrorCallout } from '@/components/ErrorCallout';
import { QrCode } from '@/components/setup/QrCode';
import { Button, Dialog, DialogContent, DialogDescription, DialogTitle, Disclosure, Field, Input, Skeleton } from '@/components/ui';

function CodeForm({ label, danger, pending, error, onSend }: { label: string; danger?: boolean; pending: boolean; error: unknown; onSend: (code: string) => void }) {
  const { t } = useTranslation();
  const [code, setCode] = useState('');
  const wrong = isApiError(error) && error.details.field === 'code' ? t('twoStep.wrong') : isApiError(error) && error.details.reason === 'two_step_locked' ? t('twoStep.locked') : undefined;
  const submit = (e: FormEvent) => { e.preventDefault(); onSend(code); };
  return (
    <form className="flex flex-col gap-3" onSubmit={submit}>
      {!wrong && <ErrorCallout error={error} />}
      <Field label={t('twoStep.code')} error={pending ? undefined : wrong} required>
        {(ids) => <Input id={ids.id} aria-describedby={ids.describedBy} autoComplete="one-time-code" autoCapitalize="none" spellCheck={false} required maxLength={20} className="font-mono text-lg tracking-widest" value={code} onChange={(e) => setCode(e.target.value)} />}
      </Field>
      <Button type="submit" variant={danger ? 'destructive' : 'primary'} loading={pending}>{label}</Button>
    </form>
  );
}

/** The signed-in person's own second step: on or off, turned on with their app. */
export function TwoStep() {
  const { t } = useTranslation();
  const me = useSession().data;
  const client = useQueryClient();
  const key = ['two-step', me?.user_id];
  const state = useQuery({ queryKey: key, queryFn: getTwoStep, enabled: !!me });
  const [shown, setShown] = useState<'on' | 'off' | null>(null);
  // The secret and the recovery codes live only here, while the dialog is open.
  const start = useMutation({ mutationFn: startTwoStep, gcTime: 0 });
  const changed = () => { void client.invalidateQueries({ queryKey: key }); void client.invalidateQueries({ queryKey: ['team'] }); void client.invalidateQueries({ queryKey: ['setup'] }); };
  const confirm = useMutation({ mutationFn: confirmTwoStep, gcTime: 0, onSuccess: changed });
  const close = () => { setShown(null); start.reset(); confirm.reset(); stop.reset(); };
  const stop = useMutation({ mutationFn: stopTwoStep, onSuccess: () => { changed(); setShown(null); } });
  const codes = confirm.data?.recovery_codes;
  if (!state.data) return state.isError ? <ErrorCallout error={state.error} /> : <Skeleton className="h-10 w-full" />;
  const { on, recovery_left } = state.data;
  return (
    <div className="flex flex-wrap items-center gap-x-3 gap-y-2">
      {on ? <ShieldCheck aria-hidden="true" className="h-5 w-5 text-success" /> : <ShieldOff aria-hidden="true" className="h-5 w-5 text-warning" />}
      <span className="min-w-0 flex-1">
        <span className="font-medium">{t('twoStep.title')}</span>
        <span className="block text-sm text-muted-foreground">{on ? t('twoStep.left', { n: recovery_left }) : t('twoStep.off')}</span>
      </span>
      {on
        ? <Button size="sm" variant="outline" onClick={() => setShown('off')}>{t('twoStep.turnOff')}</Button>
        : <Button size="sm" onClick={() => { setShown('on'); start.mutate(); }}>{t('twoStep.turnOn')}</Button>}
      <Dialog open={shown !== null} onOpenChange={(open) => { if (!open) close(); }}>
        <DialogContent className="max-w-sm" dismissible={!codes}>
          {codes ? (
            <>
              <DialogTitle>{t('twoStep.savedTitle')}</DialogTitle>
              <DialogDescription>{t('twoStep.savedBody')}</DialogDescription>
              <ul className="grid grid-cols-2 gap-2 rounded-lg border border-border bg-surface-muted p-3 text-center font-mono text-sm">{codes.map((c) => <li key={c}>{c}</li>)}</ul>
              <div className="flex flex-wrap justify-between gap-2">
                <Button variant="outline" asChild><a download="jeeta-kurtarma-kodlari.txt" href={`data:text/plain;charset=utf-8,${encodeURIComponent(`${codes.join('\n')}\n`)}`}><Download aria-hidden="true" className="h-4 w-4" />{t('twoStep.download')}</a></Button>
                <Button onClick={close}>{t('twoStep.saved')}</Button>
              </div>
            </>
          ) : shown === 'off' ? (
            <>
              <DialogTitle>{t('twoStep.turnOff')}</DialogTitle>
              <DialogDescription>{t('twoStep.codeHint')}</DialogDescription>
              <CodeForm label={t('twoStep.turnOff')} danger pending={stop.isPending} error={stop.error} onSend={(code) => stop.mutate(code)} />
            </>
          ) : (
            <>
              <DialogTitle>{t('twoStep.scan')}</DialogTitle>
              <DialogDescription>{t('twoStep.scanHint')}</DialogDescription>
              <ErrorCallout error={start.error} />
              {start.data ? (
                <>
                  <QrCode value={start.data.uri} label={t('twoStep.scan')} className="mx-auto w-52 max-w-full rounded-lg border border-border" />
                  <Disclosure title={t('twoStep.byHand')}><CopyField label={t('twoStep.byHand')} value={start.data.secret} /></Disclosure>
                  <CodeForm label={t('twoStep.confirm')} pending={confirm.isPending} error={confirm.error} onSend={(code) => confirm.mutate(code)} />
                </>
              ) : start.isPending && <Skeleton className="mx-auto h-52 w-52" />}
            </>
          )}
        </DialogContent>
      </Dialog>
    </div>
  );
}
