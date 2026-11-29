import { afterEach, describe, expect, it, vi } from 'vitest';
import {
  abortUpload,
  abandonUpload,
  fileName,
  fileType,
  forgetUploadKey,
  GIVE_UP_MS,
  MAX_FINISHING,
  openUploads,
  PART_LIMIT,
  streamUpload,
  uploadKeyFor,
  uploadRefusal,
  UploadCancelled,
  type StoredFile,
} from './fileStream';

// The streamed upload's client (design 2026-11-29 §5.6.5): a small file whole, a large one in parts
// under one key (a small first part, then full ones); it asks how much is held before it starts and
// after every failed part, takes either answer shape, waits out busy uploads, taken turns and a
// lost connection with growing waits, cuts a request off that never answers, shrinks its parts
// after a slow one, starts over under a new key when the key holds another file, keeps the key in
// the tab, gives up open uploads when the page goes away, and gives up in the person's words when
// they must know.

const STORED: StoredFile = {
  id: 'f-1', workspace_id: 'w', mime: 'video/mp4', filename: 'a.mp4', sha256: 'x',
  created_at: '2026-11-29T10:00:00Z', cleanup_due_at: null, deleted_at: null, size_bytes: 25,
};

interface Seen {
  method: string;
  range: string | null;
  key: string | null;
  type: string | null;
  name: string | null;
  size: number;
  keepalive: boolean;
}

const HANG = Symbol('hang');
/**
 * A `fetch` answering from `answers` in turn: a body, `[status, body]`, an Error to throw, `HANG`
 * (no answer until the request is cut off), or a function of the request's range.
 */
function server(answers: Array<unknown>) {
  const seen: Seen[] = [];
  const queue = [...answers];
  vi.stubGlobal('fetch', vi.fn(async (_url: string, init: RequestInit) => {
    const headers = new Headers(init.headers);
    const body = init.body as Blob | undefined;
    const range = headers.get('Content-Range');
    seen.push({
      method: init.method ?? 'GET',
      range,
      key: headers.get('X-Jeeta-Request-Key'),
      type: headers.get('Content-Type'),
      name: headers.get('X-Jeeta-Filename'),
      size: body?.size ?? 0,
      keepalive: !!init.keepalive,
    });
    let next = queue.shift();
    if (typeof next === 'function') next = (next as (range: string | null) => unknown)(range);
    if (next === HANG) {
      return new Promise<Response>((_, reject) => {
        init.signal?.addEventListener('abort', () => reject(new DOMException('aborted', 'AbortError')));
      });
    }
    if (next instanceof Error || next instanceof DOMException) throw next;
    const [status, payload] = Array.isArray(next) ? next : [200, next ?? {}];
    return new Response(JSON.stringify(payload), { status: status as number, headers: { 'content-type': 'application/json' } });
  }));
  return seen;
}
const refusal = (code: string, details: Record<string, unknown>) => ({ code, message: code, details });
const file = (size: number, name = 'atolye.mp4', type = 'video/mp4') => new File([new Uint8Array(size)], name, { type, lastModified: 1 });
const instant = async () => {};
/** Whole up to 8 bytes; a first part of 5, then parts of 10, never under 2. */
const small = { whole: 8, first: 5, part: 10, min: 2 };
/** A fake clock that each wait moves on. */
function clock() {
  let t = 0;
  const waits: number[] = [];
  return { now: () => t, sleep: vi.fn(async (ms: number) => { waits.push(ms); t += ms; }), waits };
}

afterEach(() => {
  vi.unstubAllGlobals();
  window.sessionStorage.clear();
});

