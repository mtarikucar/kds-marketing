// The Worker in Cloudflare's own runtime on this machine. `node test/local.js` serves it on a free port.
import { fileURLToPath } from 'node:url';
import { Miniflare } from 'miniflare';

export const KEY = 'for-this-test-alone';

export async function local(options = {}) {
  const worker = new Miniflare({
    modules: true,
    scriptPath: fileURLToPath(new URL('../src/index.js', import.meta.url)),
    compatibilityDate: '2026-08-01',
    r2Buckets: ['STORE', 'OTHERS'],
    bindings: { KEY, MAX_BYTES: Number(process.env.MAX_BYTES ?? 1_000_000_000), RENEW_AFTER_DAYS: 31 },
    ...options,
  });
  return { worker, url: await worker.ready };
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  console.log((await local()).url.origin);
}
