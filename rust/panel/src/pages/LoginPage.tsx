import { useState, type FormEvent } from 'react';
import { useMutation, useQueryClient } from '@tanstack/react-query';
import { useTranslation } from 'react-i18next';
import { Link, useLocation, useNavigate } from 'react-router-dom';
import { login } from '@/api/auth';
import { isApiError } from '@/api/client';
import { SESSION_KEY } from '@/auth/useSession';
import { ErrorCallout } from '@/components/ErrorCallout';
import { Button, Callout, Field, Input, PasswordInput, PageHeader } from '@/components/ui';
import { returnTarget } from '@/lib/navigation';
import { CheckInbox } from './CheckInbox';
import { useEntryCopy } from './entryCopy';

export function LoginPage() {
  const { t } = useTranslation();
  const copy = useEntryCopy();
  const navigate = useNavigate();
  const location = useLocation();
  const queryClient = useQueryClient();
  const [email, setEmail] = useState('');
  const [password, setPassword] = useState('');

  const signIn = useMutation({
    mutationFn: login,
    onSuccess: (me) => {
      queryClient.removeQueries();
      queryClient.setQueryData(SESSION_KEY, me);
      navigate(returnTarget(location.state, '/'), { replace: true });
    },
  });

  const onSubmit = (e: FormEvent) => {
    e.preventDefault();
    signIn.mutate({ email, password });
  };

  const wrongCredentials = isApiError(signIn.error) && signIn.error.status === 401;
  const unverified =
    isApiError(signIn.error) && signIn.error.code === 'FORBIDDEN' && signIn.error.details.reason === 'email_unverified';

  if (unverified) {
    return (
      <div className="flex flex-col gap-8">
        <PageHeader title={t('login.title')} />
        <CheckInbox email={email.trim()} sentNow={false} />
        <Button variant="ghost" onClick={() => signIn.reset()}>
          {t('verifyEmail.otherAccount')}
        </Button>
      </div>
    );
  }

  return (
    <div className="flex flex-col gap-8">
      <PageHeader title={t('login.title')} description={t('login.description')} />
      {returnTarget(location.state, '/').startsWith('/invite/') && <Callout tone="info">{copy('loginInviteHint')}</Callout>}
      <form className="flex flex-col gap-5" onSubmit={onSubmit}>
        {wrongCredentials ? (
          <Callout tone="danger">{t('login.invalid')}</Callout>
        ) : (
          <ErrorCallout error={signIn.error} />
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
        <Field label={t('fields.password')} required>
          {(ids) => (
            <PasswordInput
              id={ids.id}
              autoComplete="current-password"
              required
              value={password}
              onChange={(e) => setPassword(e.target.value)}
            />
          )}
        </Field>
        <div className="-mt-2 text-end">
          <Link to="/forgot-password" className="text-sm text-muted-foreground hover:text-primary hover:underline">
            {t('login.forgotLink')}
          </Link>
        </div>
        <Button type="submit" size="lg" loading={signIn.isPending}>
          {t('login.submit')}
        </Button>
      </form>
      <p className="text-sm text-muted-foreground">
        {t('login.noAccount')}{' '}
        <Link to="/register" className="font-medium text-primary hover:underline">
          {t('login.registerLink')}
        </Link>
      </p>
    </div>
  );
}
