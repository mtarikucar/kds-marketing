import { useId } from 'react';
import { useTranslation } from 'react-i18next';
import { studioNode, type ModelNodeOut, type StudioNode } from '@/api/postsStudio';
import { Button } from '@/components/ui';
import { inputClass } from '../../StudioShared';
import { useModels, useStudioSetFresh, useStudioWrite } from './queries';
import { jobKindWord, liveModels, modelOption, priceWords } from './words';

/**
 * A model sub-node's panel (design 2026-11-29 §9.6): the model used (or the one that will be), its
 * declared price, `Bu içerik için` (the production's own choice, `studio_set`), the workspace's
 * default with a way to Ayarlar › Modeller, and `Modeller ajana bağlıdır.`.
 */
export function ModelPanel({ projectId, node, model, onSettings }: { projectId: string; node: StudioNode; model: ModelNodeOut; onSettings: () => void }) {
  const { t, i18n } = useTranslation();
  const id = useId();
  const models = useModels();
  const options = liveModels(models.data, model.job_kind);
  const defaultId = models.data?.defaults[model.job_kind] ?? null;
  const defaultModel = models.data?.declared.find((m) => m.id === defaultId) ?? null;
  const shown = model.used
    ? models.data?.declared.find((m) => m.key === model.used!.key) ?? null
    : models.data?.declared.find((m) => m.id === model.choice?.model_id) ?? null;
  const fresh = useStudioSetFresh();
  // An agent's report in between moves the area: sent again when this content's model is still as seen.
  const set = useStudioWrite(
    (value: string) => fresh.set(
      projectId,
      node.actions.model!.expected_revision,
      { models: { [model.job_kind]: value || null } },
      async () => ((await studioNode(projectId, node.id)).model?.production ?? null) === (model.production ?? null),
      (g) => g.nodes.find((n) => n.id === node.id)?.actions.model?.expected_revision ?? g.revision,
    ),
    undefined,
    { projectId, nodeId: node.id },
  );
  const price = priceWords(t, shown?.price ?? null, i18n.language);
  return (
    <section aria-label={jobKindWord(t, model.job_kind)} className="space-y-3">
      {model.used ? (
        <p className="text-sm">{t('postsStudio.models.used', { label: model.used.label })}{model.used.provider ? ` · ${model.used.provider}` : ''}</p>
      ) : model.choice ? (
        <p className="text-sm">{t('postsStudio.models.planned', { label: model.choice.label })}</p>
      ) : null}
      {model.used?.deviation && <p className="text-sm text-warning">{t('postsStudio.models.deviation')}</p>}
      {model.choice?.unavailable && <p className="text-sm text-warning">{t('postsStudio.models.unavailable', { label: model.choice.label })}</p>}
      {price && <p className="text-sm text-muted-foreground">{price}</p>}
      {node.actions.model && (
        <label htmlFor={`${id}-own`} className="block space-y-1 text-sm">
          <span className="font-medium">{t('postsStudio.models.forThis')}</span>
          <select
            id={`${id}-own`}
            className={`${inputClass} min-h-11`}
            value={model.production ?? ''}
            disabled={set.isPending}
            onChange={(e) => set.mutate(e.target.value)}
          >
            <option value="">{t('postsStudio.models.useDefault')}</option>
            {options.map((m) => <option key={m.id} value={m.id}>{modelOption(t, m, i18n.language)}</option>)}
          </select>
        </label>
      )}
      <p className="flex flex-wrap items-center gap-x-2 text-sm text-muted-foreground">
        {defaultModel ? t('postsStudio.models.default', { label: defaultModel.label }) : t('postsStudio.models.defaultNone')}
        <Button size="sm" variant="ghost" className="px-1.5 underline underline-offset-4" onClick={onSettings}>{t('postsStudio.models.toSettings')}</Button>
      </p>
      <p className="text-xs text-muted-foreground">{t('postsStudio.models.agentSide')}</p>
    </section>
  );
}
