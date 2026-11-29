import { describe, expect, it, vi } from 'vitest';
import { abortUpload, fileType, PART_LIMIT, PART_SIZE, streamUpload, uploadRefusal, UploadCancelled, WHOLE_MAX, type StoredFile } from './fileStream';

// The streamed upload's client (design 2026-11-29 §5.6.5): a small file whole, a large one in parts
// under one key; it asks how much is held before it starts and after every failed part, takes
// either answer shape, waits out `upload_busy` and taken stream turns, shrinks its parts after a
// slow one, starts over under a new key when the key holds another file, and gives up in the
// person's words when they must know.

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
}

/** A `fetch` answering from `answers` in turn (a body, `[status, body]`, or an Error to throw). */
function server(answers: Array<unknown>) {
  const seen: Seen[] = [];
  const queue = [...answers];
  vi.stubGlobal('fetch', vi.fn(async (_url: string, init: RequestInit) => {
    const headers = new Headers(init.headers);
    const body = init.body as Blob | undefined;
    seen.push({
      method: init.method ?? 'GET',
      range: headers.get('Content-Range'),
      key: headers.get('X-Jeeta-Request-Key'),
      type: headers.get('Content-Type'),
      name: headers.get('X-Jeeta-Filename'),
      size: body?.size ?? 0,
    });
    const next = queue.shift();
    if (next instanceof Error || next instanceof DOMException) throw next;
    const [status, payload] = Array.isArray(next) ? next : [200, next];
    return new Response(JSON.stringify(payload), { status: status as number, headers: { 'content-type': 'application/json' } });
  }));
  return seen;
}
const refusal = (code: string, details: Record<string, unknown>) => ({ code, message: code, details });
const file = (size: number, name = 'atolye.mp4', type = 'video/mp4') => new File([new Uint8Array(size)], name, { type });
const instant = async () => {};
const small = { whole: 8, part: 10, min: 4 };

