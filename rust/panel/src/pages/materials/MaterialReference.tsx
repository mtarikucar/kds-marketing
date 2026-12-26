import { useState } from 'react';
import { useTranslation } from 'react-i18next';
import { Pin } from 'lucide-react';
import * as m from '@/api/materials';
import { Badge, Button, Input } from '@/components/ui';
import { cardClass, MaterialsError, useMaterialsMutation } from './MaterialsShared';

const COPY = {
  tr: { title: 'Sabit örnek', name: 'Bu görseldeki ürün ya da karakter', hint: 'Çift figürü', save: 'Örnek yap', change: 'Kaydet', clear: 'Kaldır', on: 'Yeni görseller buna göre yapılır' },
  en: { title: 'Fixed example', name: 'The product or character in this picture', hint: 'Couple figurine', save: 'Make it the example', change: 'Save', clear: 'Remove', on: 'New pictures are made from this one' },
};

/** Marks a picture as the one every new picture of its product or character is made from. */
export function MaterialReference({ material }: { material: m.Material }) {
  const { i18n } = useTranslation();
  const copy = i18n.language?.startsWith('en') ? COPY.en : COPY.tr;
  const [name, setName] = useState(material.reference ?? '');
  const save = useMaterialsMutation((reference: string | null) => m.materialTag(material.id, material.revision, { reference }));
  const text = name.trim();
  return (
    <form aria-label={copy.title} className={cardClass} onSubmit={(e) => { e.preventDefault(); if (text && text !== material.reference && !save.isPending) save.mutate(text); }}>
      <h4 className="flex flex-wrap items-center gap-2 font-semibold">
        <Pin aria-hidden="true" className="h-4 w-4 text-muted-foreground" />{copy.title}
        {material.reference && <Badge size="sm" tone="success">{copy.on}</Badge>}
      </h4>
      <label className="flex flex-col gap-1 text-sm font-medium">{copy.name}<Input maxLength={80} placeholder={copy.hint} value={name} onChange={(e) => setName(e.target.value)} /></label>
      <div className="flex gap-2">
        <Button type="submit" size="sm" loading={save.isPending} disabled={!text || text === material.reference}>{material.reference ? copy.change : copy.save}</Button>
        {material.reference && <Button type="button" size="sm" variant="ghost" className="text-danger" disabled={save.isPending} onClick={() => save.mutate(null)}>{copy.clear}</Button>}
      </div>
      <MaterialsError error={save.error} />
    </form>
  );
}
