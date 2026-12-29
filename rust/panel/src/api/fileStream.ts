import { tabHeaders } from './tab';
import { ApiError, isApiError, request, REQUESTED_WITH_HEADER, REQUESTED_WITH_VALUE } from './client';
import type { Rfc3339, Uuid } from './types';

// A person's file into the store through the streamed route (design 2026-11-29 §5.6.5,
// `studio.file_stream`, `POST /api/studio/files/stream`): the raw bytes, never a base64 body. The
// site's proxy refuses a body over 100 MB, so a file above `WHOLE_MAX` goes in parts
// (`Content-Range: bytes a-b/total`): a small first one, so a refusal sent before the body is read
// (too many open uploads, the wrong type) reaches the panel rather than being swallowed with the
// connection, then parts of about 32 MB, never a body over the server's `PART_LIMIT`. One upload
// is the person's under one request key, kept for the whole file and across a resume (in the
// tab's `sessionStorage`, by the file's name, size and date, so picking the same file again after
// a failure or a reload goes on from what the server holds); after any part that fails the client
// asks how much is held (`bytes */total`) before it sends again, and every answer may be either
// `{received, total}` or the stored file. Giving up is `DELETE` with the key
// (`studio.file_stream_abort`): on the person's cancel, when an unfinished upload is dismissed,
// and for every open one when the page goes away (`pagehide`, a `keepalive` request), so no
// staged upload is left to count against the person's five. A person holds at most two stream
// turns: a file's parts go one at a time, and the page's uploads at most two at once.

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
/** The part the panel sends once the first has landed (§5.6.5: about 32 MB). */
export const PART_SIZE = 32_000_000;
/** The first part: small, so a refusal before the body is read comes back as itself. */
export const FIRST_PART = 1_000_000;
/** The largest file sent whole; above it, parts (one failure then costs a part, not the file). */
export const WHOLE_MAX = 8_000_000;
/** A part never shrinks below this after a slow one (`idle`, `deadline`, `too_slow`). */
export const MIN_PART = 1_000_000;
/** How long failures may go on with no byte landing before the upload gives up and says why. */
export const GIVE_UP_MS = 180_000;
/** The longest wait between two tries. */
export const MAX_WAIT_MS = 30_000;
/** A body this many times too slow, its parts already the smallest: the connection is too slow. */
export const MAX_TOO_SLOW = 3;
/** How many times every byte may be held with no file back before the upload says so. */
export const MAX_FINISHING = 10;
/** The server's longest file name (`X-Jeeta-Filename`), in UTF-8 bytes. */
const NAME_BYTES = 255;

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

/** `name` within the server's 255 UTF-8 bytes, its extension kept. */
export function fileName(name: string): string {
  const all = name || 'dosya';
  const bytes = (s: string) => new TextEncoder().encode(s).length;
  if (bytes(all) <= NAME_BYTES) return all;
  const ext = /\.[a-z0-9]{1,8}$/i.exec(all)?.[0] ?? '';
  let stem = Array.from(all.slice(0, all.length - ext.length));
  while (stem.length && bytes(stem.join('') + ext) > NAME_BYTES) stem = stem.slice(0, -1);
  return stem.join('') + ext;
}

// --- One key per file, kept in the tab -----------------------------------------------------------

const KEYS = 'jeeta.uploadKeys';
const memory = new Map<string, string>();
/** A file as the panel tells it apart: its name, size and date. */
export const fileIdentity = (f: Pick<File, 'name' | 'size' | 'lastModified'>) => `${f.name}:${f.size}:${f.lastModified}`;

function readKeys(): Record<string, string> {
  try {
    return JSON.parse(window.sessionStorage.getItem(KEYS) ?? '{}') as Record<string, string>;
  } catch {
    return Object.fromEntries(memory);
  }
}
function writeKeys(keys: Record<string, string>) {
  memory.clear();
  for (const [k, v] of Object.entries(keys)) memory.set(k, v);
  try {
    window.sessionStorage.setItem(KEYS, JSON.stringify(keys));
  } catch {
    // A private window without storage: the keys live as long as the page.
  }
}

