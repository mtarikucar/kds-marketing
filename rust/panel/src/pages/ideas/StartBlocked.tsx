import { useTranslation } from 'react-i18next';
import type { Idea } from '@/api/ideas';
import { ClosedNote } from '@/components/ClosedNote';

/** Why this idea's production cannot start yet, known before it is pressed. */
export function StartBlocked({ idea }: { idea: Idea }) {
  const { t } = useTranslation();
  if (!idea.start_blocked) return null;
  return <ClosedNote className="text-xs">{t(`ideas.startBlocked.${idea.start_blocked}`)}</ClosedNote>;
}
