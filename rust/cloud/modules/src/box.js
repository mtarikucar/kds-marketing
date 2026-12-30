// Starts the closed box (`jt_own_box`, as WebAssembly) for one job. It is given two pipes and a clock
// and nothing else: no network, no storage, no other business. Every job gets an instance of its own,
// with memory nobody used before.
//
// The box asks Jeeta by writing a question and reading the answer. When the answer is not here yet the
// run ends there; once Jeeta has given it the same job runs again from the start with it. That comes to
// the same place because nothing in the box varies: the clock and the random numbers begin alike.

/** How long one look at the clock takes, in ns. A Worker's own clock stands still while code runs, so
 *  the box's time limit (`TIME`, 5 s) counts steps here: the engine looks once every few
 *  thousand, which takes it about this long. */
const TICK = 100_000n;
const OK = 0, BADF = 8, NOSYS = 52;
class Ended extends Error {}
class Waits extends Error {}

/** Runs the box over `input` (chunks of bytes). `now` is when the job was given, in ms.
 *  Answers what it wrote, whether it `waits` for more input and how often it looked at the clock. */
export async function start(module, input, now) {
  const written = [];
  let size = 0, chunk = 0, at = 0, waits = false, ticks = 0n, seed = 0x9e3779b9 ^ (now >>> 0);
  let memory;
  const view = () => new DataView(memory.buffer);
  const begun = BigInt(Math.trunc(now)) * 1_000_000n;
  const known = {
    args_sizes_get: (n, len) => { view().setUint32(n, 0, true); view().setUint32(len, 0, true); return OK; },
    args_get: () => OK,
    environ_sizes_get: (n, len) => { view().setUint32(n, 0, true); view().setUint32(len, 0, true); return OK; },
    environ_get: () => OK,
    clock_time_get: (id, _, to) => {
      if (id === 1) ticks += TICK;
      view().setBigUint64(to, id === 1 ? ticks : begun, true);
      return OK;
    },
    random_get: (to, len) => {
      const bytes = new Uint8Array(memory.buffer, to, len);
      for (let i = 0; i < len; i++) { seed = Math.imul(seed ^ (seed >>> 15), 0x2c1b3c6d) + 0x6d2b79f5 | 0; bytes[i] = seed >>> 24; }
      return OK;
    },
    fd_read: (fd, parts, n, read) => {
      if (fd !== 0) return BADF;
      let got = 0;
      const v = view();
      for (let i = 0; i < n; i++) {
        let to = v.getUint32(parts + 8 * i, true), room = v.getUint32(parts + 8 * i + 4, true);
        while (room > 0) {
          if (chunk === input.length) {
            // Only part of a read that got nothing at all is the box waiting for an answer.
            if (got === 0) { waits = true; throw new Waits(); }
            v.setUint32(read, got, true);
            return OK;
          }
          const piece = input[chunk].subarray(at, at + room);
          new Uint8Array(memory.buffer, to, piece.length).set(piece);
          to += piece.length; room -= piece.length; got += piece.length; at += piece.length;
          if (at === input[chunk].length) { chunk++; at = 0; }
        }
      }
      v.setUint32(read, got, true);
      return OK;
    },
    fd_write: (fd, parts, n, wrote) => {
      const v = view();
      let sum = 0;
      for (let i = 0; i < n; i++) {
        const from = v.getUint32(parts + 8 * i, true), len = v.getUint32(parts + 8 * i + 4, true);
        if (fd === 1) { written.push(new Uint8Array(memory.buffer, from, len).slice()); size += len; }
        sum += len;
      }
      v.setUint32(wrote, sum, true);
      return OK;
    },
    fd_fdstat_get: (fd, to) => {
      if (fd > 2) return BADF;
      new Uint8Array(memory.buffer, to, 24).fill(0);
      view().setUint8(to, 2);
      return OK;
    },
    proc_exit: (code) => { throw new Ended(String(code)); },
    // No directory was handed over.
    fd_prestat_get: () => BADF,
    sched_yield: () => OK,
  };
  const wasi = {};
  for (const { module: from, name } of WebAssembly.Module.imports(module)) {
    if (from !== "wasi_snapshot_preview1") throw new Error(`the box asks for ${from}`);
    wasi[name] = known[name] ?? (() => NOSYS);
  }
  const box = await WebAssembly.instantiate(module, { wasi_snapshot_preview1: wasi });
  memory = box.exports.memory;
  let error = null;
  try {
    box.exports._start();
  } catch (e) {
    if (!(e instanceof Ended) && !(e instanceof Waits)) error = e;
  }
  const bytes = new Uint8Array(size);
  let to = 0;
  for (const w of written) { bytes.set(w, to); to += w.length; }
  return { bytes, waits, error: error && String(error), looks: Number(ticks / TICK) };
}
