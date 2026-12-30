import { useTranslation } from 'react-i18next';
import type en from '@/i18n/en.json';

/** Short, localized guidance for account setup and sign-in flows. */
export function useEntryCopy() {
  const { t } = useTranslation();
  return (key: keyof typeof en.entryUx, values: Record<string, string | number> = {}) =>
    t(`entryUx.${key}`, values);
}
