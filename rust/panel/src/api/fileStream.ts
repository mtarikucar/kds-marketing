import { ApiError, isApiError, request } from './client';
import type { Rfc3339, Uuid } from './types';

// A person's file into the store through the streamed route (design 2026-11-29 §5.6.5,
// `studio.file_stream`, `POST /api/studio/files/stream`): the raw bytes, never a base64 body. The
// site's proxy refuses a body over 100 MB, so a file above `WHOLE_MAX` goes in parts of about
// 32 MB (`Content-Range: bytes a-b/total`), never a body over the server's `PART_LIMIT`. One
// upload is the person's under one request key, kept for the whole file and across a resume; after
// any part that fails the client asks how much is held (`bytes */total`) before it sends again,
// and every answer may be either `{received, total}` or the stored file. Giving up is `DELETE`
// with the key (`studio.file_stream_abort`). A person holds at most two stream turns: a file's
// parts go one at a time, and the panel's uploads one file after another.

/** `ports::files::StoredFile`, as `studio.file_stream` answers it once the file is whole. */
export interface StoredFile {
  id: Uuid;
  workspace_id: Uuid;
  mime: string;
  filename: string;
  sha256: string;
  created_at: Rfc3339;
  cleanup_due_at: Rfc3339 | null;
  deleted_at: Rfc3339 | null;
  size_bytes: number;
}

/** An intermediate part's or a question's answer: the bytes held (the next part starts there). */
export interface HeldAnswer {
  received: number;
  total: number;
}

/** The server's largest part (`PART_LIMIT`). */
export const PART_LIMIT = 50_000_000;
/** The part the panel sends (§5.6.5: about 32 MB), and the largest file sent whole. */
export const PART_SIZE = 32_000_000;
export const WHOLE_MAX = PART_SIZE;
/** A part never shrinks below this after a slow one (`idle`, `deadline`). */
export const MIN_PART = 4_000_000;
/** How many failures in a row before the upload gives up and says why. */
export const MAX_FAILURES = 8;
/** A body this many times too slow, its parts already the smallest: the connection is too slow. */
export const MAX_TOO_SLOW = 3;

/** The types a file with no `type` is given by its extension (a phone's picker often sends none). */
const BY_EXTENSION: Record<string, string> = {
  mov: 'video/quicktime',
  qt: 'video/quicktime',
  mp4: 'video/mp4',
  m4v: 'video/mp4',
  jpg: 'image/jpeg',
  jpeg: 'image/jpeg',
  png: 'image/png',
  webp: 'image/webp',
  gif: 'image/gif',
  pdf: 'application/pdf',
};

/** A file's type: its own, else what its extension says; empty when neither knows. */
export function fileType(file: Pick<File, 'type' | 'name'>): string {
  if (file.type) return file.type;
  const ext = /\.([a-z0-9]+)$/i.exec(file.name ?? '')?.[1]?.toLowerCase();
  return (ext && BY_EXTENSION[ext]) || '';
}

const isStored = (x: unknown): x is StoredFile => !!x && typeof x === 'object' && typeof (x as { id?: unknown }).id === 'string';
/** The bytes an answer says are held; an answer of neither shape is a failure to ask about. */
function heldOf(x: unknown): number {
  const received = (x as { received?: unknown } | null)?.received;
  if (typeof received !== 'number' || !Number.isFinite(received)) throw new ApiError('INTERNAL', 'unexpected answer', {}, 500);
  return received;
}

/** A cancel by the person: nothing more is sent and the staged bytes are given up. */
export class UploadCancelled extends Error {
  constructor() {
    super('upload_cancelled');
    this.name = 'UploadCancelled';
  }
}

export interface UploadOptions {
  /** One key per file, kept across a resume (`X-Jeeta-Request-Key`). */
  requestKey: string;
  /** Called with the bytes the server holds as they grow. */
  onProgress?: (held: number, total: number) => void;
  signal?: AbortSignal;
  /** How a wait is spent; tests make it instant. */
  sleep?: (ms: number) => Promise<void>;
  /**
   * The key holds another file than this one (`upload_changed`): the upload starts again under a
   * new key, which the caller keeps for a resume.
   */
  onKey?: (key: string) => void;
  /** The sizes in bytes (`WHOLE_MAX`, `PART_SIZE`, `MIN_PART` unless given). */
  limits?: { whole?: number; part?: number; min?: number };
}

const route = '/api/studio/files/stream';

function headersOf(file: File, type: string, key: string, range?: string): Record<string, string> {
  const headers: Record<string, string> = {
    'X-Jeeta-Filename': encodeURIComponent(file.name || 'dosya'),
    'X-Jeeta-Request-Key': key,
  };
  if (range) headers['Content-Range'] = range;
  return headers;
}

