// Writes assets/story.js from story/ with the panel's own esbuild and three.js (run `pnpm install` in rust/panel first).
import { spawnSync } from 'node:child_process';
import { readdirSync } from 'node:fs';
import { fileURLToPath } from 'node:url';

const here = fileURLToPath(new URL('.', import.meta.url));
const modules = fileURLToPath(new URL('../../rust/panel/node_modules', import.meta.url));
const esbuild = readdirSync(`${modules}/.pnpm`).find(n => n.startsWith('esbuild@'));
if (!esbuild) throw new Error('esbuild is missing: run pnpm install in rust/panel');
const run = spawnSync(`${modules}/.pnpm/${esbuild}/node_modules/esbuild/bin/esbuild`,
  [`${here}story/main.mjs`, '--bundle', '--minify', '--format=esm', '--target=es2022', '--legal-comments=eof', '--log-level=warning', `--outfile=${here}assets/story.js`],
  { stdio: 'inherit', env: { ...process.env, NODE_PATH: modules } });
process.exit(run.status ?? 1);
