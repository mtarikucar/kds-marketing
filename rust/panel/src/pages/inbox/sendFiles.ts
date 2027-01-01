/**
 * What each channel takes when a file is sent with a reply (`usecases::inbox::media::channel_takes`
 * on the server, which decides by the file's bytes): the panel checks a file's type and size
 * before it is uploaded, so a person sees at once why one cannot go; the server checks again.
 */

/** A kind of file as the composer shows it. */
export type SendKind = 'image' | 'video' | 'audio' | 'document' | 'sticker';

/** One type a channel takes, as what, up to how many bytes, and whether its text rides with it. */
export interface Accepted {
  mime: string;
  kind: SendKind;
  max: number;
  caption: boolean;
  /** How the type is named to a person. */
  label: string;
}

const MiB = 1024 * 1024;
const OFFICE = [
  ['application/vnd.openxmlformats-officedocument.wordprocessingml.document', 'DOCX'],
  ['application/vnd.openxmlformats-officedocument.spreadsheetml.sheet', 'XLSX'],
  ['application/vnd.openxmlformats-officedocument.presentationml.presentation', 'PPTX'],
  ['application/msword', 'DOC'],
  ['application/vnd.ms-excel', 'XLS'],
  ['application/vnd.ms-powerpoint', 'PPT'],
] as const;

/** The most bytes the store takes of a PDF upload (`materials::files::PDF_LIMIT`). */
const PDF_MAX = 20_000_000;
/** The most bytes the store takes of an image upload (`materials::files::IMAGE_LIMIT`). */
const IMAGE_UPLOAD_MAX = 25_000_000;

function documents(max: number, caption: boolean): Accepted[] {
  return [
    { mime: 'application/pdf', kind: 'document', max: Math.min(max, PDF_MAX), caption, label: 'PDF' },
    ...OFFICE.map(([mime, label]) => ({ mime, kind: 'document' as const, max: Math.min(max, 10 * MiB), caption, label })),
    { mime: 'text/plain', kind: 'document', max: Math.min(max, 10 * MiB), caption, label: 'TXT' },
  ];
}