function wait(ms: number, signal?: AbortSignal): Promise<void> {
  return new Promise((resolve, reject) => {
    if (signal?.aborted) {
      reject(new UploadCancelled());
      return;
    }
    const id = setTimeout(resolve, ms);
    signal?.addEventListener('abort', () => {
      clearTimeout(id);
      reject(new UploadCancelled());
    }, { once: true });
  });
}

const reasonOf = (err: unknown) => (isApiError(err) ? String(err.details.reason ?? '') : '');
const fieldOf = (err: unknown) => (isApiError(err) ? String(err.details.field ?? '') : '');
const aborted = (err: unknown) => err instanceof UploadCancelled || (err instanceof DOMException && err.name === 'AbortError');

/** What one failed request means for the next: give up with this error, or go on after a wait. */
type Next = { stop: unknown } | { wait: number; smaller?: boolean; slow?: boolean; rekey?: boolean };

function judge(err: unknown): Next {
  if (aborted(err)) return { stop: new UploadCancelled() };
  if (!isApiError(err)) return { wait: 2_000 };
  const reason = reasonOf(err);
  const field = fieldOf(err);
  if (err.code === 'CONFLICT') {
    if (reason === 'upload_busy') return { wait: 3_000 };
    if (reason === 'upload_offset') return { wait: 0 };
    // The key holds another file (its promoted file is not this one): start again under a new key.
    if (reason === 'upload_changed') return { wait: 0, rekey: true };
    // `too_many_uploads` and any other: the person's to know.
    return { stop: err };
  }
  if (err.code === 'VALIDATION') {
    if (field === 'body' && (reason === 'idle' || reason === 'deadline')) return { wait: 0, smaller: true };
    if (field === 'body' && reason === 'too_slow') return { wait: 0, smaller: true, slow: true };
    if (field === 'body' && (reason === 'part_length' || reason === 'part_too_large')) return { wait: 0, smaller: reason === 'part_too_large' };
    // `media` (too large, the wrong type), `content_range`, `filename`, `request_key`.
    return { stop: err };
  }
  if (err.code === 'UPSTREAM_UNAVAILABLE' || err.status === 503) return { wait: 5_000 };
  // The proxy's own 413 for a body it would not carry: a smaller part.
  if (err.status === 413) return { wait: 0, smaller: true };
  if (err.code === 'NETWORK' || err.status >= 500 || err.status === 0) return { wait: 2_000 };
  return { stop: err };
}

async function send(file: File, type: string, key: string, body: Blob, range: string | undefined, signal?: AbortSignal) {
  return request<StoredFile | HeldAnswer>('POST', route, { raw: { body, type, headers: headersOf(file, type, key, range) }, signal });
}

/** A person holds at most this many stream turns (§5.6.5); the page never asks for more. */
export const STREAM_TURNS = 2;
let turnsTaken = 0;
const waiting: Array<() => void> = [];

/** Waits for one of the page's stream turns; a cancel while waiting leaves the line. */
function takeTurn(signal?: AbortSignal): Promise<() => void> {
  const release = () => {
    turnsTaken -= 1;
    waiting.shift()?.();
  };
  if (turnsTaken < STREAM_TURNS) {
    turnsTaken += 1;
    return Promise.resolve(release);
  }
  return new Promise((resolve, reject) => {
    const go = () => {
      signal?.removeEventListener('abort', leave);
      turnsTaken += 1;
      resolve(release);
    };
    const leave = () => {
      const i = waiting.indexOf(go);
      if (i >= 0) waiting.splice(i, 1);
      reject(new UploadCancelled());
    };
    if (signal?.aborted) return leave();
    signal?.addEventListener('abort', leave, { once: true });
    waiting.push(go);
  });
}

/**
 * Streams `file` into the store and answers the stored file, one file in each of the page's two
 * stream turns (a third waits for one), its parts one after another.
 */
export async function streamUpload(file: File, options: UploadOptions): Promise<StoredFile> {
  const release = await takeTurn(options.signal);
  try {
    return await streamOne(file, options);
  } finally {
    release();
  }
}

/**
 * Streams one file. A small file goes whole (a retry
 * under the same key is answered the file stored the first time); a larger one in parts, asking
 * how much is held first and after every part that fails, waiting out `upload_busy` and the
 * workspace's taken stream turns, shrinking its parts after a slow one, and giving up with the
 * server's refusal when the person must know (`too_many_uploads`, `too_large`, the wrong type).
 */
