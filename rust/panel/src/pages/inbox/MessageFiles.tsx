import { useEffect, useRef, useState, type SyntheticEvent } from 'react';
import { useMutation, useQuery } from '@tanstack/react-query';
import { useTranslation } from 'react-i18next';
import type { TFunction } from 'i18next';
import {
  AtSign,
  CircleSlash,
  Clapperboard,
  ClipboardList,
  Contact,
  Eye,
  FileText,
  Forward,
  FileX,
  ImageOff,
  Link as LinkIcon,
  MailWarning,
  MapPin,
  Mic,
  MicOff,
  Play,
  Reply,
  Share2,
  ShoppingBag,
  SmilePlus,
  Trash2,
  VideoOff,
  type LucideIcon,
} from 'lucide-react';
import * as api from '@/api/inbox';
import { isApiError } from '@/api/client';
import type { InboxAttachment, InboxMessage } from '@/api/types';
import { Dialog, DialogContent, DialogTitle } from '@/components/ui';
import { MailText } from './MailText';

/*
 * A chat message's stored text starts with a marker line when it carries a file or content the
 * channel sends without words: `[image]`, `[document: teklif.pdf]`, `[story mention]`,
 * `[shared story]`, `[location: Atölye]`, `[reaction: 👍]`, … (English, stored as data). The caption or the
 * customer's text follows on the next line. The thread never shows the raw marker: the file itself
 * stands for a file marker, a quiet localised label for the rest. An email too large to read in
 * full starts with `[email too large]`, the text that could be read after it.
 */

type FileMarker = 'image' | 'video' | 'audio' | 'sticker' | 'document';
type ContentMarker =
  | 'story mention'
  | 'story reply'
  | 'shared story'
  | 'shared post'
  | 'reel'
  | 'link'
  | 'unsupported'
  | 'location'
  | 'contact'
  | 'reaction'
  | 'order'
  | 'form reply'
  | 'deleted'
  | 'email too large';
export interface Marker {
  name: FileMarker | ContentMarker;
  title: string | null;
}

const FILE_MARKERS: ReadonlySet<string> = new Set<FileMarker>(['image', 'video', 'audio', 'sticker', 'document']);
/** Markers that may carry `: <title>`; any other marker with a title is not a marker. */
const TITLED: ReadonlySet<string> = new Set(['document', 'shared post', 'reel', 'link', 'location', 'contact', 'reaction']);
const MARKER_LINE =
  /^\[(image|video|audio|sticker|document|story mention|story reply|shared story|shared post|reel|link|unsupported|location|contact|reaction|order|form reply|deleted|email too large)(?::\s*(.*))?\]$/;

/** The marker on the first line of `body`, if it is one, and the text after that line. */
export function readMarker(body: string): { marker: Marker | null; rest: string } {
  const end = body.indexOf('\n');
  const first = (end === -1 ? body : body.slice(0, end)).trimEnd();
  const found = MARKER_LINE.exec(first);
  if (!found) return { marker: null, rest: body };
  const name = found[1] as Marker['name'];
  const title = found[2]?.trim() || null;
  if (found[2] !== undefined && !TITLED.has(name)) return { marker: null, rest: body };
  // A reaction names its emoji; a deleted message says nothing more.
  if (name === 'reaction' && !title) return { marker: null, rest: body };
  return { marker: { name, title }, rest: end === -1 ? '' : body.slice(end + 1) };
}

const MARKER_KEY = {
  'story mention': 'storyMention',
  'story reply': 'storyReply',
  'shared story': 'sharedStory',
  'shared post': 'sharedPost',
  reel: 'reel',
  link: 'link',
  unsupported: 'unsupported',
  location: 'location',
  contact: 'contact',
  reaction: 'reaction',
  order: 'order',
  'form reply': 'formReply',
  deleted: 'deleted',
  'email too large': 'emailTooLarge',
} as const;

