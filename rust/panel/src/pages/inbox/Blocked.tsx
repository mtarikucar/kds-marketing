import { useTranslation } from 'react-i18next';
import { ClosedNote } from '@/components/ClosedNote';

/** Why a step waiting here would be refused, in the place of its button. */
export function Blocked({ reason }: { reason: string }) {
  const { t } = useTranslation();
  return (
    <ClosedNote>
      {t(`inbox.blocked.${reason}`, { defaultValue: t(`inbox.fence.${reason}`, { defaultValue: t('inbox.blocked.other') }) })}
    </ClosedNote>
  );
}
