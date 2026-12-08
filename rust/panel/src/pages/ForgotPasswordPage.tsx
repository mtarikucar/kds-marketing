import { useState, type FormEvent } from 'react';
import { useMutation } from '@tanstack/react-query';
import { useTranslation } from 'react-i18next';
import { Link } from 'react-router-dom';
import { forgotPassword } from '@/api/auth';
import { isApiError } from '@/api/client';
import { ErrorCallout } from '@/components/ErrorCallout';
import { Button, Callout, Field, Input, PageHeader } from '@/components/ui';

/**
 * "Parolamı unuttum": asks the server to mail a reset link. The server answers alike whether or
 * not the email is registered, so the page does too.
 */
export function ForgotPasswordPage() {
  const { t, i18n } = useTranslation();
  const [email, setEmail] = useState('');

  const ask = useMutation({ mutationFn: forgotPassword });

  const onSubmit = (e: FormEvent) => {
    e.preventDefault();
    ask.mutate({ email, lang: i18n.language });
  };

  const unavailable = isApiError(ask.error) && ask.error.code === 'UPSTREAM_UNAVAILABLE';

  return (
    <div className="flex flex-col gap-8">
      <PageHeader title={t('passwordReset.forgotTitle')} description={t('passwordReset.forgotDescription')} />
      {ask.isSuccess ? (
        <Callout tone="success">{t('passwordReset.sent', { email })}</Callout>
      ) : (
        <form className="flex flex-col gap-5" onSubmit={onSubmit}>
          {unavailable ? (
            <Callout tone="danger">{t('passwordReset.unavailable')}</Callout>
          ) : (
            <ErrorCallout error={ask.error} />
          )}
          <Field label={t('fields.email')} required>
            {(ids) => (
              <Input
                id={ids.id}
                type="email"
                autoComplete="email"
                required
                value={email}
                onChange={(e) => setEmail(e.target.value)}
              />
            )}
          </Field>
          <Button type="submit" size="lg" loading={ask.isPending}>
            {t('passwordReset.forgotSubmit')}
          </Button>
        </form>
      )}
      <p className="text-sm text-muted-foreground">
        <Link to="/login" className="font-medium text-primary hover:underline">
          {t('passwordReset.backToLogin')}
        </Link>
      </p>
    </div>
  );
}
