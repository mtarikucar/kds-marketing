// Renders assets/modules/*.webp from story/scenes.mjs, and share-en.png from them. Needs the panel's node_modules and
// Playwright with a Chromium: node site/landing/pictures.mjs
import { spawnSync } from 'node:child_process';
import { mkdirSync, mkdtempSync, readFileSync, readdirSync, writeFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';

const here = fileURLToPath(new URL('.', import.meta.url)); const modules = fileURLToPath(new URL('../../rust/panel/node_modules', import.meta.url));
const esbuild = readdirSync(`${modules}/.pnpm`).find(n => n.startsWith('esbuild@')); const out = join(mkdtempSync(join(tmpdir(), 'pictures-')), 'draw.js');
const draw = `import * as THREE from 'three'; import { camera, light } from './parts.mjs'; import { makeScene, names } from './scenes.mjs';
window.draw = (w, h) => { const c = document.createElement('canvas'); const r = new THREE.WebGLRenderer({ canvas: c, antialias: true, alpha: true, preserveDrawingBuffer: true }); r.setPixelRatio(2); r.setSize(w, h, false);
  const s = new THREE.Scene(); light(r, s, { shadow: 4096 }); const cam = camera(w / h); const half = document.createElement('canvas'); half.width = w; half.height = h; const two = half.getContext('2d'); two.imageSmoothingQuality = 'high';
  return names.map(id => { const m = makeScene(id); s.add(m); r.render(s, cam); m.removeFromParent(); two.clearRect(0, 0, w, h); two.drawImage(c, 0, 0, w, h); return [id, half.toDataURL('image/webp', 0.88)]; }); };`;
const made = spawnSync(`${modules}/.pnpm/${esbuild}/node_modules/esbuild/bin/esbuild`, ['--bundle', '--format=iife', `--outfile=${out}`, '--log-level=warning'], { input: draw, cwd: `${here}story`, stdio: ['pipe', 'inherit', 'inherit'], env: { ...process.env, NODE_PATH: modules } });
if (made.status) process.exit(made.status);

const { chromium } = createRequire(import.meta.url)('playwright');
const browser = await chromium.launch({ args: ['--use-gl=angle', '--use-angle=swiftshader', '--ignore-gpu-blocklist', '--enable-unsafe-swiftshader'] });
const page = await browser.newPage({ viewport: { width: 1200, height: 630 } });
await page.addScriptTag({ path: out });
const pictures = await page.evaluate(() => window.draw(960, 720)); mkdirSync(`${here}assets/modules`, { recursive: true });
for (const [id, url] of pictures) writeFileSync(`${here}assets/modules/${id}.webp`, Buffer.from(url.split(',')[1], 'base64'));

const by = Object.fromEntries(pictures); const font = readFileSync(`${here}assets/ibm-plex-sans-latin.woff2`).toString('base64'); const mark = readFileSync(`${here}assets/mark-180.png`).toString('base64');
await page.setContent(`<style>@font-face{font-family:P;src:url(data:font/woff2;base64,${font});font-weight:100 700}*{margin:0;box-sizing:border-box}body{width:1200px;height:630px;background:#fff;font-family:P;color:#14181f;overflow:hidden}
header{display:flex;align-items:center;gap:20px;padding:36px 44px 30px;font-size:46px;font-weight:600;letter-spacing:-.03em}header img{width:60px;border-radius:12px}header span{color:#525a66;font-weight:400}
main{display:grid;grid-template-columns:repeat(4,1fr);gap:14px;padding:0 44px}div{height:232px;background:#eceef0;display:grid;place-items:center;overflow:hidden}div img{width:106%}</style>
<header><img src="data:image/png;base64,${mark}">Jeeta <span>The store for AI agents</span></header><main>${['content', 'inbox', 'social', 'ads', 'prospects', 'outreach', 'design', 'yours'].map(id => `<div><img src="${by[id]}"></div>`).join('')}</main>`);
await page.evaluate(() => document.fonts.ready); await page.screenshot({ path: `${here}assets/share-en.png` });
await browser.close();