/** Every channel's table; a channel missing here takes no file. */
const TABLE: Record<string, { accepts: Accepted[]; count: number; total?: number }> = {
  whatsapp_cloud: {
    count: 1,
    accepts: [
      { mime: 'image/jpeg', kind: 'image', max: 5 * MiB, caption: true, label: 'JPEG' },
      { mime: 'image/png', kind: 'image', max: 5 * MiB, caption: true, label: 'PNG' },
      // A WebP of 512 × 512 goes as a sticker (see `webpAs`), any other static one as a photo.
      { mime: 'image/webp', kind: 'image', max: 5 * MiB, caption: true, label: 'WebP' },
      { mime: 'video/mp4', kind: 'video', max: 16 * MiB, caption: true, label: 'MP4' },
      { mime: 'video/3gpp', kind: 'video', max: 16 * MiB, caption: true, label: '3GP' },
      { mime: 'audio/aac', kind: 'audio', max: 16 * MiB, caption: false, label: 'AAC' },
      { mime: 'audio/amr', kind: 'audio', max: 16 * MiB, caption: false, label: 'AMR' },
      { mime: 'audio/mpeg', kind: 'audio', max: 16 * MiB, caption: false, label: 'MP3' },
      { mime: 'audio/mp4', kind: 'audio', max: 16 * MiB, caption: false, label: 'M4A' },
      { mime: 'audio/ogg', kind: 'audio', max: 16 * MiB, caption: false, label: 'OGG (Opus)' },
      ...documents(PDF_MAX, true),
    ],
  },
  instagram_dm: {
    count: 1,
    accepts: [
      { mime: 'image/jpeg', kind: 'image', max: 8 * MiB, caption: false, label: 'JPEG' },
      { mime: 'image/png', kind: 'image', max: 8 * MiB, caption: false, label: 'PNG' },
      { mime: 'video/mp4', kind: 'video', max: 25 * MiB, caption: false, label: 'MP4' },
      { mime: 'video/quicktime', kind: 'video', max: 25 * MiB, caption: false, label: 'MOV' },
      { mime: 'video/webm', kind: 'video', max: 25 * MiB, caption: false, label: 'WebM' },
      { mime: 'audio/aac', kind: 'audio', max: 25 * MiB, caption: false, label: 'AAC' },
      { mime: 'audio/mp4', kind: 'audio', max: 25 * MiB, caption: false, label: 'M4A' },
      { mime: 'audio/wav', kind: 'audio', max: 25 * MiB, caption: false, label: 'WAV' },
      { mime: 'application/pdf', kind: 'document', max: PDF_MAX, caption: false, label: 'PDF' },
    ],
  },
  // TikTok takes JPEG and PNG images of at most 3 MB through its upload (business-api
  // `/business/message/media/upload/`), and a message carries an image or text, never both.
  tiktok_dm: {
    count: 1,
    accepts: [
      { mime: 'image/jpeg', kind: 'image', max: 3 * MiB, caption: false, label: 'JPEG' },
      { mime: 'image/png', kind: 'image', max: 3 * MiB, caption: false, label: 'PNG' },
    ],
  },
  // Telegram's Bot API: a photo up to 5 MB by its address (else 20 MB for any other file), each
  // with its caption (`usecases::inbox::media::channel_takes`, "telegram").
  telegram: {
    count: 1,
    accepts: [
      { mime: 'image/jpeg', kind: 'image', max: 5 * MiB, caption: true, label: 'JPEG' },
      { mime: 'image/png', kind: 'image', max: 5 * MiB, caption: true, label: 'PNG' },
      { mime: 'video/mp4', kind: 'video', max: 20 * MiB, caption: true, label: 'MP4' },
      { mime: 'audio/ogg', kind: 'audio', max: 20 * MiB, caption: true, label: 'OGG (Opus)' },
      { mime: 'audio/mpeg', kind: 'audio', max: 20 * MiB, caption: true, label: 'MP3' },
      { mime: 'audio/mp4', kind: 'audio', max: 20 * MiB, caption: true, label: 'M4A' },
      ...documents(20 * MiB, true),
    ],
  },
  messenger: {
    count: 1,
    accepts: [
      { mime: 'image/jpeg', kind: 'image', max: IMAGE_UPLOAD_MAX, caption: false, label: 'JPEG' },
      { mime: 'image/png', kind: 'image', max: IMAGE_UPLOAD_MAX, caption: false, label: 'PNG' },
      { mime: 'image/gif', kind: 'image', max: IMAGE_UPLOAD_MAX, caption: false, label: 'GIF' },
      { mime: 'video/mp4', kind: 'video', max: 25 * MiB, caption: false, label: 'MP4' },
      { mime: 'audio/mpeg', kind: 'audio', max: 25 * MiB, caption: false, label: 'MP3' },
      { mime: 'audio/aac', kind: 'audio', max: 25 * MiB, caption: false, label: 'AAC' },
      { mime: 'audio/mp4', kind: 'audio', max: 25 * MiB, caption: false, label: 'M4A' },
      { mime: 'audio/wav', kind: 'audio', max: 25 * MiB, caption: false, label: 'WAV' },
      ...documents(25 * MiB, false),
    ],
  },
  mailbox: {
    count: 5,
    total: 7 * MiB,
    accepts: [
      { mime: 'image/jpeg', kind: 'image', max: 7 * MiB, caption: true, label: 'JPEG' },
      { mime: 'image/png', kind: 'image', max: 7 * MiB, caption: true, label: 'PNG' },
      { mime: 'image/webp', kind: 'image', max: 7 * MiB, caption: true, label: 'WebP' },
      { mime: 'image/gif', kind: 'image', max: 7 * MiB, caption: true, label: 'GIF' },
      { mime: 'video/mp4', kind: 'video', max: 7 * MiB, caption: true, label: 'MP4' },
      { mime: 'video/3gpp', kind: 'video', max: 7 * MiB, caption: true, label: '3GP' },
      { mime: 'video/webm', kind: 'video', max: 7 * MiB, caption: true, label: 'WebM' },
      { mime: 'audio/aac', kind: 'audio', max: 7 * MiB, caption: true, label: 'AAC' },
      { mime: 'audio/amr', kind: 'audio', max: 7 * MiB, caption: true, label: 'AMR' },
      { mime: 'audio/mpeg', kind: 'audio', max: 7 * MiB, caption: true, label: 'MP3' },
      { mime: 'audio/mp4', kind: 'audio', max: 7 * MiB, caption: true, label: 'M4A' },
      { mime: 'audio/ogg', kind: 'audio', max: 7 * MiB, caption: true, label: 'OGG' },
      { mime: 'audio/wav', kind: 'audio', max: 7 * MiB, caption: true, label: 'WAV' },
      ...documents(7 * MiB, true),
    ],
  },
};

/** The table of the channel of kind `kindKey`, or `null` when it takes no file (SMS, comments). */
export function channelFiles(kindKey: string | undefined) {
  return (kindKey && TABLE[kindKey]) || null;
}