/** The request key of `file`: the one it had in this tab, else a new one (kept until it lands). */
export function uploadKeyFor(file: Pick<File, 'name' | 'size' | 'lastModified'>): string {
  const keys = readKeys();
  const id = fileIdentity(file);
  if (!keys[id]) {
    keys[id] = crypto.randomUUID();
    writeKeys(keys);
  }
  return keys[id];
}
/** `file`'s key from now on (the server asked for a new one). */
export function renewUploadKey(file: Pick<File, 'name' | 'size' | 'lastModified'>, key: string) {
  writeKeys({ ...readKeys(), [fileIdentity(file)]: key });
}
/** `file` landed or was given up: a later pick of it is a new upload. */
export function forgetUploadKey(file: Pick<File, 'name' | 'size' | 'lastModified'>) {
  const keys = readKeys();
  delete keys[fileIdentity(file)];
  writeKeys(keys);
}

// --- Open uploads, given up when the page goes away ----------------------------------------------

/** The uploads with bytes staged at the server and no file back yet: each key and its address. */
const open = new Map<string, string>();
let listening = false;
function listen() {
  if (listening || typeof window === 'undefined') return;
  listening = true;
  window.addEventListener('pagehide', () => {
    for (const [key, route] of open) {
      // `keepalive` lets the request outlive the page; nothing waits for its answer.
      void fetch(route, {
        method: 'DELETE',
        keepalive: true,
        credentials: 'same-origin',
        headers: { ...tabHeaders(), [REQUESTED_WITH_HEADER]: REQUESTED_WITH_VALUE, 'X-Jeeta-Request-Key': key },
      }).catch(() => {});
    }
    open.clear();
    writeKeys({});
  });
}
/** The keys of the uploads now open (for tests and the page's own checks). */
export const openUploads = (): ReadonlySet<string> => new Set(open.keys());

/** A cancel by the person: nothing more is sent and the staged bytes are given up. */
export class UploadCancelled extends Error {
  constructor() {
    super('upload_cancelled');
    this.name = 'UploadCancelled';
  }
}

export interface UploadOptions {
  /** One key per file, kept across a resume (`X-Jeeta-Request-Key`); `uploadKeyFor` gives it. */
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
  /** The sizes in bytes (`WHOLE_MAX`, `PART_SIZE`, `FIRST_PART`, `MIN_PART` unless given). */
  limits?: { whole?: number; part?: number; first?: number; min?: number };
  /** How long one request may take before it is taken for lost (by its body's bytes). */
  timeout?: (bytes: number) => number;
  /** The clock (tests move it). */
  now?: () => number;
  /** Where it goes, when not to the signed-in person's store (the shoot page's own address). */
  route?: string;
}

const STREAM = '/api/studio/files/stream';

function headersOf(file: File, key: string, range?: string): Record<string, string> {
  const headers: Record<string, string> = {
    'X-Jeeta-Filename': encodeURIComponent(fileName(file.name)),
    'X-Jeeta-Request-Key': key,
  };
  if (range) headers['Content-Range'] = range;
  return headers;
}

/** Waits `ms`, or until `signal` is aborted (then `UploadCancelled`); leaves no listener behind. */
function wait(ms: number, signal?: AbortSignal): Promise<void> {
  return new Promise((resolve, reject) => {
    if (signal?.aborted) {
      reject(new UploadCancelled());
      return;
    }
    const stop = () => {
      clearTimeout(id);
      reject(new UploadCancelled());
    };
    const id = setTimeout(() => {
      signal?.removeEventListener('abort', stop);
      resolve();
    }, ms);
    signal?.addEventListener('abort', stop, { once: true });
  });
}

