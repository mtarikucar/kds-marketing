import { useState, type FormEvent } from 'react';
import { useMutation } from '@tanstack/react-query';
import { useTranslation } from 'react-i18next';
import { Link, useSearchParams } from 'react-router-dom';
import { resetPassword } from '@/api/auth';
import { isApiError } from '@/api/client';
import { ErrorCallout } from '@/components/ErrorCallout';
import { Button, Callout, Field, PasswordInput, PageHeader } from '@/components/ui';
import { MIN_PASSWORD_CHARS } from './RegisterPage';

/**
 * Where the mailed link lands (`/reset-password?token=…`): sets a new password once. The server
 * ends every session of the user, so the person signs in again afterwards.
 */
export function ResetPasswordPage() {
  const { t } = useTranslation();
  const [params] = useSearchParams();
  const token = params.get('token') ?? '';
  const [password, setPassword] = useState('');
  const [confirm, setConfirm] = useState('');
  const [mismatch, setMismatch] = useState(false);

  const reset = useMutation({ mutationFn: resetPassword });

  const onSubmit = (e: FormEvent) => {
    e.preventDefault();
    if (password !== confirm) {
      setMismatch(true);
      return;
    }
    setMismatch(false);
    reset.mutate({ token, password });
  };

  const badLink =
    !token || (isApiError(reset.error) && reset.error.code === 'VALIDATION' && reset.error.details.field === 'token');

  const askAgain = (
    <p className="text-sm text-muted-foreground">
      <Link to="/forgot-password" className="font-medium text-primary hover:underline">
        {t('passwordReset.requestNew')}
      </Link>
    </p>
  );

  if (reset.isSuccess) {
    return (
      <div className="flex flex-col gap-8">
        <PageHeader title={t('passwordReset.resetTitle')} />
        <Callout tone="success">{t('passwordReset.done')}</Callout>
        <Link to="/login" className="font-medium text-primary hover:underline">
          {t('passwordReset.backToLogin')}
        </Link>
      </div>
    );
  }

  if (badLink) {
    return (
      <div className="flex flex-col gap-8">
        <PageHeader title={t('passwordReset.resetTitle')} />
        <Callout tone="danger">{t('passwordReset.invalidLink')}</Callout>
        {askAgain}
      </div>
    );
  }

  return (
    <div className="flex flex-col gap-8">
      <PageHeader title={t('passwordReset.resetTitle')} description={t('passwordReset.resetDescription')} />
      <form className="flex flex-col gap-5" onSubmit={onSubmit}>
        {mismatch ? <Callout tone="danger">{t('passwordReset.mismatch')}</Callout> : <ErrorCallout error={reset.error} />}
        <Field
          label={t('passwordReset.newPassword')}
          hint={t('fields.passwordHint', { min: MIN_PASSWORD_CHARS })}
          required
        >
          {(ids) => (
            <PasswordInput
              id={ids.id}
              aria-describedby={ids.describedBy}
              autoComplete="new-password"
              minLength={MIN_PASSWORD_CHARS}
              required
              value={password}
              onChange={(e) => setPassword(e.target.value)}
            />
          )}
        </Field>
        <Field label={t('passwordReset.confirmPassword')} required>
          {(ids) => (
            <PasswordInput
              id={ids.id}
              autoComplete="new-password"
              minLength={MIN_PASSWORD_CHARS}
              required
              value={confirm}
              onChange={(e) => setConfirm(e.target.value)}
            />
          )}
        </Field>
        <Button type="submit" size="lg" loading={reset.isPending}>
          {t('passwordReset.resetSubmit')}
        </Button>
      </form>
      {askAgain}
    </div>
  );
}
