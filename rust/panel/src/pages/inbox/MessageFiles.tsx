import { useEffect, useRef, useState, type SyntheticEvent } from 'react';
import { useMutation, useQuery } from '@tanstack/react-query';
import { useTranslation } from 'react-i18next';
import type { TFunction } from 'i18next';
import {
  AtSign,
  CircleSlash,
  Clapperboard,
  FileText,
  FileX,
  ImageOff,
  Link as LinkIcon,
  Mic,
  MicOff,
  Play,
  Reply,
  Share2,
  VideoOff,
  type LucideIcon,
} from 'lucide-react';
import * as api from '@/api/inbox';
import type { InboxAttachment, InboxMessage } from '@/api/types';
import { Dialog, DialogContent, DialogTitle } from '@/components/ui';

/*
 * A chat message's stored text starts with a marker line when it carries a file or content the
 * channel sends without words: `[image]`, `[document: teklif.pdf]`, `[story mention]`, … (English,
 * stored as data). The caption or the customer's text follows on the next line. The thread never
 * shows the raw marker: the file itself stands for a file marker, a quiet localised label for the
 * rest.
 */

type FileMarker = 'image' | 'video' | 'audio' | 'sticker' | 'document';
type ContentMarker = 'story mention' | 'story reply' | 'shared post' | 'reel' | 'link' | 'unsupported';
export interface Marker {
  name: FileMarker | ContentMarker;
  title: string | null;
}

const FILE_MARKERS: ReadonlySet<string> = new Set<FileMarker>(['image', 'video', 'audio', 'sticker', 'document']);
/** Markers that may carry `: <title>`; any other marker with a title is not a marker. */
const TITLED: ReadonlySet<string> = new Set(['document', 'shared post', 'reel', 'link']);
const MARKER_LINE =
  /^\[(image|video|audio|sticker|document|story mention|story reply|shared post|reel|link|unsupported)(?::\s*(.*))?\]$/;

/** The marker on the first line of `body`, if it is one, and the text after that line. */
export function readMarker(body: string): { marker: Marker | null; rest: string } {
  const end = body.indexOf('\n');
  const first = (end === -1 ? body : body.slice(0, end)).trimEnd();
  const found = MARKER_LINE.exec(first);
  if (!found) return { marker: null, rest: body };
  const name = found[1] as Marker['name'];
  const title = found[2]?.trim() || null;
  if (found[2] !== undefined && !TITLED.has(name)) return { marker: null, rest: body };
  return { marker: { name, title }, rest: end === -1 ? '' : body.slice(end + 1) };
}

/** A message's text as the thread shows it: without its marker line, which is shown otherwise. */
export function shownBody(message: InboxMessage): string {
  return readMarker(message.body).rest;
}

const MARKER_KEY = {
  'story mention': 'storyMention',
  'story reply': 'storyReply',
  'shared post': 'sharedPost',
  reel: 'reel',
  link: 'link',
  unsupported: 'unsupported',
} as const;

const MARKER_ICON: Record<Marker['name'], LucideIcon> = {
  image: ImageOff,
  video: VideoOff,
  audio: MicOff,
  sticker: ImageOff,
  document: FileX,
  'story mention': AtSign,
  'story reply': Reply,
  'shared post': Share2,
  reel: Clapperboard,
  link: LinkIcon,
  unsupported: CircleSlash,
};

function markerText(t: TFunction, marker: Marker, direction: InboxMessage['direction']): string {
  // A story mention is the customer's on an inbound message, the business's own (echoed from its
  // Instagram app) on an outbound one. "Hikâyeye yanıt" reads true either way.
  if (marker.name === 'story mention' && direction === 'outbound') return t('inbox.marker.storyMentionOwn');
  if (FILE_MARKERS.has(marker.name)) {
    const what =
      marker.name === 'document' && marker.title
        ? t('inbox.marker.documentTitled', { title: marker.title })
        : t(`inbox.marker.${marker.name as FileMarker}`);
    return t('inbox.marker.noFile', { what });
  }
  const key = MARKER_KEY[marker.name as ContentMarker];
  if (marker.title && (key === 'sharedPost' || key === 'reel' || key === 'link')) {
    return t(`inbox.marker.${key}Titled`, { title: marker.title });
  }
  return t(`inbox.marker.${key}`);
}

/**
 * The words of a message in the thread: a quiet label where the marker line says what came (a
 * story mention, a shared post, a file that was not kept, …), then the text. A message with
 * neither words nor files says that its content cannot be shown rather than stay an empty bubble.
 */
