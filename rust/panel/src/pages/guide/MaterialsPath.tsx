import { useRef, useState } from 'react';
import { useMutation, useQuery } from '@tanstack/react-query';
import { useTranslation } from 'react-i18next';
import { Globe, ImagePlus, Lock, Package } from 'lucide-react';
import * as m from '@/api/materials';
import { isApiError } from '@/api/client';
import { QueryState } from '@/components/QueryState';
import { Button, Spinner, cn } from '@/components/ui';
import { ACCEPT, fileAccepted, streamFile } from '../content/uploads';
import { MaterialPreview, materialLabel, materialsErrorText, useMaterialsKey } from '../materials/MaterialsShared';
import { Choice, type StepProps } from './parts';
import { useGuideWords } from './words';

/**
 * A person's own file into the library, theirs to use as `share` says. A file already there is
 * the one meant: it is taken as it stands, opened up when `share` allows more than it does.
 */
export async function addOwnFile(file: File, share: m.SharePermission): Promise<m.Material> {
  const file_id = await streamFile(file);
  try {
    const { material } = await m.materialAdd({
      request_key: `guide:${file_id}`, file_id, genel: true, origin: { kind: 'real' },
      title: file.name.replace(/\.[^.]+$/, '').slice(0, 120), quality: 'publishable', share,
    });
    return material;
  } catch (e) {
    const known = isApiError(e) && e.details.reason === 'duplicate_material_file' ? e.details.material_id : null;
    if (typeof known !== 'string') throw e;
    const { material } = await m.materialGet(known);
    const closed = !material.share || material.share.permission === 'not_shareable';
    return closed && share !== 'not_shareable' ? m.materialPermission(material.id, material.revision, share) : material;
  }
}

function useLibrary() {
  const key = useMaterialsKey();
  return useQuery({ queryKey: [...key, 'guide'], queryFn: () => m.materialsList() });
}

const PERMITS = [['shareable', Globe], ['product_only', Package], ['not_shareable', Lock]] as const;

export function MaterialsStep({ step, draft, done }: StepProps) {
  const { t } = useTranslation();
  const copy = useGuideWords();
  const library = useLibrary();
  // A picture is closed until the person says where it may go. The one they said to keep to
  // themselves is not asked about again: another is, since nothing may be used yet.
  const asked = library.data?.find((f) => !f.erased_at && f.id !== draft.value('kept'));
  const permit = useMutation({
    mutationFn: (share: m.SharePermission) => m.materialPermission(asked!.id, asked!.revision, share),
    onSuccess: done,
  });
  const added = async () => { draft.set('kept', ''); await done(); };
  if (step === 'upload') return <Drop onAdded={added} />;
  return (
    <QueryState query={library}>
      {asked ? (
        <div className="grid gap-6 sm:grid-cols-[minmax(0,18rem)_minmax(0,1fr)]">
          <Picture material={asked} />
          <div className="flex flex-col gap-3">
            {PERMITS.map(([share, icon]) => (
              <Choice key={share} icon={icon} title={copy.materials[share]} sub={copy.materials[`${share}Sub`]} disabled={permit.isPending}
                onClick={() => (share === 'not_shareable' ? draft.set('kept', asked.id) : permit.mutate(share))} />
            ))}
            {permit.error != null && <p role="alert" className="text-sm text-danger">{materialsErrorText(t, permit.error)}</p>}
          </div>
        </div>
      ) : <Drop onAdded={added} />}
    </QueryState>
  );
}

function Picture({ material }: { material: m.Material }) {
  const { t } = useTranslation();
  return (
    <figure aria-label={materialLabel(t, material)} className="overflow-hidden rounded-2xl border border-border bg-surface-muted [&_img]:h-full [&_img]:w-full [&_img]:object-cover">
      <MaterialPreview material={material} controls />
    </figure>
  );
}

