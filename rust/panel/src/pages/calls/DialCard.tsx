import { PhoneOutgoing } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { Button } from '@/components/ui';
import { QrCode } from '@/components/setup/QrCode';

/**
 * A call made with one's own phone: on the phone one tap dials the number, on a computer the
 * phone's camera reads it.
 */
export function DialCard({ number }: { number: string }) {
  const { t } = useTranslation();
  const href = `tel:${number}`;
  return (
    <div className="flex flex-col items-center gap-5 text-center">
      <div className="flex flex-col items-center gap-3 [@media(pointer:coarse)]:hidden">
        <QrCode value={href} label={t('calls.dial.qr')} className="h-48 w-48 rounded-2xl border border-border" />
        <p className="text-sm text-muted-foreground">{t('calls.dial.scan')}</p>
      </div>
      <Button asChild size="lg" className="w-full max-w-xs">
        <a href={href}><PhoneOutgoing aria-hidden="true" className="h-5 w-5" />{t('calls.dial.call')}</a>
      </Button>
    </div>
  );
}