export function MessageText({ message }: { message: InboxMessage }) {
  const { t } = useTranslation();
  const hasFiles = !!message.attachments?.length;
  const { marker, rest } = readMarker(message.body);
  let label: Marker | null = null;
  if (marker && !(FILE_MARKERS.has(marker.name) && hasFiles)) label = marker;
  else if (!marker && !hasFiles && !message.body.trim()) label = { name: 'unsupported', title: null };
  const Icon = label ? MARKER_ICON[label.name] : null;
  return (
    <>
      {label && Icon && (
        <p className="my-1.5 flex items-center gap-1.5 text-xs text-muted-foreground [overflow-wrap:anywhere]">
          <Icon className="h-3.5 w-3.5 shrink-0" aria-hidden="true" />
          <span>{markerText(t, label, message.direction)}</span>
        </p>
      )}
      {rest.trim() !== '' && (
        <p className="my-1.5 whitespace-pre-wrap text-sm leading-6 [overflow-wrap:anywhere]">{rest}</p>
      )}
    </>
  );
}

/** Whether the file is there to open. */
const kept = (file: InboxAttachment) =>
  file.file_id !== null && (file.state === 'stored' || file.state === 'attached' || file.state === 'staged');

/**
 * The files a message carries, at its place in the thread, inbound or outbound alike: pictures
 * (photos, GIFs, a sticker small and unframed) as thumbnails in a compact grid that open larger,
 * then the rest stacked: a voice message or other audio and a video as players that ask for their
 * address only when played, anything else as its name to download, and a file that is not there
 * as a plain line saying why.
 */
export function MessageFiles({ message }: { message: InboxMessage }) {
  const files = message.attachments ?? [];
  if (!files.length) return null;
  // The marker names the first file: a sticker arrives as an image the marker calls a sticker.
  const stickerIndex = readMarker(message.body).marker?.name === 'sticker' ? files[0]?.index : undefined;
  const pictures = files.filter((file) => kept(file) && file.kind === 'image');
  const others = files.filter((file) => !(kept(file) && file.kind === 'image'));
  return (
    <div className="my-1.5 flex min-w-0 flex-col gap-2">
      {pictures.length > 0 && (
        <div className={pictures.length > 1 ? 'grid w-fit max-w-full grid-cols-3 gap-1.5' : 'flex'}>
          {pictures.map((file) => (
            <Photo
              key={file.index}
              messageId={message.id}
              file={file}
              sticker={file.index === stickerIndex}
              compact={pictures.length > 1}
            />
          ))}
        </div>
      )}
      {others.map((file) =>
        !kept(file) ? (
          <Unavailable key={file.index} file={file} />
        ) : file.kind === 'audio' || file.kind === 'video' ? (
          <Playable key={file.index} messageId={message.id} file={file} />
        ) : (
          <Download key={file.index} messageId={message.id} file={file} />
        ),
      )}
    </div>
  );
}

function Photo({
  messageId,
  file,
  sticker,
  compact,
}: {
  messageId: string;
  file: InboxAttachment;
  sticker: boolean;
  compact: boolean;
}) {
  const { t } = useTranslation();
  const [open, setOpen] = useState(false);
  const [broken, setBroken] = useState(false);
  const media = useQuery({
    queryKey: ['inbox-media', messageId, file.index],
    queryFn: () => api.messageMedia(messageId, file.index),
    // The address lives ten minutes: asked again before it ends.
    staleTime: 5 * 60_000,
    gcTime: 8 * 60_000,
    retry: false,
  });
  const url = media.data?.url;
  if (media.isError || broken) return <Unavailable file={file} />;
  const gif = file.mime === 'image/gif';
  const name = sticker ? t('inbox.media.sticker') : gif ? t('inbox.media.gif') : t('inbox.media.photo');
  const enlarge = sticker ? t('inbox.media.enlargeSticker') : gif ? t('inbox.media.enlargeGif') : t('inbox.media.enlarge');
  const frame = sticker
    ? 'rounded-md'
    : 'overflow-hidden rounded-md border border-border bg-surface-muted';
  const size = sticker
    ? 'h-24 w-24 object-contain'
    : compact
      ? 'h-24 w-24 object-cover'
      : 'h-32 w-auto max-w-[12rem] object-cover';
  return (
    <>
      <button
        type="button"
        onClick={() => setOpen(true)}
        disabled={!url}
        aria-label={enlarge}
        className={`block ${frame} focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring`}
      >
        {url ? (
          <img
            src={url}
            alt={name}
            width={file.width ?? undefined}
            height={file.height ?? undefined}
            onError={() => setBroken(true)}
            className={size}
          />
        ) : (
          <span className={`block ${sticker || compact ? 'h-24 w-24' : 'h-32 w-32'}`} aria-hidden="true" />
        )}
      </button>
      {url && (
        <Dialog open={open} onOpenChange={setOpen}>
          <DialogContent className="max-w-3xl">
            <DialogTitle className="sr-only">{name}</DialogTitle>
            <img src={url} alt={name} className="max-h-[80dvh] w-full rounded-md object-contain" />
          </DialogContent>
        </Dialog>
      )}
    </>
  );
}

