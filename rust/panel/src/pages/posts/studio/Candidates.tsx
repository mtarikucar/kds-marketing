import type { TFunction } from 'i18next';
import { useTranslation } from 'react-i18next';
import { Info, Lock } from 'lucide-react';
import type { Candidate, EditCommand, EditItem, MediaRef } from '@/api/postsStudio';
import { cn } from '@/components/ui';
import { Poster } from './ClipList';
import { PILL } from './words';

/** Who made a candidate (§6.1): `Senin fotoğrafın`, `Ham`, `Ajan`, `Ajan · {model}`. */
export function candidateMaker(t: TFunction, candidate: Candidate): string {
  switch (candidate.kind) {
    case 'person':
      return t('postsStudio.candidates.person');
    case 'original':
      return `${t('postsStudio.candidates.person')} · ${t('postsStudio.candidates.original')}`;
    default:
      return candidate.model ? t('postsStudio.candidates.agentModel', { model: candidate.model }) : t('postsStudio.candidates.agent');
  }
}

/**
 * A photo item's candidates side by side (design 2026-11-29 §6.1, §11.5): each with its maker and,
 * for the picked one, who picked it; the AI note on AI candidates; a click picks (`replace`, a lock).
 */
export function Candidates({ item, media, canEdit, send }: { item: EditItem; media: Record<string, MediaRef>; canEdit: boolean; send: (commands: EditCommand[]) => void }) {
  const { t } = useTranslation();
  const personPicked = item.locked.includes('pick');
  return (
    <section aria-label={t('postsStudio.candidates.label')} className="space-y-2">
      <p className="text-sm text-muted-foreground">{t('postsStudio.candidates.count', { count: item.candidates.length })}</p>
      <div role="group" aria-label={t('postsStudio.candidates.label')} className="grid grid-cols-2 gap-2">
        {item.candidates.map((c) => {
          const picked = item.pick === c.id;
          const ref = media[c.material_id];
          const ai = c.kind === 'generated' || !!ref?.ai_generated;
          const who = candidateMaker(t, c);
          return (
            <button
              key={c.id}
              type="button"
              data-candidate={c.id}
              aria-pressed={picked}
              aria-label={who}
              disabled={!canEdit}
              onClick={() => { if (!picked) send([{ op: 'replace', item: item.id, candidate: c.id, expect: item.pick ? { candidate: item.pick } : null }]); }}
              className={cn(
                'flex min-w-0 flex-col gap-1.5 rounded-xl border bg-surface p-1.5 text-start focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring disabled:cursor-default',
                picked ? 'border-2 border-primary p-[5px]' : 'border-border',
              )}
            >
              <Poster media={ref} className="aspect-square w-full" />
              <span className="flex flex-wrap items-center gap-1">
                <span className={cn('rounded-full px-2 py-0.5 text-xs font-semibold', PILL.grey)}>{who}</span>
                {picked && (
                  <span className={cn('inline-flex items-center gap-1 rounded-full px-2 py-0.5 text-xs font-semibold', personPicked ? PILL.amber : PILL.grey)}>
                    {personPicked && <Lock aria-hidden="true" className="h-3 w-3" />}
                    {personPicked ? t('postsStudio.candidates.youPicked') : t('postsStudio.candidates.agentPicked')}
                  </span>
                )}
              </span>
              {ai && (
                <span className="flex items-center gap-1 text-xs text-primary">
                  <Info aria-hidden="true" className="h-3 w-3 shrink-0" />
                  {t('postsStudio.candidates.ai')}
                </span>
              )}
            </button>
          );
        })}
      </div>
    </section>
  );
}