describe('a file into the store', () => {
  it('goes whole when small, with its type, its name and its key, and no range', async () => {
    const seen = server([STORED]);
    const progress = vi.fn();
    const out = await streamUpload(file(8), { requestKey: 'k1', limits: small, onProgress: progress, sleep: instant });
    expect(out.id).toBe('f-1');
    expect(seen).toEqual([{ method: 'POST', range: null, key: 'k1', type: 'video/mp4', name: 'atolye.mp4', size: 8, keepalive: false }]);
    expect(progress).toHaveBeenLastCalledWith(8, 8);
  });

  it('names a file with no type by its extension, and keeps a long name within 255 bytes', () => {
    expect(fileType({ type: '', name: 'IMG_0042.MOV' })).toBe('video/quicktime');
    expect(fileType({ type: '', name: 'kupa.jpeg' })).toBe('image/jpeg');
    expect(fileType({ type: '', name: 'raf.webp' })).toBe('image/webp');
    expect(fileType({ type: '', name: 'not' })).toBe('');
    expect(fileType({ type: 'image/png', name: 'x.jpg' })).toBe('image/png');
    const long = fileName(`${'ş'.repeat(200)}.mp4`);
    expect(new TextEncoder().encode(long).length).toBeLessThanOrEqual(255);
    expect(long.endsWith('.mp4')).toBe(true);
  });

  it('goes in parts when large: asks first, a small first part, then full ones, from what is held', async () => {
    const seen = server([{ received: 0, total: 25 }, { received: 5, total: 25 }, { received: 15, total: 25 }, STORED]);
    const progress = vi.fn();
    await streamUpload(file(25), { requestKey: 'k2', limits: small, onProgress: progress, sleep: instant });
    expect(seen.map((s) => [s.range, s.size])).toEqual([['bytes */25', 0], ['bytes 0-4/25', 5], ['bytes 5-14/25', 10], ['bytes 15-24/25', 10]]);
    expect(new Set(seen.map((s) => s.key))).toEqual(new Set(['k2']));
    expect(progress.mock.calls.map((c) => c[0])).toEqual([0, 0, 5, 15, 25]);
  });

  it('never sends a body above the server’s part limit, at the real sizes', async () => {
    const total = 120_000_000;
    const big = { name: 'buyuk.mp4', type: 'video/mp4', size: total, lastModified: 1, slice: () => new Blob([]) } as unknown as File;
    const seen = server([
      { received: 0, total },
      ...Array.from({ length: 10 }, () => (range: string | null) => {
        const end = Number(/bytes \d+-(\d+)\//.exec(range ?? '')?.[1]);
        return end + 1 >= total ? STORED : { received: end + 1, total };
      }),
    ]);
    await streamUpload(big, { requestKey: 'k-big', sleep: instant });
    const lengths = seen.slice(1).map((s) => {
      const [, a, b] = /bytes (\d+)-(\d+)\//.exec(s.range!)!;
      return Number(b) - Number(a) + 1;
    });
    expect(lengths[0]).toBe(1_000_000);
    expect(Math.max(...lengths)).toBeLessThanOrEqual(PART_LIMIT);
    expect(lengths.reduce((a, b) => a + b, 0)).toBe(total);
  });

  it('resumes from what the server holds, and takes the stored file as any answer', async () => {
    const resumed = server([{ received: 10, total: 25 }, STORED]);
    await streamUpload(file(25), { requestKey: 'k3', limits: small, sleep: instant });
    expect(resumed.map((s) => s.range)).toEqual(['bytes */25', 'bytes 10-19/25']);
    const done = server([STORED]);
    expect((await streamUpload(file(25), { requestKey: 'k3', limits: small, sleep: instant })).id).toBe('f-1');
    expect(done).toHaveLength(1);
  });

  it('asks before sending again after any failed part, waiting longer each time, the server’s own wait too', async () => {
    const seen = server([
      { received: 0, total: 25 },
      new TypeError('connection reset'),
      { received: 0, total: 25 },
      [409, refusal('CONFLICT', { reason: 'upload_busy', received: 0, total: 25 })],
      { received: 0, total: 25 },
      [503, refusal('UPSTREAM_UNAVAILABLE', { reason: 'upload_turns_taken', retry_after_s: 12 })],
      { received: 0, total: 25 },
      [409, refusal('CONFLICT', { reason: 'file_exists', received: 0, total: 25 })],
      { received: 5, total: 25 },
      STORED,
    ]);
    const c = clock();
    await streamUpload(file(25), { requestKey: 'k4', limits: small, sleep: c.sleep, now: c.now });
    expect(seen.map((s) => s.range)).toEqual([
      'bytes */25', 'bytes 0-4/25', 'bytes */25', 'bytes 0-4/25', 'bytes */25', 'bytes 0-4/25', 'bytes */25', 'bytes 0-4/25', 'bytes */25', 'bytes 5-14/25',
    ]);
    // 2 s, then busy 3 s doubled, then the server's 12 s over 5 s × 4, then 2 s × 8.
    expect(c.waits).toEqual([2_000, 6_000, 20_000, 16_000]);
  });

  it('outlasts a busy part the server reads for up to a minute, and gives up once 3 minutes pass with nothing landing', async () => {
    const busy = [409, refusal('CONFLICT', { reason: 'upload_busy', received: 0, total: 25 })];
    const asks = (n: number) => Array.from({ length: n }, () => [{ received: 0, total: 25 }, busy]).flat();
    server([...asks(6), { received: 0, total: 25 }, STORED]);
    const c = clock();
    await streamUpload(file(25), { requestKey: 'k5', limits: small, sleep: c.sleep, now: c.now });
    expect(c.waits.reduce((a, b) => a + b, 0)).toBeGreaterThan(90_000);
    // A connection that never comes back: the person is told, not left waiting.
    const lost = Array.from({ length: 40 }, () => new TypeError('offline'));
    const seen = server(lost);
    const d = clock();
    const failure = await streamUpload(file(25), { requestKey: 'k6', limits: small, sleep: d.sleep, now: d.now }).catch((e: unknown) => e);
    expect((failure as { code?: string }).code).toBe('NETWORK');
    expect(d.now()).toBeGreaterThan(GIVE_UP_MS);
    expect(seen.length).toBeLessThan(40);
  });

  it('waits for the device to be online again before it tries', async () => {
    server([{ received: 0, total: 25 }, new TypeError('offline'), { received: 0, total: 25 }, { received: 5, total: 25 }, STORED]);
    const onLine = vi.spyOn(navigator, 'onLine', 'get').mockReturnValue(false);
    const sleep = vi.fn(instant);
    const done = streamUpload(file(25), { requestKey: 'k7', limits: small, sleep });
    await new Promise((r) => setTimeout(r, 20));
    expect(sleep).not.toHaveBeenCalled();
    onLine.mockReturnValue(true);
    window.dispatchEvent(new Event('online'));
    expect((await done).id).toBe('f-1');
    onLine.mockRestore();
  });

  it('cuts off a request that never answers and asks again, apart from the person’s cancel', async () => {
    const seen = server([{ received: 0, total: 25 }, HANG, { received: 0, total: 25 }, { received: 5, total: 25 }, STORED]);
    const out = await streamUpload(file(25), { requestKey: 'k8', limits: small, sleep: instant, timeout: () => 30 });
    expect(out.id).toBe('f-1');
    expect(seen.map((s) => s.range).slice(0, 3)).toEqual(['bytes */25', 'bytes 0-4/25', 'bytes */25']);
  });

  it('sends a whole file that does not come through at once in parts', async () => {
    const seen = server([[422, refusal('VALIDATION', { field: 'body', reason: 'deadline' })], { received: 0, total: 6 }, { received: 2, total: 6 }, STORED]);
    await streamUpload(file(6), { requestKey: 'k9', limits: { whole: 8, first: 2, part: 4, min: 1 }, sleep: instant });
    expect(seen.map((s) => s.range)).toEqual([null, 'bytes */6', 'bytes 0-1/6', 'bytes 2-5/6']);
  });

  it('sends smaller parts after a slow one, and says the connection is too slow when it keeps on', async () => {
    const tooSlow = [422, refusal('VALIDATION', { field: 'body', reason: 'too_slow', min_bytes_per_second: 16384 })];
    const seen = server([{ received: 0, total: 25 }, { received: 5, total: 25 }, [422, refusal('VALIDATION', { field: 'body', reason: 'deadline' })], { received: 5, total: 25 }, { received: 10, total: 25 },
      tooSlow, { received: 10, total: 25 }, tooSlow, { received: 10, total: 25 }, tooSlow, { received: 10, total: 25 }, tooSlow, { received: 10, total: 25 }, tooSlow]);
    const failure = await streamUpload(file(25), { requestKey: 'k10', limits: small, sleep: instant }).catch((e: unknown) => e);
    expect(seen.map((s) => s.range).slice(0, 5)).toEqual(['bytes */25', 'bytes 0-4/25', 'bytes 5-14/25', 'bytes */25', 'bytes 5-9/25']);
    expect(uploadRefusal(failure)).toBe('too_slow');
  });

  it('stops asking when every byte is held and no file ever comes back', async () => {
    const seen = server(Array.from({ length: MAX_FINISHING + 5 }, () => ({ received: 25, total: 25 })));
    const failure = await streamUpload(file(25), { requestKey: 'k11', limits: small, sleep: instant }).catch((e: unknown) => e);
    expect((failure as { details?: { reason?: string } }).details?.reason).toBe('not_finishing');
    expect(seen.length).toBe(MAX_FINISHING + 1);
  });

  it('starts again under a new key when the key holds another file', async () => {
    const seen = server([
      { received: 0, total: 25 },
      [409, refusal('CONFLICT', { reason: 'upload_changed', received: 25, total: 25 })],
      { received: 0, total: 25 },
      { received: 5, total: 25 },
      { received: 15, total: 25 },
      STORED,
    ]);
    const onKey = vi.fn();
    await streamUpload(file(25), { requestKey: 'old', limits: small, onKey, sleep: instant });
    const fresh = onKey.mock.calls[0][0] as string;
    expect(fresh).not.toBe('old');
    expect(seen.map((s) => s.key)).toEqual(['old', 'old', fresh, fresh, fresh, fresh]);
    expect(seen[2].range).toBe('bytes */25');
  });

  it('gives up in the person’s words when they must know', async () => {
    server([{ received: 0, total: 25 }, [409, refusal('CONFLICT', { reason: 'too_many_uploads', per: 'person', open: 5, max: 5, received: 0, total: 25 })]]);
    expect(uploadRefusal(await streamUpload(file(25), { requestKey: 'k12', limits: small, sleep: instant }).catch((e: unknown) => e))).toBe('too_many_uploads');
    server([[422, refusal('VALIDATION', { field: 'media', reason: 'too_large', max_bytes: 200000000 })]]);
    expect(uploadRefusal(await streamUpload(file(8), { requestKey: 'k13', limits: small, sleep: instant }).catch((e: unknown) => e))).toBe('too_large');
    server([]);
    expect(uploadRefusal(await streamUpload(file(8, 'not', ''), { requestKey: 'k14', limits: small, sleep: instant }).catch((e: unknown) => e))).toBe('type');
  });

  it('stops when the person cancels, and gives the staged bytes up under its key', async () => {
    server([{ received: 0, total: 25 }, HANG]);
    const controller = new AbortController();
    const failure = streamUpload(file(25), { requestKey: 'k15', limits: small, signal: controller.signal, sleep: instant }).catch((e: unknown) => e);
    await vi.waitFor(() => expect(openUploads().has('k15')).toBe(true));
    controller.abort();
    expect(await failure).toBeInstanceOf(UploadCancelled);
    const seen = server([[409, refusal('CONFLICT', { reason: 'upload_busy', received: 0, total: 25 })], { discarded: true }]);
    expect(await abortUpload('k15', instant)).toBe(true);
    expect(seen.map((s) => [s.method, s.key])).toEqual([['DELETE', 'k15'], ['DELETE', 'k15']]);
    expect(openUploads().has('k15')).toBe(false);
  });

  it('sends at most two files at once, the person’s stream turns; a third waits for one', async () => {
    let busy = 0;
    let most = 0;
    const ends: Array<() => void> = [];
    vi.stubGlobal('fetch', vi.fn(async () => {
      busy += 1;
      most = Math.max(most, busy);
      await new Promise<void>((resolve) => ends.push(resolve));
      busy -= 1;
      return new Response(JSON.stringify(STORED), { status: 200, headers: { 'content-type': 'application/json' } });
    }));
    const three = [1, 2, 3].map((n) => streamUpload(file(8), { requestKey: `t${n}`, limits: small, sleep: instant }));
    await vi.waitFor(() => expect(ends).toHaveLength(2));
    await new Promise((resolve) => setTimeout(resolve, 20));
    expect(ends).toHaveLength(2);
    ends[0]();
    await vi.waitFor(() => expect(ends).toHaveLength(3));
    ends[1]();
    ends[2]();
    await Promise.all(three);
    expect(most).toBe(2);
  });
});

describe('an upload that is left', () => {
  it('keeps one key per file in the tab, so a retry or a reload resumes it', () => {
    const f = file(25, 'kupa.mp4');
    const key = uploadKeyFor(f);
    expect(uploadKeyFor(file(25, 'kupa.mp4'))).toBe(key);
    expect(JSON.parse(window.sessionStorage.getItem('jeeta.uploadKeys')!)).toEqual({ 'kupa.mp4:25:1': key });
    expect(uploadKeyFor(file(26, 'kupa.mp4'))).not.toBe(key);
    forgetUploadKey(f);
    expect(uploadKeyFor(f)).not.toBe(key);
  });

  it('gives a dismissed file’s staged bytes up and forgets its key', async () => {
    const f = file(25, 'birak.mp4');
    const key = uploadKeyFor(f);
    const seen = server([{ discarded: true }]);
    abandonUpload(f);
    await vi.waitFor(() => expect(seen).toHaveLength(1));
    expect(seen[0]).toMatchObject({ method: 'DELETE', key });
    expect(window.sessionStorage.getItem('jeeta.uploadKeys')).toBe('{}');
  });

  it('gives every open upload up when the page goes away, with a request that outlives it', async () => {
    const seen = server([{ received: 0, total: 25 }, HANG, {}]);
    const controller = new AbortController();
    const going = streamUpload(file(25), { requestKey: 'k-leave', limits: small, signal: controller.signal, sleep: instant }).catch(() => null);
    await vi.waitFor(() => expect(seen).toHaveLength(2));
    window.dispatchEvent(new Event('pagehide'));
    expect(seen.slice(2)).toContainEqual(expect.objectContaining({ method: 'DELETE', key: 'k-leave', keepalive: true }));
    controller.abort();
    await going;
  });
});
