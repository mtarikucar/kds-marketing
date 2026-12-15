import { useEffect, useRef } from 'react';
import { useMutation, useQueryClient } from '@tanstack/react-query';
import { useTranslation } from 'react-i18next';
import { Link, useNavigate, useSearchParams } from 'react-router-dom';
import { verifyEmail } from '@/api/auth';
import { isApiError } from '@/api/client';
import { SESSION_KEY } from '@/auth/useSession';
import { ErrorCallout } from '@/components/ErrorCallout';
import { Callout, PageHeader, Spinner } from '@/components/ui';

/**
 * Where the mailed verification link lands (`/verify-email?token=…`): opens it once and signs the
 * person straight in. An email verified already sends them to sign in.
 */
export function VerifyEmailPage() {
  const { t } = useTranslation();
  const navigate = useNavigate();
  const queryClient = useQueryClient();
  const [params] = useSearchParams();
  const token = params.get('token') ?? '';
  const started = useRef(false);

  const verify = useMutation({
    mutationFn: verifyEmail,
    onSuccess: (me) => {
      if (!me) return;
      queryClient.removeQueries();
      queryClient.setQueryData(SESSION_KEY, me);
      navigate('/', { replace: true });
    },
  });

  useEffect(() => {
    if (!token || started.current) return;
    started.current = true;
    verify.mutate(token);
  }, [token, verify]);

  const badLink =
    !token || (isApiError(verify.error) && verify.error.code === 'VALIDATION' && verify.error.details.field === 'token');
  const loginLink = (
    <Link to="/login" className="font-medium text-primary hover:underline">
      {t('passwordReset.backToLogin')}
    </Link>
  );

  return (
    <div className="flex flex-col gap-8">
      <PageHeader title={t('verifyEmail.title')} />
      {badLink ? (
        <>
          <Callout tone="danger">{t('verifyEmail.invalidLink')}</Callout>
          {loginLink}
        </>
      ) : verify.isSuccess && !verify.data ? (
        <>
          <Callout tone="success">{t('verifyEmail.already')}</Callout>
          {loginLink}
        </>
      ) : verify.isError ? (
        <>
          <ErrorCallout error={verify.error} />
          {loginLink}
        </>
      ) : (
        <div className="flex justify-center py-6">
          <Spinner />
        </div>
      )}
    </div>
  );
}