async function streamOne(file: File, options: UploadOptions): Promise<StoredFile> {
  const { onProgress, signal } = options;
  let key = options.requestKey;
  let rekeyed = false;
  /** Starts again under a new key, once: a second `upload_changed` is the person's to know. */
  const rekey = (err: unknown) => {
    if (rekeyed) throw err;
    rekeyed = true;
    key = crypto.randomUUID();
    options.onKey?.(key);
  };
  let slow = 0;
  const wholeMax = options.limits?.whole ?? WHOLE_MAX;
  const minPart = options.limits?.min ?? MIN_PART;
  const sleep = options.sleep ?? ((ms: number) => wait(ms, signal));
  const type = fileType(file);
  const total = file.size;
  if (!type) throw new ApiError('VALIDATION', 'the file has no known type', { field: 'media', reason: 'type' }, 422);
  onProgress?.(0, total);

  if (total <= wholeMax) {
    for (let failures = 0; ; failures += 1) {
      if (signal?.aborted) throw new UploadCancelled();
      try {
        const out = await send(file, type, key, file, undefined, signal);
        if (!isStored(out)) throw new ApiError('INTERNAL', 'unexpected answer', {}, 200);
        onProgress?.(total, total);
        return out;
      } catch (err) {
        const next = judge(err);
        if ('stop' in next || failures + 1 >= MAX_FAILURES) throw 'stop' in next ? next.stop : err;
        // The server's own failure of a whole file is said, not repeated (a gateway's is retried).
        if (isApiError(err) && err.status === 500) throw err;
        if (next.rekey) rekey(err);
        // A whole file that comes too slowly: the connection is too slow to send it at all.
        if (next.slow && (slow += 1) >= MAX_TOO_SLOW) throw err;
        await sleep(next.wait);
      }
    }
  }

  let part = Math.min(options.limits?.part ?? PART_SIZE, PART_LIMIT);
  let at = 0;
  let ask = true;
  let failures = 0;
  for (;;) {
    if (signal?.aborted) throw new UploadCancelled();
    try {
      if (ask) {
        const held = await send(file, type, key, new Blob([]), `bytes */${total}`, signal);
        if (isStored(held)) {
          onProgress?.(total, total);
          return held;
        }
        at = heldOf(held);
        ask = false;
        onProgress?.(at, total);
        // Every byte is held and no file came back: it is being finished. Ask again shortly.
        if (at >= total) {
          await sleep(1_000);
          ask = true;
          continue;
        }
      }
      const end = Math.min(at + part, total) - 1;
      const out = await send(file, type, key, file.slice(at, end + 1), `bytes ${at}-${end}/${total}`, signal);
      if (isStored(out)) {
        onProgress?.(total, total);
        return out;
      }
      at = heldOf(out);
      failures = 0;
      onProgress?.(at, total);
      if (at >= total) ask = true;
    } catch (err) {
      const next = judge(err);
      failures += 1;
      if ('stop' in next || failures >= MAX_FAILURES) throw 'stop' in next ? next.stop : err;
      if (next.rekey) {
        rekey(err);
        at = 0;
      }
      if (next.slow && part <= minPart && (slow += 1) >= MAX_TOO_SLOW) throw err;
      if (next.smaller) part = Math.max(minPart, Math.floor(part / 2));
      // Never trust that a refusal's body came through the proxy: ask before sending again.
      ask = true;
      if (next.wait) await sleep(next.wait);
    }
  }
}

/**
 * `studio.file_stream_abort`: gives up the person's staged upload under `requestKey` (a file the
 * key finished stays). Waits out a part still being written; best effort, never throws.
 */
export async function abortUpload(requestKey: string, sleep: (ms: number) => Promise<void> = (ms) => wait(ms)): Promise<boolean> {
  for (let tries = 0; tries < 3; tries += 1) {
    try {
      const out = await request<{ discarded: boolean }>('DELETE', route, { raw: { body: new Blob([]), type: 'application/octet-stream', headers: { 'X-Jeeta-Request-Key': requestKey } } });
      return !!out?.discarded;
    } catch (err) {
      if (reasonOf(err) !== 'upload_busy') return false;
      await sleep(2_000);
    }
  }
  return false;
}

/** The person's words for an upload that could not go: the server's reason, else none. */
export function uploadRefusal(err: unknown): 'too_many_uploads' | 'too_large' | 'too_slow' | 'busy' | 'type' | 'cancelled' | null {
  if (err instanceof UploadCancelled) return 'cancelled';
  if (!isApiError(err)) return null;
  const reason = reasonOf(err);
  if (reason === 'too_many_uploads') return 'too_many_uploads';
  if (reason === 'too_large') return 'too_large';
  if (reason === 'too_slow') return 'too_slow';
  if (reason === 'upload_turns_taken') return 'busy';
  if (fieldOf(err) === 'media') return 'type';
  return null;
}