/** The types the store and the server name, by the names browsers and file extensions use. */
const ALIASES: Record<string, string> = {
  'image/jpg': 'image/jpeg',
  'image/pjpeg': 'image/jpeg',
  'audio/mp3': 'audio/mpeg',
  'audio/x-mp3': 'audio/mpeg',
  'audio/x-m4a': 'audio/mp4',
  'audio/m4a': 'audio/mp4',
  'audio/x-aac': 'audio/aac',
  'audio/aacp': 'audio/aac',
  'audio/x-wav': 'audio/wav',
  'audio/wave': 'audio/wav',
  'audio/vnd.wave': 'audio/wav',
  'audio/opus': 'audio/ogg',
  'audio/amr-wb': 'audio/amr',
  'video/3gp': 'video/3gpp',
  'video/mov': 'video/quicktime',
};
const EXTENSIONS: Record<string, string> = {
  jpg: 'image/jpeg',
  jpeg: 'image/jpeg',
  png: 'image/png',
  webp: 'image/webp',
  gif: 'image/gif',
  mp4: 'video/mp4',
  mov: 'video/quicktime',
  '3gp': 'video/3gpp',
  webm: 'video/webm',
  aac: 'audio/aac',
  amr: 'audio/amr',
  mp3: 'audio/mpeg',
  m4a: 'audio/mp4',
  ogg: 'audio/ogg',
  opus: 'audio/ogg',
  wav: 'audio/wav',
  pdf: 'application/pdf',
  docx: OFFICE[0][0],
  xlsx: OFFICE[1][0],
  pptx: OFFICE[2][0],
  doc: OFFICE[3][0],
  xls: OFFICE[4][0],
  ppt: OFFICE[5][0],
  txt: 'text/plain',
};

/** The type `file` is uploaded as: what the browser says, in the server's names, else what its name says. */
export function sendType(file: File): string {
  const said = file.type.trim().toLowerCase();
  if (said) return ALIASES[said] ?? said;
  const ext = file.name.split('.').pop()?.toLowerCase() ?? '';
  return EXTENSIONS[ext] ?? '';
}

/** `bytes` as a person reads a size: KB or MB. */
export function sizeText(bytes: number): string {
  return bytes >= MiB ? `${Math.round((bytes / MiB) * 10) / 10} MB` : `${Math.max(1, Math.round(bytes / 1024))} KB`;
}

/** Why `file` cannot be sent on a channel of `table`, before it is uploaded; `null` when it may go. */
export type LocalRefusal = { why: 'type'; types: string } | { why: 'size'; max: string };

export function localRefusal(table: NonNullable<ReturnType<typeof channelFiles>>, file: File): LocalRefusal | null {
  const mime = sendType(file);
  const accepted = table.accepts.find((a) => a.mime === mime);
  if (!accepted) {
    return { why: 'type', types: [...new Set(table.accepts.map((a) => a.label))].join(', ') };
  }
  if (file.size === 0 || file.size > accepted.max) return { why: 'size', max: sizeText(accepted.max) };
  return null;
}

/** Whether a file of type `mime` goes with its text on a channel of `table` (else the text goes after it). */
export function takesCaption(table: NonNullable<ReturnType<typeof channelFiles>>, mime: string): boolean {
  return table.accepts.find((a) => a.mime === mime)?.caption ?? true;
}

/** What `accept` of the file picker names for a channel of `table`. */
export function acceptAttr(table: NonNullable<ReturnType<typeof channelFiles>>): string {
  const exts = Object.entries(EXTENSIONS)
    .filter(([, mime]) => table.accepts.some((a) => a.mime === mime))
    .map(([ext]) => `.${ext}`);
  return [...new Set([...table.accepts.map((a) => a.mime), ...exts])].join(',');
}

/** What a WhatsApp WebP goes as, by its header: a sticker at 512 × 512 (100 KB static, 500 KB
 * animated), else a photo when static; an animated one of another size is refused (`null`). */
export async function webpAs(file: File): Promise<'sticker' | 'image' | null> {
  const head = new Uint8Array(await file.slice(0, 32).arrayBuffer());
  const text = (from: number, to: number) => String.fromCharCode(...head.slice(from, to));
  if (text(0, 4) !== 'RIFF' || text(8, 12) !== 'WEBP') return 'image';
  const le24 = (at: number) => (head[at] ?? 0) | ((head[at + 1] ?? 0) << 8) | ((head[at + 2] ?? 0) << 16);
  const le16 = (at: number) => (head[at] ?? 0) | ((head[at + 1] ?? 0) << 8);
  let width = 0;
  let height = 0;
  let animated = false;
  if (text(12, 16) === 'VP8X') {
    animated = ((head[20] ?? 0) & 0x02) !== 0;
    width = le24(24) + 1;
    height = le24(27) + 1;
  } else if (text(12, 16) === 'VP8 ') {
    width = le16(26) & 0x3fff;
    height = le16(28) & 0x3fff;
  } else if (text(12, 16) === 'VP8L') {
    const bits = (head[21] ?? 0) | ((head[22] ?? 0) << 8) | ((head[23] ?? 0) << 16) | ((head[24] ?? 0) << 24);
    width = (bits & 0x3fff) + 1;
    height = ((bits >>> 14) & 0x3fff) + 1;
  }
  const square = width === 512 && height === 512;
  if (animated) return square && file.size <= 500 * 1024 ? 'sticker' : null;
  return square && file.size <= 100 * 1024 ? 'sticker' : 'image';
}
