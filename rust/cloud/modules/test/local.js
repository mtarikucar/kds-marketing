// The Worker in Cloudflare's own runtime on this machine. `node test/local.js` serves it on port 8791.
import { fileURLToPath } from "node:url";
import { Miniflare } from "miniflare";

export const KEY = "for-this-test-alone";

export async function local(options = {}) {
  const root = fileURLToPath(new URL("..", import.meta.url));
  const worker = new Miniflare({
    modulesRoot: root,
    rootPath: root,
    modules: [
      { type: "ESModule", path: "src/index.js" },
      { type: "ESModule", path: "src/box.js" },
      { type: "CompiledWasm", path: "dist/box.wasm" },
    ],
    compatibilityDate: "2026-08-01",
    durableObjects: { INSTALLATIONS: { className: "Installation", useSQLite: true } },
    bindings: { KEY, EU: false },
    ...options,
  });
  await worker.ready;
  return worker;
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  await local({ port: 8791 });
  console.log("http://127.0.0.1:8791");
}