/** A playable file's address and when it ends. */
interface Address {
  url: string;
  ends: number;
}

/** Ask again this long before the address ends, so a seek does not race it. */
const MARGIN_MS = 20_000;
/** When the answer gives no end: the address lives ten minutes. */
const LIFETIME_MS = 10 * 60_000;

/** Whether everything the element would play is already in hand (no request left to make). */
function allBuffered(el: HTMLMediaElement): boolean {
  const { buffered, duration } = el;
  if (!buffered || !Number.isFinite(duration) || buffered.length !== 1) return false;
  return buffered.start(0) <= 0.1 && buffered.end(0) >= duration - 0.1;
}

/**
 * A voice message, other audio or a video, played in its place with the browser's own controls.
 * Nothing is asked for until the person presses play: then the address is asked for (the server
 * records the open) and playback starts. The address lives ten minutes. When it has ended, or
 * the browser's request for more of the file is refused, the address is asked for again and
 * playback goes on from where it was; a fresh address that fails before anything plays shows the
 * file as unavailable instead of asking in a loop.
 */
function Playable({ messageId, file }: { messageId: string; file: InboxAttachment }) {
  const { t } = useTranslation();
  const video = file.kind === 'video';
  const ref = useRef<HTMLMediaElement | null>(null);
  const [address, setAddress] = useState<Address | null>(null);
  const [gone, setGone] = useState<InboxAttachment | null>(null);
  /** Where to go on from once the next address is in: position and whether to play. */
  const resume = useRef<{ at: number; play: boolean } | null>(null);
  /** The address something has played on: a failure on any other is the file's, not the address's. */
  const playedOn = useRef<string | null>(null);
  const ask = useMutation({
    mutationFn: () => api.messageMedia(messageId, file.index),
    onSuccess: (out) => {
      if (!out.url) {
        setGone(out);
        return;
      }
      const ends = out.expires_at ? Date.parse(out.expires_at) : NaN;
      setAddress({ url: out.url, ends: Number.isFinite(ends) ? ends : Date.now() + LIFETIME_MS });
    },
  });
  const askAgain = (play: boolean) => {
    if (ask.isPending) return;
    resume.current = { at: ref.current?.currentTime ?? 0, play };
    ask.mutate();
  };

  // A new address: start (or go on) playing, as the person asked.
  useEffect(() => {
    const el = ref.current;
    const next = resume.current;
    if (!el || !address || !next) return;
    // The play button the person pressed is gone: keep the keyboard on the player that replaced it.
    if (!document.activeElement || document.activeElement === document.body) el.focus();
    // The same address again leaves `src` as it was: start the element over on it.
    if (el.error) el.load();
    if (next.play) {
      // Played on the person's press; a browser that still refuses leaves its controls to press.
      el.play()?.catch(() => {});
    }
  }, [address]);

  if (ask.isError || gone) return <Unavailable file={gone ?? file} />;

  const name = file.filename || (video ? t('inbox.media.video') : t('inbox.media.voice'));
  const playLabel = file.filename
    ? t('inbox.media.play', { name: file.filename })
    : video
      ? t('inbox.media.playVideo')
      : t('inbox.media.playVoice');

  if (!address) {
    const Icon = video ? Clapperboard : Mic;
    return (
      <button
        type="button"
        onClick={() => {
          resume.current = { at: 0, play: true };
          ask.mutate();
        }}
        disabled={ask.isPending}
        aria-busy={ask.isPending || undefined}
        aria-label={playLabel}
        className={
          video
            ? 'relative flex h-32 w-56 max-w-full items-center justify-center rounded-md border border-border bg-surface-muted text-muted-foreground hover:bg-muted focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring disabled:opacity-60'
            : 'flex w-64 max-w-full items-center gap-2 rounded-full border border-border bg-surface px-2 py-1 text-xs hover:bg-surface-muted focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring disabled:opacity-60'
        }
      >
        {video ? (
          <>
            <span className="flex h-10 w-10 items-center justify-center rounded-full bg-surface text-foreground shadow-sm">
              <Play className="h-4 w-4 translate-x-px" aria-hidden="true" />
            </span>
            <span className="absolute bottom-1.5 start-2 flex items-center gap-1 text-caption">
              <Icon className="h-3.5 w-3.5" aria-hidden="true" />
              <span className="max-w-[12rem] truncate">{name}</span>
            </span>
          </>
        ) : (
          <>
            <span className="flex h-7 w-7 shrink-0 items-center justify-center rounded-full bg-muted text-foreground">
              <Play className="h-3.5 w-3.5 translate-x-px" aria-hidden="true" />
            </span>
            <Icon className="h-4 w-4 shrink-0 text-muted-foreground" aria-hidden="true" />
            <span className="truncate">{name}</span>
          </>
        )}
      </button>
    );
  }

  const handlers = {
    src: address.url,
    controls: true,
    preload: 'none' as const,
    'aria-label': name,
    onLoadedMetadata: (e: SyntheticEvent<HTMLMediaElement>) => {
      const at = resume.current?.at ?? 0;
      resume.current = null;
      if (at > 0) e.currentTarget.currentTime = at;
    },
    onPlaying: () => {
      playedOn.current = address.url;
    },
    onPlay: (e: SyntheticEvent<HTMLMediaElement>) => {
      // Pressed play again after the address ended: ask for a new one unless nothing is left to fetch.
      const el = e.currentTarget;
      if (Date.now() >= address.ends - MARGIN_MS && !allBuffered(el)) {
        el.pause();
        askAgain(true);
      }
    },
    onError: (e: SyntheticEvent<HTMLMediaElement>) => {
      const el = e.currentTarget;
      if (el.error?.code === 1 /* MEDIA_ERR_ABORTED: the person or a new address stopped it */) return;
      if (playedOn.current !== address.url) {
        // Failed before anything played on this address (a fresh one, too): the file itself
        // cannot be played here, so say so rather than ask again in a loop.
        setGone({ ...file, state: 'failed', reason: 'unavailable' });
        return;
      }
      // It played, then a later request for more of it was refused: the address has ended.
      askAgain(!el.paused || resume.current?.play === true);
    },
  };

  return video ? (
    <video
      ref={(el) => {
        ref.current = el;
      }}
      {...handlers}
      playsInline
      className="block max-h-72 w-64 max-w-full rounded-md bg-black object-contain"
    />
  ) : (
    <div className="flex w-72 max-w-full items-center gap-2">
      <Mic className="h-4 w-4 shrink-0 text-muted-foreground" aria-hidden="true" />
      <audio
        ref={(el) => {
          ref.current = el;
        }}
        {...handlers}
        className="h-9 min-w-0 flex-1"
      />
    </div>
  );
}