const MARKER_ICON: Record<Marker['name'], LucideIcon> = {
  image: ImageOff,
  video: VideoOff,
  audio: MicOff,
  sticker: ImageOff,
  document: FileX,
  'story mention': AtSign,
  'story reply': Reply,
  'shared story': Forward,
  'shared post': Share2,
  reel: Clapperboard,
  link: LinkIcon,
  unsupported: CircleSlash,
  location: MapPin,
  contact: Contact,
  reaction: SmilePlus,
  order: ShoppingBag,
  'form reply': ClipboardList,
  deleted: Trash2,
  'email too large': MailWarning,
};

function markerText(t: TFunction, marker: Marker, direction: InboxMessage['direction']): string {
  // A story mention is the customer's on an inbound message, the business's own (echoed from its
  // Instagram app) on an outbound one; so is a story shared in the chat. "Hikâyeye yanıt" reads
  // true either way. A reaction and a deletion say who did it the same way.
  const own = direction === 'outbound';
  if (marker.name === 'story mention' && own) return t('inbox.marker.storyMentionOwn');
  if (marker.name === 'shared story' && own) return t('inbox.marker.sharedStoryOwn');
  if (marker.name === 'deleted') return t(own ? 'inbox.marker.deletedOwn' : 'inbox.marker.deleted');
  if (marker.name === 'reaction') {
    return t(own ? 'inbox.marker.reactionOwn' : 'inbox.marker.reaction', { emoji: marker.title ?? '' });
  }
  if (FILE_MARKERS.has(marker.name)) {
    const what =
      marker.name === 'document' && marker.title
        ? t('inbox.marker.documentTitled', { title: marker.title })
        : t(`inbox.marker.${marker.name as FileMarker}`);
    return t('inbox.marker.noFile', { what });
  }
  const key = MARKER_KEY[marker.name as ContentMarker];
  if (marker.title && (key === 'sharedPost' || key === 'reel' || key === 'link' || key === 'location' || key === 'contact')) {
    return t(`inbox.marker.${key}Titled`, { title: marker.title });
  }
  return t(`inbox.marker.${key}`);
}

/**
 * A list row's one line for a conversation's latest message (the `preview` of
 * inbox.conversations.list): its marker worded as the thread words it, a file by what it is
 * ("Fotoğraf", never `[image]`), then the words in it. A first line that only looks like a marker
 * stays as written.
 */
export function previewLine(
  t: TFunction,
  preview: { marker?: string | null; text: string; direction: InboxMessage['direction'] },
): string {
  const marker = preview.marker ? readMarker(preview.marker).marker : null;
  if (!marker) return [preview.marker, preview.text].filter(Boolean).join(' ');
  const label = FILE_MARKERS.has(marker.name)
    ? marker.name === 'document' && marker.title
      ? t('inbox.marker.documentTitled', { title: marker.title })
      : t(`inbox.marker.${marker.name as FileMarker}`)
    : markerText(t, marker, preview.direction);
  return preview.text ? `${label} · ${preview.text}` : label;
}

/** A place's coordinates as the server stores them: `<latitude>, <longitude>`, plain decimals. */
const COORDINATES = /^(-?\d{1,2}(?:\.\d+)?), (-?\d{1,3}(?:\.\d+)?)$/;

/**
 * Where a map shows `lat`, `lng`: OpenStreetMap's own page, with a marker (no account, no key, no
 * tracking parameters; the coordinates are the only thing in it).
 */
export function mapUrl(lat: string, lng: string): string {
  const q = `mlat=${encodeURIComponent(lat)}&mlon=${encodeURIComponent(lng)}`;
  return `https://www.openstreetmap.org/?${q}#map=16/${encodeURIComponent(lat)}/${encodeURIComponent(lng)}`;
}

/**
 * The page address a shared reel's or post's marker may carry on the next line, exactly as the
 * server writes one: `https://`, one of Instagram's or Facebook's own hosts, a path of plain URL
 * characters (perhaps none), no query, no fragment, at most 200 characters. Nothing else stored in
 * a message is ever shown as a link.
 */
const SHARED_ADDRESS =
  /^https:\/\/(?:www\.instagram\.com|instagram\.com|www\.facebook\.com|facebook\.com|fb\.watch)(?:\/[A-Za-z0-9\-._~\/%]*)?$/;

