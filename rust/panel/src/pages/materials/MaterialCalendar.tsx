import { useTranslation } from 'react-i18next';
import { CalendarDays } from 'lucide-react';
import * as m from '@/api/materials';
import { filterChip } from '@/components/ui';
import { useCalendars } from '../posts/calendars';
import { cardClass, MaterialsError, useMaterialsMutation } from './MaterialsShared';

/** Where several calendars stand: the one the file may go out in, or any. */
export function MaterialCalendar({ material }: { material: m.Material }) {
  const { t } = useTranslation();
  const calendars = useCalendars();
  const save = useMaterialsMutation((kept_for: string) => m.materialTag(material.id, material.revision, { kept_for }), undefined, t('said.saved'));
  if (!calendars.several) return null;
  // A calendar that is gone holds nothing back.
  const kept = calendars.all.some((c) => c.id === material.kept_for) ? material.kept_for : '';
  const title = t('postsPage.calendars.keep');
  return (
    <section aria-label={title} className={cardClass}>
      <h3 className="flex items-center gap-2 font-semibold"><CalendarDays aria-hidden="true" className="h-4 w-4 text-muted-foreground" />{title}</h3>
      <div role="radiogroup" aria-label={title} className="flex flex-wrap gap-2">
        {[{ id: '', name: t('postsPage.calendars.any') }, ...calendars.all].map((c) => (
          <button key={c.id} type="button" role="radio" aria-checked={c.id === kept} disabled={save.isPending} className={filterChip(c.id === kept)} onClick={() => { if (c.id !== kept) save.mutate(c.id); }}>{c.name}</button>
        ))}
      </div>
      <MaterialsError error={save.error} />
    </section>
  );
}