describe('a file into the store', () => {
  it('goes whole when small, with its type, its name and its key, and no range', async () => {
    const seen = server([STORED]);
    const progress = vi.fn();
    const out = await streamUpload(file(8), { requestKey: 'k1', limits: small, onProgress: progress, sleep: instant });
    expect(out.id).toBe('f-1');
    expect(seen).toEqual([{ method: 'POST', range: null, key: 'k1', type: 'video/mp4', name: 'atolye.mp4', size: 8 }]);
    expect(progress).toHaveBeenLastCalledWith(8, 8);
  });

  it('names a file with no type by its extension', () => {
    expect(fileType({ type: '', name: 'IMG_0042.MOV' })).toBe('video/quicktime');
    expect(fileType({ type: '', name: 'kupa.jpeg' })).toBe('image/jpeg');
    expect(fileType({ type: '', name: 'raf.webp' })).toBe('image/webp');
    expect(fileType({ type: '', name: 'not' })).toBe('');
    expect(fileType({ type: 'image/png', name: 'x.jpg' })).toBe('image/png');
  });

  it('goes in parts when large: asks first, sends each part from what is held, ends with the file', async () => {
    const seen = server([{ received: 0, total: 25 }, { received: 10, total: 25 }, { received: 20, total: 25 }, STORED]);
    const progress = vi.fn();
    await streamUpload(file(25), { requestKey: 'k2', limits: small, onProgress: progress, sleep: instant });
    expect(seen.map((s) => [s.range, s.size])).toEqual([['bytes */25', 0], ['bytes 0-9/25', 10], ['bytes 10-19/25', 10], ['bytes 20-24/25', 5]]);
    expect(new Set(seen.map((s) => s.key))).toEqual(new Set(['k2']));
    expect(progress.mock.calls.map((c) => c[0])).toEqual([0, 0, 10, 20, 25]);
  });

  it('resumes from what the server holds, and takes the stored file as any answer', async () => {
    const resumed = server([{ received: 10, total: 25 }, STORED]);
    await streamUpload(file(25), { requestKey: 'k3', limits: small, sleep: instant });
    expect(resumed.map((s) => s.range)).toEqual(['bytes */25', 'bytes 10-19/25']);
    const done = server([STORED]);
    expect((await streamUpload(file(25), { requestKey: 'k3', limits: small, sleep: instant })).id).toBe('f-1');
    expect(done).toHaveLength(1);
  });

  it('asks before sending again after any failed part, whatever the failure', async () => {
    const seen = server([
      { received: 0, total: 25 },
      new TypeError('connection reset'),
      { received: 0, total: 25 },
      [409, refusal('CONFLICT', { reason: 'upload_busy', received: 0, total: 25 })],
      { received: 10, total: 25 },
      [503, refusal('UPSTREAM_UNAVAILABLE', { reason: 'upload_turns_taken' })],
      { received: 10, total: 25 },
      STORED,
    ]);
    const sleep = vi.fn(instant);
    await streamUpload(file(25), { requestKey: 'k4', limits: small, sleep });
    expect(seen.map((s) => s.range)).toEqual([
      'bytes */25', 'bytes 0-9/25', 'bytes */25', 'bytes 0-9/25', 'bytes */25', 'bytes 10-19/25', 'bytes */25', 'bytes 10-19/25',
    ]);
    // A busy upload and taken turns are waited out.
    expect(sleep).toHaveBeenCalledWith(3_000);
    expect(sleep).toHaveBeenCalledWith(5_000);
  });

  it('sends smaller parts after a slow one, and says the connection is too slow when it keeps on', async () => {
    const tooSlow = [422, refusal('VALIDATION', { field: 'body', reason: 'too_slow', min_bytes_per_second: 16384 })];
    const seen = server([{ received: 0, total: 25 }, [422, refusal('VALIDATION', { field: 'body', reason: 'deadline' })], { received: 0, total: 25 }, { received: 5, total: 25 }, tooSlow, { received: 5, total: 25 }, tooSlow, { received: 5, total: 25 }, tooSlow, { received: 5, total: 25 }, tooSlow]);
    const failure = await streamUpload(file(25), { requestKey: 'k5', limits: small, sleep: instant }).catch((e: unknown) => e);
    expect(seen.map((s) => s.range).slice(0, 4)).toEqual(['bytes */25', 'bytes 0-9/25', 'bytes */25', 'bytes 0-4/25']);
    expect(uploadRefusal(failure)).toBe('too_slow');
  });

  it('starts again under a new key when the key holds another file', async () => {
    const seen = server([
      { received: 0, total: 25 },
      [409, refusal('CONFLICT', { reason: 'upload_changed', received: 25, total: 25 })],
      { received: 0, total: 25 },
      { received: 10, total: 25 },
      { received: 20, total: 25 },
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
    server([[409, refusal('CONFLICT', { reason: 'too_many_uploads', per: 'person', open: 5, max: 5, received: 0, total: 25 })]]);
    expect(uploadRefusal(await streamUpload(file(25), { requestKey: 'k6', limits: small, sleep: instant }).catch((e: unknown) => e))).toBe('too_many_uploads');
    server([[422, refusal('VALIDATION', { field: 'media', reason: 'too_large', max_bytes: 200000000 })]]);
    expect(uploadRefusal(await streamUpload(file(8), { requestKey: 'k7', limits: small, sleep: instant }).catch((e: unknown) => e))).toBe('too_large');
    server([]);
    expect(uploadRefusal(await streamUpload(file(8, 'not', ''), { requestKey: 'k8', limits: small, sleep: instant }).catch((e: unknown) => e))).toBe('type');
  });

  it('stops when the person cancels, and gives the staged bytes up under its key', async () => {
    // The person's cancel aborts the part on its way.
    server([{ received: 0, total: 25 }, new DOMException('aborted', 'AbortError')]);
    const failure = await streamUpload(file(25), { requestKey: 'k9', limits: small, sleep: instant }).catch((e: unknown) => e);
    expect(failure).toBeInstanceOf(UploadCancelled);
    const controller = new AbortController();
    controller.abort();
    expect(await streamUpload(file(25), { requestKey: 'k9', limits: small, signal: controller.signal, sleep: instant }).catch((e: unknown) => e)).toBeInstanceOf(UploadCancelled);
    const seen = server([[409, refusal('CONFLICT', { reason: 'upload_busy', received: 0, total: 25 })], { discarded: true }]);
    expect(await abortUpload('k9', instant)).toBe(true);
    expect(seen.map((s) => [s.method, s.key])).toEqual([['DELETE', 'k9'], ['DELETE', 'k9']]);
  });

  it('sends at most two files at once, the person’s stream turns; a third waits for one', async () => {
    let open = 0;
    let most = 0;
    const ends: Array<() => void> = [];
    vi.stubGlobal('fetch', vi.fn(async () => {
      open += 1;
      most = Math.max(most, open);
      await new Promise<void>((resolve) => ends.push(resolve));
      open -= 1;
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

  it('never sends a body above the server’s part limit', () => {
    expect(PART_SIZE).toBeLessThanOrEqual(PART_LIMIT);
    expect(WHOLE_MAX).toBeLessThanOrEqual(PART_LIMIT);
    expect(PART_SIZE).toBe(32_000_000);
  });
});