/** `line` when it is a shared reel's or post's page address ([`SHARED_ADDRESS`]); else `null`. */
export function sharedAddress(line: string): string | null {
  return line.length <= 200 && SHARED_ADDRESS.test(line) ? line : null;
}

/** A shared reel's or post's text: its page address (when it is one) as a link, then the rest. */
function SharedText({ rest }: { rest: string }) {
  const { t } = useTranslation();
  const end = rest.indexOf('\n');
  const first = end === -1 ? rest : rest.slice(0, end);
  const address = sharedAddress(first);
  const text = address ? (end === -1 ? '' : rest.slice(end + 1)) : rest;
  return (
    <>
      {address && (
        <p className="my-1.5 text-sm">
          <a
            href={address}
            target="_blank"
            rel="noopener noreferrer"
            className="inline-flex items-center gap-1 text-primary underline underline-offset-2 hover:no-underline focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
          >
            <LinkIcon className="h-3.5 w-3.5 shrink-0" aria-hidden="true" />
            {t('inbox.marker.openShared')}
          </a>
        </p>
      )}
      {text.trim() !== '' && (
        <p className="my-1.5 whitespace-pre-wrap text-sm leading-6 [overflow-wrap:anywhere]">{text}</p>
      )}
    </>
  );
}

/** A place's text (its address) and its coordinates as a link that opens a map in a new tab. */
function PlaceText({ rest, place }: { rest: string; place: string }) {
  const { t } = useTranslation();
  const lines = rest.split('\n');
  const last = lines[lines.length - 1]?.trim() ?? '';
  const found = COORDINATES.exec(last);
  const lat = found ? Number(found[1]) : NaN;
  const lng = found ? Number(found[2]) : NaN;
  const valid = !!found && Math.abs(lat) <= 90 && Math.abs(lng) <= 180;
  const text = (valid ? lines.slice(0, -1) : lines).join('\n').trim();
  return (
    <>
      {text !== '' && <p className="my-1.5 whitespace-pre-wrap text-sm leading-6 [overflow-wrap:anywhere]">{text}</p>}
      {valid && found && (
        <p className="my-1.5 text-sm">
          <a
            href={mapUrl(found[1]!, found[2]!)}
            target="_blank"
            rel="noopener noreferrer"
            aria-label={t('inbox.marker.openMap', { place: place || last })}
            className="inline-flex items-center gap-1 text-primary underline underline-offset-2 hover:no-underline focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
          >
            <MapPin className="h-3.5 w-3.5 shrink-0" aria-hidden="true" />
            {last}
          </a>
        </p>
      )}
    </>
  );
}

const GONE = new Set<InboxMessage['status']>(['received', 'sent', 'delivered']);

/**
 * The words of a message in the thread: a quiet label where the marker line says what came (a
 * story mention, a shared post, a place, a reaction, a deleted message, a file that was not
 * kept, …), then the text. A place's coordinates open a map; a story can be looked at when the
 * person asks. A message with neither words nor files says that its content cannot be shown
 * rather than stay an empty bubble.
 */
export function MessageText({ message }: { message: InboxMessage }) {
  const { t } = useTranslation();
  const hasFiles = !!message.attachments?.length;
  const { marker, rest } = readMarker(message.body);
  let label: Marker | null = null;
  if (marker && !(FILE_MARKERS.has(marker.name) && hasFiles)) label = marker;
  else if (!marker && !hasFiles && !message.body.trim()) label = { name: 'unsupported', title: null };
  const Icon = label ? MARKER_ICON[label.name] : null;
  // A deleted message keeps nothing to show; an order or a form keeps an empty line where the
  // customer wrote nothing.
  const text = marker?.name === 'deleted' ? '' : marker?.name === 'order' || marker?.name === 'form reply' ? rest.replace(/^\n+/, '') : rest;
  const story =
    marker && (marker.name === 'story mention' || marker.name === 'story reply' || marker.name === 'shared story');
  return (
    <>
      {label && Icon && (
        <p className="my-1.5 flex flex-wrap items-center gap-1.5 text-xs text-muted-foreground [overflow-wrap:anywhere]">
          <Icon className="h-3.5 w-3.5 shrink-0" aria-hidden="true" />
          <span>{markerText(t, label, message.direction)}</span>
          {story && <StoryViewer messageId={message.id} />}
        </p>
      )}
      {marker?.name === 'location' ? (
        <PlaceText rest={rest} place={marker.title ?? ''} />
      ) : marker?.name === 'reel' || marker?.name === 'shared post' ? (
        <SharedText rest={rest} />
      ) : (
        text.trim() !== '' &&
        // An email not gone yet (held for approval, queued) is shown exactly as it would go.
        (message.mail && !message.held && GONE.has(message.status) ? (
          <MailText body={text} subject={message.mail.subject} />
        ) : (
          <p className="my-1.5 whitespace-pre-wrap text-sm leading-6 [overflow-wrap:anywhere]">{text}</p>
        ))
      )}
    </>
  );
}

