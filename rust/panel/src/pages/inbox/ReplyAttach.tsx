import { useId, useRef, useState } from 'react';
import { useQuery } from '@tanstack/react-query';
import { useTranslation } from 'react-i18next';
import { FileText, Film, Music, Paperclip, X } from 'lucide-react';
import * as m from '@/api/materials';
import type { Material } from '@/api/materials';
import type { InboxConversationRow } from '@/api/types';
import {
  Dialog,
  DialogContent,
  DialogTitle,
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuTrigger,
  IconButton,
  LoadMore,
} from '@/components/ui';
import { useMaterials } from '../materials/useMaterials';
import { acceptAttr, channelFiles, localRefusal, sendType, sizeText, webpAs, type LocalRefusal } from './sendFiles';

/** A file a reply carries: one from the computer (uploaded on send) or a library material. */
export type ReplyFile =
  | { kind: 'file'; file: File; mime: string; preview?: string; sticker?: boolean }
  | { kind: 'material'; material: Material };

/** A library material the server would send on a channel of `table`: live, shared, of a type it takes. */
const sendable = (table: NonNullable<ReturnType<typeof channelFiles>>, x: Material) =>
  !x.erased_at && table.accepts.some((a) => a.mime === x.mime) && !!x.share && x.share.permission !== 'not_shareable';

/** The mime type a reply file goes as. */
export const fileMime = (f: ReplyFile) => (f.kind === 'file' ? f.mime : f.material.mime);

/**
 * The reply box's attach control for a channel of kind `channel`: files from the computer, or the
 * library's materials, of what the channel takes (one on a chat channel, a few in an email). A
 * file whose type or size the channel does not take is refused here, before it is uploaded, with
 * why; each chosen file is shown with a way to drop it. Where the provider takes no file in this
 * very conversation (`refused`, the server's `files_refused`: TikTok's regional limit on images),
 * the control is off and says why; the text still goes.
 */
export function ReplyAttach({
  channel,
  value,
  onChange,
  disabled,
  refused,
}: {
  channel: string;
  value: ReplyFile[];
  onChange: (files: ReplyFile[]) => void;
  disabled?: boolean;
  refused?: InboxConversationRow['files_refused'] | null;
}) {
  const { t } = useTranslation();
  const why = useId();
  const input = useRef<HTMLInputElement>(null);
  const [library, setLibrary] = useState(false);
  const [refusal, setRefusal] = useState<
    LocalRefusal | { why: 'count'; count: number } | { why: 'total'; max: string } | { why: 'sticker' } | null
  >(null);
  const table = channelFiles(channel);
  if (!table) return <span />;
  const full = value.length >= table.count;
  const add = (picked: ReplyFile[]) => {
    const next = [...value, ...picked];
    if (next.length > table.count) return setRefusal({ why: 'count', count: table.count });
    const total = next.reduce((n, f) => n + (f.kind === 'file' ? f.file.size : 0), 0);
    if (table.total && total > table.total) return setRefusal({ why: 'total', max: sizeText(table.total) });
    setRefusal(null);
    onChange(next);
  };
  return (
    <div className="flex min-w-0 flex-wrap items-center gap-2">
      <input
        ref={input}
        type="file"
        multiple={table.count > 1}
        accept={acceptAttr(table)}
        className="hidden"
        data-testid="reply-file"
        onChange={async (e) => {
          const files = [...(e.target.files ?? [])];
          e.target.value = '';
          if (!files.length) return;
          for (const file of files) {
            const why = localRefusal(table, file);
            if (why) return setRefusal(why);
          }
          const picked: ReplyFile[] = [];
          for (const file of files) {
            const mime = sendType(file);
            // On WhatsApp a WebP of 512 × 512 is a sticker; an animated one of another size cannot go.
            const as = channel === 'whatsapp_cloud' && mime === 'image/webp' ? await webpAs(file) : 'image';
            if (as === null) return setRefusal({ why: 'sticker' });
            picked.push({
              kind: 'file',
              file,
              mime,
              sticker: as === 'sticker',
              preview: mime.startsWith('image/') && typeof URL.createObjectURL === 'function' ? URL.createObjectURL(file) : undefined,
            });
          }
          add(picked);
        }}
      />
      {value.map((f, i) => (
        <span
          key={f.kind === 'file' ? `${f.file.name}:${i}` : f.material.id}
          className="flex max-w-full items-center gap-1.5 rounded-md border border-border bg-surface px-1.5 py-1"
          data-testid="reply-attached"
        >
          <Thumb file={f} />
          <span className="min-w-0 truncate text-xs">
            {f.kind === 'file' ? `${f.file.name} · ${sizeText(f.file.size)}` : f.material.title || t('inbox.media.file')}
          </span>
          <IconButton
            type="button"
            size="sm"
            variant="ghost"
            aria-label={t('inbox.media.remove')}
            onClick={() => {
              setRefusal(null);
              onChange(value.filter((_, j) => j !== i));
            }}
            disabled={disabled}
          >
            <X className="h-4 w-4" />
          </IconButton>
        </span>
      ))}
      {refused && (
        <>
          <IconButton
            type="button"
            size="sm"
            variant="ghost"
            aria-label={t('inbox.media.attach')}
            aria-describedby={why}
            title={t(`inbox.media.filesRefused.${refused}`)}
            disabled
          >
            <Paperclip className="h-4 w-4" />
          </IconButton>
          <span id={why} className="text-xs text-muted-foreground">
            {t(`inbox.media.filesRefused.${refused}`)}
          </span>
        </>
      )}
      {!full && !refused && (
        <DropdownMenu>
          <DropdownMenuTrigger asChild>
            <IconButton type="button" size="sm" variant="ghost" aria-label={t('inbox.media.attach')} disabled={disabled}>
              <Paperclip className="h-4 w-4" />
            </IconButton>
          </DropdownMenuTrigger>
          <DropdownMenuContent align="start">
            <DropdownMenuItem onSelect={() => input.current?.click()}>{t('inbox.media.fromComputer')}</DropdownMenuItem>
            <DropdownMenuItem onSelect={() => setLibrary(true)}>{t('inbox.media.fromLibrary')}</DropdownMenuItem>
          </DropdownMenuContent>
        </DropdownMenu>
      )}
      {refusal && (
        <span className="text-xs text-danger" role="alert">
          {refusal.why === 'type'
            ? t('inbox.media.local.type', { types: refusal.types })
            : refusal.why === 'size'
              ? t('inbox.media.local.size', { max: refusal.max })
              : refusal.why === 'count'
                ? t('inbox.media.local.count', { count: refusal.count })
                : refusal.why === 'sticker'
                  ? t('inbox.media.local.sticker')
                  : t('inbox.media.local.total', { max: refusal.max })}
        </span>
      )}
      <Dialog open={library} onOpenChange={setLibrary}>
        <DialogContent className="max-w-2xl">
          <DialogTitle>{t('inbox.media.fromLibrary')}</DialogTitle>
          {library && (
            <LibraryPicker
              accepts={(x) => sendable(table, x) && !value.some((f) => f.kind === 'material' && f.material.id === x.id)}
              onPick={(material) => {
                add([{ kind: 'material', material }]);
                setLibrary(false);
              }}
            />
          )}
        </DialogContent>
      </Dialog>
    </div>
  );
}

