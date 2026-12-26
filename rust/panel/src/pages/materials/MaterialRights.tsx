import { useState } from 'react';
import { useTranslation } from 'react-i18next';
import { FileText, Paperclip } from 'lucide-react';
import * as m from '@/api/materials';
import { Button, Input, Textarea } from '@/components/ui';
import { uploadFile } from '../content/uploads';
import { cardClass, MaterialsError, useMaterialsMutation } from './MaterialsShared';

const COPY = {
  tr: {
    title: 'Kullanım izni belgesi', by: 'İzni veren', scope: 'Nerede kullanılabilir?', scopeHint: 'Instagram ve web sitesi', said: 'Yazılı cevabı', until: 'Son günü', document: 'Belge', open: 'Belgeyi aç', attach: 'Belge ekle', change: 'Değiştir',
    save: 'Kaydet', clear: 'Kaldır', ended: 'Süresi doldu', ends: (d: string) => `${d} tarihinde bitiyor`, type: 'PDF ya da fotoğraf ekleyebilirsin (en çok 10 MB).',
  },
  en: {
    title: 'Permission record', by: 'Given by', scope: 'Where may it be used?', scopeHint: 'Instagram and the website', said: 'Their written answer', until: 'Last day', document: 'Document', open: 'Open the document', attach: 'Add a document', change: 'Replace',
    save: 'Save', clear: 'Remove', ended: 'It has ended', ends: (d: string) => `Ends on ${d}`, type: 'Add a PDF or a photo (10 MB at most).',
  },
};
const MAX_BYTES = 10 * 1024 * 1024;

/** The permission behind a file: who gave it, for what, on which paper and until when. */
export function MaterialRights({ detail }: { detail: m.MaterialDetail }) {
  const { i18n } = useTranslation();
  const copy = i18n.language?.startsWith('en') ? COPY.en : COPY.tr;
  const { material } = detail;
  const held = material.rights ?? undefined;
  const [form, setForm] = useState({ given_by: held?.given_by ?? '', scope: held?.scope ?? '', said: held?.said ?? '', until: held?.until ?? '' });
  const [paper, setPaper] = useState<File | null>(null);
  const [wrong, setWrong] = useState(false);
  const save = useMaterialsMutation(async (clear: boolean) => {
    if (clear) return m.materialRights(material.id, material.revision, {});
    const document = paper ? await uploadFile(paper, crypto.randomUUID()) : held?.document ?? null;
    return m.materialRights(material.id, material.revision, {
      given_by: form.given_by.trim(), scope: form.scope.trim() || null, said: form.said.trim() || null, until: form.until || null, document,
    });
  });
  const over = !!held?.until && held.until < m.istanbulDay(new Date());
  const label = 'flex flex-col gap-1 text-sm font-medium';
  const set = (field: keyof typeof form) => (e: { target: { value: string } }) => setForm({ ...form, [field]: e.target.value });
  return (
    <form aria-label={copy.title} className={cardClass} onSubmit={(e) => { e.preventDefault(); if (form.given_by.trim() && !save.isPending) save.mutate(false); }}>
      <h4 className="font-semibold">{copy.title}</h4>
      {held?.until && <p className={over ? 'text-sm font-medium text-danger' : 'text-sm text-muted-foreground'}>{over ? copy.ended : copy.ends(new Date(`${held.until}T12:00:00`).toLocaleDateString(i18n.language, { day: 'numeric', month: 'long', year: 'numeric' }))}</p>}
      <div className="grid gap-3 sm:grid-cols-2">
        <label className={label}>{copy.by}<Input maxLength={500} value={form.given_by} onChange={set('given_by')} /></label>
        <label className={label}>{copy.until}<Input type="date" value={form.until} onChange={set('until')} /></label>
      </div>
      <label className={label}>{copy.scope}<Input maxLength={500} placeholder={copy.scopeHint} value={form.scope} onChange={set('scope')} /></label>
      {(held?.said || form.said) && <label className={label}>{copy.said}<Textarea rows={2} maxLength={500} value={form.said} onChange={set('said')} /></label>}
      <div className="flex flex-wrap items-center gap-3 text-sm">
        {detail.rights_document_url && !paper && <a className="inline-flex items-center gap-1.5 font-medium text-primary underline-offset-2 hover:underline" href={detail.rights_document_url} target="_blank" rel="noreferrer"><FileText aria-hidden="true" className="h-4 w-4" />{copy.open}</a>}
        {paper && <span className="min-w-0 truncate">{paper.name}</span>}
        <label className="inline-flex min-h-9 cursor-pointer items-center gap-1.5 rounded-md border border-border px-3 font-medium hover:bg-surface-muted focus-within:ring-2 focus-within:ring-ring">
          <Paperclip aria-hidden="true" className="h-4 w-4" />{held?.document || paper ? copy.change : copy.attach}
          <input
            type="file" className="sr-only" accept="application/pdf,image/jpeg,image/png,image/webp" aria-label={copy.document}
            onChange={(e) => {
              const file = e.target.files?.[0];
              e.target.value = '';
              if (!file) return;
              const fits = file.size <= MAX_BYTES && /^(application\/pdf|image\/(jpeg|png|webp))$/.test(file.type);
              setWrong(!fits);
              if (fits) setPaper(file);
            }}
          />
        </label>
      </div>
      {wrong && <p role="alert" className="text-sm text-danger">{copy.type}</p>}
      <div className="flex gap-2">
        <Button type="submit" size="sm" loading={save.isPending} disabled={!form.given_by.trim()}>{copy.save}</Button>
        {held && <Button type="button" size="sm" variant="ghost" className="text-danger" disabled={save.isPending} onClick={() => save.mutate(true)}>{copy.clear}</Button>}
      </div>
      <MaterialsError error={save.error} />
    </form>
  );
}