/**
 * The story a message is about, looked at only when the person asks: the server reads it now for
 * this one look (never kept), and the panel shows it as a picture or a video from memory. Once the
 * story is gone (deleted, or past its day), it says so quietly.
 */
function StoryViewer({ messageId }: { messageId: string }) {
  const { t } = useTranslation();
  const [open, setOpen] = useState(false);
  const [shown, setShown] = useState<{ url: string; video: boolean } | null>(null);
  const [gone, setGone] = useState(false);
  // Too many stories are being read right now: asked again only when the person presses it.
  const [busy, setBusy] = useState(false);
  const [attempt, setAttempt] = useState(0);
  useEffect(() => {
    if (!open) return;
    const controller = new AbortController();
    let url: string | null = null;
    setGone(false);
    setBusy(false);
    api
      .messageStory(messageId, controller.signal)
      .then((blob) => {
        const type = blob.type.toLowerCase();
        if (!type.startsWith('image/') && !type.startsWith('video/')) {
          setGone(true);
          return;
        }
        url = URL.createObjectURL(blob);
        setShown({ url, video: type.startsWith('video/') });
      })
      .catch((err: unknown) => {
        if (err instanceof DOMException && err.name === 'AbortError') return;
        if (isApiError(err) && err.code === 'UPSTREAM_UNAVAILABLE') setBusy(true);
        else setGone(true);
      });
    return () => {
      controller.abort();
      if (url) URL.revokeObjectURL(url);
      setShown(null);
    };
  }, [open, messageId, attempt]);
  return (
    <>
      <button
        type="button"
        onClick={() => setOpen(true)}
        className="tap inline-flex items-center gap-1 rounded-md px-1 text-xs text-primary underline underline-offset-2 hover:no-underline focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
      >
        <Eye className="h-3.5 w-3.5 shrink-0" aria-hidden="true" />
        {t('inbox.story.view')}
      </button>
      <Dialog open={open} onOpenChange={setOpen}>
        <DialogContent className="max-w-md">
          <DialogTitle className="sr-only">{t('inbox.story.title')}</DialogTitle>
          {gone ? (
            <p className="py-6 text-center text-sm text-muted-foreground">{t('inbox.story.gone')}</p>
          ) : busy ? (
            <div className="flex flex-col items-center gap-2 py-6 text-center text-sm text-muted-foreground">
              <p>{t('inbox.story.busy')}</p>
              <button
                type="button"
                onClick={() => setAttempt((n) => n + 1)}
                className="tap rounded-md px-2 py-1 text-xs text-primary underline underline-offset-2 hover:no-underline focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
              >
                {t('inbox.story.retry')}
              </button>
            </div>
          ) : shown ? (
            shown.video ? (
              <video
                src={shown.url}
                controls
                playsInline
                aria-label={t('inbox.story.title')}
                onError={() => setGone(true)}
                className="max-h-[80dvh] w-full rounded-md bg-black object-contain"
              />
            ) : (
              <img
                src={shown.url}
                alt={t('inbox.story.title')}
                onError={() => setGone(true)}
                className="max-h-[80dvh] w-full rounded-md object-contain"
              />
            )
          ) : (
            <p className="py-6 text-center text-sm text-muted-foreground" aria-busy="true">
              {t('inbox.story.loading')}
            </p>
          )}
        </DialogContent>
      </Dialog>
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
            loading="lazy"
            decoding="async"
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
