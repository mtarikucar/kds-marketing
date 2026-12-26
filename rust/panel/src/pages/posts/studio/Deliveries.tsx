import { useState } from 'react';
import { useTranslation } from 'react-i18next';
import { Check, Undo2 } from 'lucide-react';
import { areaRedo } from '@/api/content';
import type { DeliveryOut, MediaRef, StudioNode } from '@/api/postsStudio';
import { Button, cn } from '@/components/ui';
import { formatDateTime } from '@/lib/format';
import { Poster } from './ClipList';
import { useStudioWrite } from './queries';

const COPY = {
  tr: { title: 'Sürümler', now: 'Şimdiki', version: (n: number) => `${n}. sürüm`, back: 'Buna dön', asked: 'Ajana iletildi', note: (n: number, text: string) => `${n}. sürüme geri dön: aynı görseller ve aynı metin. Metni şöyle başlıyordu: “${text}”` },
  en: { title: 'Versions', now: 'Current', version: (n: number) => `Version ${n}`, back: 'Go back to this', asked: 'Passed to the agent', note: (n: number, text: string) => `Go back to version ${n}: the same pictures and the same text. Its text began: “${text}”` },
};

function Side({ delivery, media, label, children }: { delivery: DeliveryOut; media: Record<string, MediaRef>; label: string; children?: React.ReactNode }) {
  const { i18n } = useTranslation();
  return (
    <section aria-label={label} className="min-w-0 space-y-2 rounded-lg border border-border p-2.5">
      <header>
        <h4 className="text-sm font-semibold">{label}</h4>
        <p className="text-xs text-muted-foreground">{formatDateTime(delivery.delivered_at, i18n.language)}</p>
      </header>
      <div className="grid grid-cols-2 gap-1.5">
        {delivery.material_ids.map((id, i) => <Poster key={`${id}-${i}`} media={media[id]} className={cn('aspect-[4/5] w-full', delivery.material_ids.length === 1 && 'col-span-2')} />)}
      </div>
      <p className="line-clamp-[8] whitespace-pre-wrap text-xs [overflow-wrap:anywhere]">{delivery.text}</p>
      {children}
    </section>
  );
}

/** Two deliveries of the content side by side, the current one and a picked earlier one, and the way back to it. */
export function Deliveries({ projectId, node, items, media, canAsk }: { projectId: string; node: StudioNode; items: DeliveryOut[]; media: Record<string, MediaRef>; canAsk: boolean }) {
  const { i18n } = useTranslation();
  const copy = i18n.language?.startsWith('en') ? COPY.en : COPY.tr;
  const [current, ...earlier] = items;
  const [picked, setPicked] = useState<number | null>(null);
  const back = useStudioWrite(
    (d: DeliveryOut) => areaRedo(projectId, { package_revision: current!.revision, note: copy.note(d.revision, d.text.slice(0, 80)) }),
    () => {},
    { projectId, nodeId: node.id, delivered: true },
  );
  const old = earlier.find((d) => d.revision === picked) ?? earlier[0];
  if (!current || !old) return null;
  return (
    <section aria-label={copy.title} className="space-y-2 border-t border-border pt-4">
      <h3 className="text-[15px] font-semibold">{copy.title}</h3>
      {earlier.length > 1 && (
        <div role="group" aria-label={copy.title} className="flex flex-wrap gap-1">
          {earlier.map((d) => (
            <button
              key={d.revision} type="button" aria-pressed={d === old} onClick={() => setPicked(d.revision)}
              className={cn('min-h-8 rounded-md border px-2.5 text-sm font-medium focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring', d === old ? 'border-primary bg-primary/10 text-primary' : 'border-border text-muted-foreground hover:bg-surface-muted')}
            >
              {copy.version(d.revision)}
            </button>
          ))}
        </div>
      )}
      <div className="grid grid-cols-2 gap-2">
        <Side delivery={old} media={media} label={copy.version(old.revision)}>
          {canAsk && (back.isSuccess
            ? <p role="status" className="flex items-center gap-1.5 text-xs text-success"><Check aria-hidden="true" className="h-3.5 w-3.5" />{copy.asked}</p>
            : <Button size="sm" variant="outline" loading={back.isPending} onClick={() => back.mutate(old)}><Undo2 aria-hidden="true" className="h-4 w-4" />{copy.back}</Button>)}
        </Side>
        <Side delivery={current} media={media} label={copy.now} />
      </div>
    </section>
  );
}