/** The whole area takes the first file: picked, or dropped on it. */
function Drop({ onAdded }: { onAdded: () => Promise<unknown> }) {
  const { t } = useTranslation();
  const copy = useGuideWords();
  const input = useRef<HTMLInputElement>(null);
  const [over, setOver] = useState(false);
  const upload = useMutation({ mutationFn: (file: File) => addOwnFile(file, 'not_shareable'), onSuccess: onAdded });
  const take = (list: FileList | null) => {
    const file = Array.from(list ?? []).find((f) => fileAccepted(f));
    if (file && !upload.isPending) upload.mutate(file);
  };
  return (
    <div className="flex flex-col gap-3">
      <button
        type="button" disabled={upload.isPending} onClick={() => input.current?.click()}
        onDragOver={(e) => { e.preventDefault(); setOver(true); }} onDragLeave={() => setOver(false)}
        onDrop={(e) => { e.preventDefault(); e.stopPropagation(); setOver(false); take(e.dataTransfer.files); }}
        className={cn('flex min-h-64 w-full flex-col items-center justify-center gap-3 rounded-2xl border-2 border-dashed bg-surface p-6 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring', over ? 'border-primary bg-primary-50 dark:bg-primary-950' : 'border-border-strong hover:border-primary')}
      >
        {upload.isPending ? <Spinner className="h-8 w-8" /> : <ImagePlus aria-hidden="true" className="h-10 w-10 text-primary" />}
        <span className="text-h3">{copy.materials.pick}</span>
        <span className="text-sm text-muted-foreground">{copy.materials.drop}</span>
      </button>
      <input ref={input} type="file" accept={ACCEPT} className="hidden" aria-label={copy.materials.pick} onChange={(e) => { take(e.target.files); e.target.value = ''; }} />
      {upload.error != null && <p role="alert" className="text-sm text-danger">{materialsErrorText(t, upload.error)}</p>}
    </div>
  );
}

export function MaterialsResult() {
  const library = useLibrary();
  const file = library.data?.find((f) => !f.erased_at && f.share && f.share.permission !== 'not_shareable');
  return <QueryState query={library}>{file && <div className="max-w-md"><Picture material={file} /></div>}</QueryState>;
}

/** The library's files a content may show, and one more from the computer. */
export function FilePicker({ picked, onPick }: { picked: m.Material[]; onPick: (files: m.Material[]) => void }) {
  const { t } = useTranslation();
  const copy = useGuideWords();
  const input = useRef<HTMLInputElement>(null);
  const library = useLibrary();
  const files = (library.data ?? []).filter((f) => !f.erased_at && f.binding.kind !== 'unfiled' && f.share && f.share.permission !== 'not_shareable' && f.tags.quality === 'publishable').slice(0, 30);
  const shown = [...picked.filter((p) => !files.some((f) => f.id === p.id)), ...files];
  const upload = useMutation({
    mutationFn: (list: File[]) => Promise.all(list.map((file) => addOwnFile(file, 'shareable'))),
    onSuccess: (added) => { onPick([...picked, ...added].slice(0, 10)); void library.refetch(); },
  });
  const toggle = (file: m.Material) => onPick(picked.some((p) => p.id === file.id) ? picked.filter((p) => p.id !== file.id) : [...picked, file].slice(0, 10));
  return (
    <div className="space-y-2">
      <ul aria-label={copy.content.files} className="grid grid-cols-3 gap-3 sm:grid-cols-5">
        <li>
          <button type="button" disabled={upload.isPending} onClick={() => input.current?.click()} className="flex aspect-square w-full flex-col items-center justify-center gap-1 rounded-xl border-2 border-dashed border-border-strong text-sm hover:border-primary focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring">
            {upload.isPending ? <Spinner className="h-5 w-5" /> : <ImagePlus aria-hidden="true" className="h-6 w-6 text-primary" />}
            {copy.content.upload}
          </button>
          <input ref={input} type="file" multiple accept={ACCEPT} className="hidden" aria-label={copy.content.upload} onChange={(e) => { const list = Array.from(e.target.files ?? []).filter((f) => fileAccepted(f)).slice(0, 10); e.target.value = ''; if (list.length) upload.mutate(list); }} />
        </li>
        {shown.map((file) => {
          const on = picked.some((p) => p.id === file.id);
          return (
            <li key={file.id}>
              <button type="button" aria-pressed={on} aria-label={materialLabel(t, file)} onClick={() => toggle(file)} className={cn('block aspect-square w-full overflow-hidden rounded-xl border-2 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring [&_img]:h-full [&_img]:w-full [&_img]:object-cover', on ? 'border-primary ring-2 ring-primary-200 dark:ring-primary-800' : 'border-transparent')}>
                <MaterialPreview material={file} />
              </button>
            </li>
          );
        })}
      </ul>
      {upload.error != null && <p role="alert" className="text-sm text-danger">{materialsErrorText(t, upload.error)}</p>}
    </div>
  );
}