/** Waits until the device is online again (or the person cancels). */
function online(signal?: AbortSignal): Promise<void> {
  if (typeof navigator === 'undefined' || navigator.onLine !== false) return Promise.resolve();
  return new Promise((resolve, reject) => {
    const back = () => {
      signal?.removeEventListener('abort', stop);
      resolve();
    };
    const stop = () => {
      window.removeEventListener('online', back);
      reject(new UploadCancelled());
    };
    window.addEventListener('online', back, { once: true });
    signal?.addEventListener('abort', stop, { once: true });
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
    // A part still being written (it may be one the server reads until its 60 s idle cut).
    if (reason === 'upload_busy') return { wait: 3_000 };
    if (reason === 'upload_offset') return { wait: 0 };
    // The key holds another file (its promoted file is not this one): start again under a new key.
    if (reason === 'upload_changed') return { wait: 0, rekey: true };
    // The store kept the staged upload; a later request finishes it.
    if (reason === 'file_exists') return { wait: 2_000 };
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

/** The server's own `retry_after_s`, in ms, when it names one. */
const retryAfter = (err: unknown) => {
  const s = isApiError(err) ? Number(err.details.retry_after_s) : NaN;
  return Number.isFinite(s) && s > 0 ? s * 1000 : 0;
};

/** One request, cut off as lost after `ms` (distinct from the person's cancel). */
async function send(route: string, file: File, type: string, key: string, body: Blob, range: string | undefined, signal: AbortSignal | undefined, ms: number) {
  const cut = new AbortController();
  let lost = false;
  const timer = setTimeout(() => {
    lost = true;
    cut.abort();
  }, ms);
  const follow = () => cut.abort();
  signal?.addEventListener('abort', follow, { once: true });
  try {
    const out = await request<StoredFile | HeldAnswer>('POST', route, { raw: { body, type, headers: headersOf(file, key, range) }, signal: cut.signal });
    // The person cancelled while the answer was on its way: the cancel stands.
    if (signal?.aborted) throw new UploadCancelled();
    return out;
  } catch (err) {
    if (lost && !signal?.aborted) throw new ApiError('NETWORK', 'no answer in time', { reason: 'timeout' }, 0);
    throw err;
  } finally {
    clearTimeout(timer);
    signal?.removeEventListener('abort', follow);
  }
}

const isStored = (x: unknown): x is StoredFile => !!x && typeof x === 'object' && typeof (x as { id?: unknown }).id === 'string';
/** The bytes an answer says are held; an answer of neither shape is a failure to ask about. */
function heldOf(x: unknown): number {
  const received = (x as { received?: unknown } | null)?.received;
  if (typeof received !== 'number' || !Number.isFinite(received)) throw new ApiError('INTERNAL', 'unexpected answer', {}, 500);
  return received;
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

/** By default a request may take 3× what its bytes need at the rate last seen, from 45 s to 30 min. */
function timeoutFor(rate: number) {
  return (bytes: number) => Math.min(30 * 60_000, Math.max(45_000, 30_000 + (3 * bytes * 1000) / rate));
}

/**
 * Streams one file: whole when small, else in parts, asking how much is held first and after every
 * part that fails, waiting out a busy upload, the taken stream turns and a lost connection (the
 * waits growing, the device's return awaited), shrinking its parts after a slow one, and giving
 * up with the server's refusal when the person must know (`too_many_uploads`, `too_large`, the
 * wrong type) or after `GIVE_UP_MS` with no byte landing.
 */
async function streamOne(file: File, options: UploadOptions): Promise<StoredFile> {
  const { onProgress, signal, route = STREAM } = options;
  const now = options.now ?? Date.now;
  let key = options.requestKey;
  let rekeyed = false;
  /** Starts again under a new key, once: a second `upload_changed` is the person's to know. */
  const rekey = (err: unknown) => {
    if (rekeyed) throw err;
    rekeyed = true;
    open.delete(key);
    key = crypto.randomUUID();
    options.onKey?.(key);
  };
  const wholeMax = options.limits?.whole ?? WHOLE_MAX;
  const minPart = options.limits?.min ?? MIN_PART;
  const sleep = options.sleep ?? ((ms: number) => wait(ms, signal));
  let rate = 32 * 1024;
  const timeout = () => options.timeout ?? timeoutFor(rate);
  const type = fileType(file);
  const total = file.size;
  if (!type) throw new ApiError('VALIDATION', 'the file has no known type', { field: 'media', reason: 'type' }, 422);
  onProgress?.(0, total);

  // Failures in a row: each waits longer (doubling to `MAX_WAIT_MS`), and they give up once
  // `GIVE_UP_MS` passed with no byte landing.
  let streak = 0;
  let since = now();
  let slow = 0;
  const landed = () => {
    streak = 0;
    since = now();
  };
  const recover = async (err: unknown, next: { wait: number }) => {
    if (now() - since > GIVE_UP_MS) throw err;
    await online(signal);
    const grown = next.wait ? Math.min(MAX_WAIT_MS, next.wait * 2 ** Math.min(streak, 4)) : 0;
    streak += 1;
    const ms = Math.max(grown, retryAfter(err));
    if (ms) await sleep(ms);
  };

  if (total <= wholeMax) {
    for (;;) {
      if (signal?.aborted) throw new UploadCancelled();
      try {
        const out = await send(route, file, type, key, file, undefined, signal, timeout()(total));
        if (!isStored(out)) throw new ApiError('INTERNAL', 'unexpected answer', {}, 200);
        onProgress?.(total, total);
        return out;
      } catch (err) {
        const next = judge(err);
        if ('stop' in next) throw next.stop;
        // The server's own failure of a whole file is said, not repeated (a gateway's is retried).
        if (isApiError(err) && err.status === 500) throw err;
        if (next.rekey) rekey(err);
        // A whole file that does not come through at once goes in parts.
        if (next.smaller) break;
        await recover(err, next);
      }
    }
  }

  open.set(key, route);
  listen();
  let part = Math.min(options.limits?.first ?? FIRST_PART, PART_LIMIT);
  const full = Math.min(options.limits?.part ?? PART_SIZE, PART_LIMIT);
  let at = 0;
  let ask = true;
  let finishing = 0;
  // The small first part grows to full size once one lands, unless a slow one shrank it.
  let grown = false;
  let shrunk = false;
  for (;;) {
    if (signal?.aborted) throw new UploadCancelled();
    try {
      if (ask) {
        const held = await send(route, file, type, key, new Blob([]), `bytes */${total}`, signal, timeout()(0));
        if (isStored(held)) {
          open.delete(key);
          onProgress?.(total, total);
          return held;
        }
        at = heldOf(held);
        ask = false;
        onProgress?.(at, total);
        // Bytes already held (a resume): the parts go full size.
        if (at > 0 && !grown && !shrunk) {
          part = full;
          grown = true;
        }
        // Every byte is held and no file came back: it is being finished. Ask again shortly, a
        // few times.
        if (at >= total) {
          finishing += 1;
          if (finishing > MAX_FINISHING) throw new ApiError('INTERNAL', 'the upload does not finish', { reason: 'not_finishing' }, 500);
          await sleep(1_000);
          ask = true;
          continue;
        }
      }
      const end = Math.min(at + part, total) - 1;
      const started = now();
      const out = await send(route, file, type, key, file.slice(at, end + 1), `bytes ${at}-${end}/${total}`, signal, timeout()(end + 1 - at));
      const took = Math.max(1, now() - started);
      rate = Math.max(4 * 1024, ((end + 1 - at) * 1000) / took);
      if (isStored(out)) {
        open.delete(key);
        onProgress?.(total, total);
        return out;
      }
      at = heldOf(out);
      landed();
      if (!grown && !shrunk) part = full;
      grown = true;
      onProgress?.(at, total);
      if (at >= total) ask = true;
    } catch (err) {
      const next = judge(err);
      if ('stop' in next) throw next.stop;
      if (isApiError(err) && err.details.reason === 'not_finishing') throw err;
      if (next.rekey) {
        rekey(err);
        open.set(key, route);
        at = 0;
      }
      if (next.slow && part <= minPart && (slow += 1) >= MAX_TOO_SLOW) throw err;
      if (next.smaller) {
        part = Math.max(minPart, Math.floor(part / 2));
        shrunk = true;
      }
      // Never trust that a refusal's body came through the proxy: ask before sending again.
      ask = true;
      await recover(err, next);
    }
  }
}

/**
 * `studio.file_stream_abort`: gives up the person's staged upload under `requestKey` (a file the
 * key finished stays). Waits out a part still being written; best effort, never throws.
 */
export async function abortUpload(requestKey: string, sleep: (ms: number) => Promise<void> = (ms) => wait(ms), route = STREAM): Promise<boolean> {
  open.delete(requestKey);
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

/** Gives up `file`'s upload, if it has one in this tab: its staged bytes and its key. */
export function abandonUpload(file: Pick<File, 'name' | 'size' | 'lastModified'>, route?: string) {
  const key = readKeys()[fileIdentity(file)];
  forgetUploadKey(file);
  if (key) void abortUpload(key, undefined, route);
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
