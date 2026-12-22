import { useId, useState } from 'react';
import { useMutation, useQueryClient } from '@tanstack/react-query';
import { useTranslation } from 'react-i18next';
import { setShopOrder } from '@/api/connectors';
import type { Capability, ShopOrderTemplate } from '@/api/types';
import { Chip } from '@/components/Chip';
import { ErrorCallout } from '@/components/ErrorCallout';
import { Button, Disclosure, Label, Switch, Textarea, toast } from '@/components/ui';
import { EMPTY_ORDER, askedDetails, parseOrder, withoutDetail } from '@/lib/shopOrder';
import { invalidateCapabilities } from './queries';

const textOf = (template: ShopOrderTemplate) => JSON.stringify(template, null, 2);

/**
 * How the automatic replies order from a `shop_mcp` connection (`PUT
 * /api/connectors/{id}/shop-order`): on or off, the details the customer is asked for (each
 * removable) and the whole template on demand. All three edit one draft, saved together.
 */
export function ShopOrderPanel({ capability }: { capability: Capability }) {
  const { t } = useTranslation();
  const id = useId();
  const client = useQueryClient();
  const stored = (capability.connector_public.order ?? null) as ShopOrderTemplate | null;
  const saved = stored ? textOf(stored) : '';
  const [text, setText] = useState(saved);
  const draft = parseOrder(text);
  const edit = (next: ShopOrderTemplate) => setText(textOf(next));
  const save = useMutation({
    mutationFn: (next: ShopOrderTemplate) => setShopOrder(capability.id, next),
    onSuccess: async () => {
      toast.success(t('capabilities.shopOrder.saved'));
      await invalidateCapabilities(client);
    },
  });
  if (!text) {
    return <Button size="sm" variant="outline" className="self-start" onClick={() => edit(EMPTY_ORDER)}>{t('capabilities.shopOrder.setUp')}</Button>;
  }
  const asked = draft ? askedDetails(draft) : [];
  return <div className="flex min-w-0 flex-col gap-3">
    {draft && <>
      <div className="flex items-center gap-3">
        <Switch id={`${id}-on`} checked={draft.enabled === true} disabled={save.isPending} onCheckedChange={(on) => edit({ ...draft, enabled: on })} />
        <Label htmlFor={`${id}-on`} className="font-normal">{t('capabilities.shopOrder.enabled')}</Label>
      </div>
      <div role="group" aria-labelledby={`${id}-asks`} className="flex flex-col gap-1.5">
        <span id={`${id}-asks`} className="text-sm">{t('capabilities.shopOrder.asks')}</span>
        <div className="flex flex-wrap gap-1">
          {asked.length === 0 && <span className="text-sm text-muted-foreground">{t('capabilities.shopOrder.asksNothing')}</span>}
          {asked.map((detail) => {
            const label = t(`capabilities.shopOrder.details.${detail}`);
            return <Chip key={detail} label={label} disabled={save.isPending} onRemove={() => edit(withoutDetail(draft, detail))}
              removeLabel={t('capabilities.shopOrder.remove', { name: label })} />;
          })}
        </div>
      </div>
    </>}
    <Disclosure title={t('capabilities.shopOrder.template')} defaultOpen={!stored}>
      <Textarea aria-label={t('capabilities.shopOrder.template')} rows={14} spellCheck={false} className="font-mono text-caption"
        aria-invalid={!draft} value={text} onChange={(e) => setText(e.target.value)} />
    </Disclosure>
    <ErrorCallout error={save.error} />
    {text !== saved && <div className="flex gap-2">
      <Button size="sm" loading={save.isPending} disabled={!draft} onClick={() => draft && save.mutate(draft)}>{t('common.save')}</Button>
      <Button size="sm" variant="ghost" disabled={save.isPending} onClick={() => { setText(saved); save.reset(); }}>{t('common.cancel')}</Button>
    </div>}
  </div>;
}