function Download({ messageId, file }: { messageId: string; file: InboxAttachment }) {
  const { t } = useTranslation();
  const name = file.filename || t('inbox.media.file');
  // Asked for on click only: the address is a download of its own, served as one.
  const open = useMutation({
    mutationFn: () => api.messageMedia(messageId, file.index),
    onSuccess: (out) => {
      if (out.url) window.location.assign(out.url);
    },
  });
  if (open.isError) return <Unavailable file={file} />;
  return (
    <button
      type="button"
      onClick={() => open.mutate()}
      disabled={open.isPending}
      aria-label={t('inbox.media.download', { name })}
      className="flex w-fit max-w-full items-center gap-1.5 rounded-md border border-border bg-surface px-2 py-1 text-xs hover:bg-surface-muted focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
    >
      <FileText className="h-4 w-4 shrink-0 text-muted-foreground" aria-hidden="true" />
      <span className="truncate">{name}</span>
    </button>
  );
}

const UNAVAILABLE_ICON: Record<InboxAttachment['kind'], LucideIcon> = {
  image: ImageOff,
  audio: MicOff,
  video: VideoOff,
  document: FileX,
  file: FileX,
};

function Unavailable({ file }: { file: InboxAttachment }) {
  const { t } = useTranslation();
  const why =
    file.state === 'pending'
      ? t('inbox.media.pending')
      : t(`inbox.media.reason.${file.reason ?? 'unavailable'}`, { defaultValue: t('inbox.media.unavailable') });
  // A photo's or a document's line reads as before; a voice message or a video says what it was.
  const what =
    file.filename ||
    (file.kind === 'audio' ? t('inbox.media.voice') : file.kind === 'video' ? t('inbox.media.video') : '');
  const Icon = UNAVAILABLE_ICON[file.kind] ?? FileX;
  return (
    <span className="flex w-fit max-w-full items-center gap-1.5 rounded-md bg-muted px-2 py-1 text-xs text-muted-foreground">
      <Icon className="h-4 w-4 shrink-0" aria-hidden="true" />
      {what ? `${what} · ${why}` : why}
    </span>
  );
}
