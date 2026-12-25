import { useEffect, useState } from 'react';
import { useMutation } from '@tanstack/react-query';
import { useTranslation } from 'react-i18next';
import { MailCheck } from 'lucide-react';
import { resendVerification } from '@/api/auth';
import { ErrorCallout } from '@/components/ErrorCallout';
import { Button } from '@/components/ui';

/** The server's wait between two verification links (`VERIFY_RESEND_COOLDOWN`), in seconds. */
export const RESEND_COOLDOWN_SECONDS = 120;

/**
 * "Check your inbox": the email a verification link went to, and a resend button that waits out
 * the server's cooldown.
 */
export function CheckInbox({ email, sentNow = true }: { email: string; sentNow?: boolean }) {
  const { t, i18n } = useTranslation();
  const [wait, setWait] = useState(sentNow ? RESEND_COOLDOWN_SECONDS : 0);

  useEffect(() => {
    if (wait <= 0) return;
    const timer = setTimeout(() => setWait((w) => w - 1), 1000);
    return () => clearTimeout(timer);
  }, [wait]);

  const resend = useMutation({
    mutationFn: resendVerification,
    onSuccess: () => setWait(RESEND_COOLDOWN_SECONDS),
  });

  return (
    <div className="flex flex-col items-center gap-4 rounded-lg border border-border bg-surface-muted px-6 py-8 text-center">
      <MailCheck aria-hidden className="h-10 w-10 text-primary" />
      <div className="flex flex-col gap-1">
        <h2 className="text-lg font-semibold">{t('verifyEmail.checkTitle')}</h2>
        <p className="break-all text-sm font-medium">{email}</p>
      </div>
      <ErrorCallout error={resend.error} />
      <Button
        variant="outline"
        loading={resend.isPending}
        disabled={wait > 0}
        onClick={() => resend.mutate({ email, lang: i18n.language })}
      >
        {wait > 0 ? t('verifyEmail.resendIn', { seconds: wait }) : t('verifyEmail.resend')}
      </Button>
    </div>
  );
}