/** A chosen file, small: an image's preview, else its kind's sign. */
function Thumb({ file }: { file: ReplyFile }) {
  const { t } = useTranslation();
  const mime = fileMime(file);
  if (file.kind === 'file' && file.preview)
    return <img src={file.preview} alt={t('inbox.media.attached')} className="h-10 w-10 shrink-0 rounded object-cover" />;
  if (file.kind === 'material' && mime.startsWith('image/'))
    return <MaterialThumb material={file.material} className="h-10 w-10 shrink-0" />;
  const Icon = mime.startsWith('video/') ? Film : mime.startsWith('audio/') ? Music : FileText;
  return <Icon className="h-5 w-5 shrink-0 text-muted-foreground" aria-label={t('inbox.media.attached')} />;
}

function LibraryPicker({ accepts, onPick }: { accepts: (material: Material) => boolean; onPick: (material: Material) => void }) {
  const { t } = useTranslation();
  const list = useMaterials({ state: 'shared' });
  const items = list.files.filter(accepts);
  if (list.isPending) return <p className="text-sm text-muted-foreground">…</p>;
  if (!items.length && !list.hasNextPage) return <p className="text-sm text-muted-foreground">{t('inbox.media.noMaterials')}</p>;
  return (<>
    <ul className="grid max-h-[60dvh] grid-cols-3 gap-2 overflow-y-auto sm:grid-cols-4">
      {items.map((x) => (
        <li key={x.id}>
          <button
            type="button"
            onClick={() => onPick(x)}
            aria-label={x.title || t('inbox.media.photo')}
            className="block w-full overflow-hidden rounded-md border border-border focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
          >
            {x.mime.startsWith('image/') ? (
              <MaterialThumb material={x} className="h-24 w-full" />
            ) : (
              <span className="flex h-24 w-full items-center justify-center gap-1.5 bg-surface-muted text-xs text-muted-foreground">
                <Film className="h-4 w-4" aria-hidden="true" />
                {t('inbox.media.video')}
              </span>
            )}
          </button>
        </li>
      ))}
    </ul>
    <LoadMore query={list} shown={list.files.length} total={list.total} />
  </>);
}

function MaterialThumb({ material, className }: { material: Material; className: string }) {
  const { t } = useTranslation();
  const preview = useQuery({
    queryKey: ['inbox-attach-preview', material.id],
    queryFn: () => m.materialPreview(material.id),
    staleTime: 5 * 60_000,
    retry: false,
  });
  return preview.data?.url ? (
    <img src={preview.data.url} alt={material.title || t('inbox.media.photo')} className={`${className} rounded object-cover`} />
  ) : (
    <span className={`${className} block rounded bg-surface-muted`} aria-hidden="true" />
  );
}
