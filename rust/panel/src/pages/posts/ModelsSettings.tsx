import { useId } from 'react';
import { isApiError } from '@/api/client';
import { useTranslation } from 'react-i18next';
import { JOB_KINDS, modelsDefaultSet, type JobKind } from '@/api/postsStudio';
import { useSession } from '@/auth/useSession';
import { Skeleton } from '@/components/ui';
import { can, isOwnerOrManager } from '@/lib/roles';
import { inputClass } from '../StudioShared';
import { useModels, useStudioWrite } from './studio/queries';
import { jobKindWord, liveModels, modelOption, refusalText } from './studio/words';

/**
 * Ayarlar › Modeller (design 2026-11-29 §9.3, §11.6): one line per job kind with a select of the
 * live declared models (`label · provider · price`) and `Ajan seçsin`. A workspace whose agents
 * declared nothing reads one sentence and nothing else. The choice spends the business's money
 * in the agent's account, so only an owner or a manager in person sets it.
 */
export function ModelsSettings() {
  const { t, i18n } = useTranslation();
  const id = useId();
  const session = useSession();
  const models = useModels();
  const allowed = isOwnerOrManager(session.data) && can(session.data, 'content.manage');
  const set = useStudioWrite((change: { kind: JobKind; model: string | null }) =>
    modelsDefaultSet({ expected_revision: models.data!.revision, defaults: { [change.kind]: change.model } }));
  if (models.isLoading) return <Skeleton className="h-24 w-full" />;
  // The content module not installed (or its agent's capability not there yet): said as a state,
  // not as an error.
  if (isApiError(models.error) && models.error.code === 'MODULE_NOT_INSTALLED') return <p className="text-sm text-muted-foreground">{t('postsPage.composer.noModule')}</p>;
  if (isApiError(models.error) && models.error.code === 'CAPABILITY_REQUIRED') return <p className="text-sm text-muted-foreground">{t('errors.CAPABILITY_REQUIRED')}</p>;
  if (models.isError) return <p role="alert" className="text-sm">{refusalText(t, models.error)}</p>;
  const data = models.data!;
  if (!data.declared.length) return <p className="text-sm text-muted-foreground">{t('postsStudio.models.none')}</p>;
  const kinds = data.kinds.length ? data.kinds : JOB_KINDS;
  return (
    <div className="space-y-1">
      <ul className="divide-y divide-border">
        {kinds.map((kind) => {
          const options = liveModels(data, kind);
          const value = data.defaults[kind] ?? '';
          return (
            <li key={kind} className="flex flex-wrap items-center justify-between gap-2 py-2">
              <label htmlFor={`${id}-${kind}`} className="text-sm">{jobKindWord(t, kind)}</label>
              <select
                id={`${id}-${kind}`}
                className={`${inputClass} min-h-11 max-w-xs`}
                value={value}
                disabled={!allowed || set.isPending}
                onChange={(e) => set.mutate({ kind, model: e.target.value || null })}
              >
                <option value="">{t('postsStudio.models.agentPicks')}</option>
                {options.map((m) => <option key={m.id} value={m.id}>{modelOption(t, m, i18n.language)}</option>)}
              </select>
            </li>
          );
        })}
      </ul>
      {!allowed && <p className="text-xs text-muted-foreground">{t('postsStudio.models.readOnly')}</p>}
      <p className="text-xs text-muted-foreground">{t('postsStudio.models.agentSide')}</p>
    </div>
  );
}
