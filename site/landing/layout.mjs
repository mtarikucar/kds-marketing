// What every public page shares: the head, the bar on top and the foot. The panel's icons are in icons.mjs.
import { createHash } from 'node:crypto';
import { readFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import icons from './icons.mjs';

export const SITE = 'https://jeetagrowth.com';
export const A = '/landing/assets/';
const assets = join(dirname(fileURLToPath(import.meta.url)), 'assets');
const version = file => createHash('sha256').update(readFileSync(join(assets, file))).digest('hex').slice(0, 10);
export const esc = t => String(t).replaceAll('&', '&amp;').replaceAll('<', '&lt;').replaceAll('>', '&gt;').replaceAll('"', '&quot;');
const shapes = k => icons[k].map(([tag, at]) => `<${tag} ${Object.entries(at).map(([a, v]) => `${a}="${v}"`).join(' ')}/>`).join('');
export const icon = k => `<svg class="icon" viewBox="0 0 24 24" aria-hidden="true">${shapes(k)}</svg>`;
export const symbols = ids => `<svg width="0" height="0" style="position:absolute" aria-hidden="true">${ids.map(k => `<symbol id="i-${k}" viewBox="0 0 24 24">${shapes(k)}</symbol>`).join('')}</svg>`;
export const day = iso => new Date(`${iso}T12:00:00Z`).toLocaleDateString('en-GB', { day: 'numeric', month: 'long', year: 'numeric', timeZone: 'UTC' });

const nav = [['/how-to-use/', 'How to use'], ['/#modules', 'Modules'], ['/#sell', 'Offer a module']];
export const organization = { '@type': 'Organization', '@id': `${SITE}/#organization`, name: 'Jeeta', alternateName: 'Jeeta Growth', url: `${SITE}/`, logo: `${SITE}${A}mark-180.png` };
export const website = { '@type': 'WebSite', '@id': `${SITE}/#website`, url: `${SITE}/`, name: 'Jeeta', inLanguage: 'en', publisher: { '@id': `${SITE}/#organization` } };

/** `graph` repeats only what the page shows. `plain` is a page of text, dark on white, without the stage. */
export function document({ path, title, description, type = 'website', graph = [], body, plain = false, script = '', shareAlt = 'Jeeta: take a job off the shelf, your AI agent runs it' }) {
  const url = SITE + path;
  const link = ([href, text]) => `<a href="${plain ? href : href.replace(/^\/#/, '#')}"${href === path ? ' aria-current="page"' : ''}>${text}</a>`;
  return `<!doctype html>
<html lang="en">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width, initial-scale=1">
  <title>${esc(title)}</title>
  <meta name="description" content="${esc(description)}">
  <link rel="canonical" href="${url}">
  <meta name="robots" content="index, follow, max-image-preview:large">
  <meta name="theme-color" content="${plain ? '#ffffff' : '#1f4b99'}">
  <meta property="og:type" content="${type}">
  <meta property="og:site_name" content="Jeeta">
  <meta property="og:locale" content="en_US">
  <meta property="og:url" content="${url}">
  <meta property="og:title" content="${esc(title)}">
  <meta property="og:description" content="${esc(description)}">
  <meta property="og:image" content="${SITE}${A}share-en.png">
  <meta property="og:image:width" content="1200">
  <meta property="og:image:height" content="630">
  <meta property="og:image:alt" content="${esc(shareAlt)}">
  <meta name="twitter:card" content="summary_large_image">
  <link rel="icon" type="image/png" sizes="96x96" href="${A}mark-96.png">
  <link rel="apple-touch-icon" href="${A}mark-180.png">
  <link rel="alternate" type="application/rss+xml" title="Jeeta blog" href="/blog/feed.xml">
  <link rel="preload" href="${A}ibm-plex-sans-latin.woff2" as="font" type="font/woff2" crossorigin>
  <link rel="stylesheet" href="${A}landing.css?v=${version('landing.css')}">${script ? `\n  <script type="module" src="${A}${script}?v=${version(script)}"></script>` : ''}
  <script type="application/ld+json">${JSON.stringify({ '@context': 'https://schema.org', '@graph': [organization, website, ...graph] }).replaceAll('<', '\\u003c')}</script>
</head>
<body${plain ? ' class="plain"' : ''}>
<a class="skip" href="#main">Skip to content</a>
<header class="top wrap">
  <a class="brand" href="/"><img src="${A}mark-96.png" width="32" height="32" alt="">Jeeta</a>
  <nav class="sections" aria-label="Pages">${nav.map(link).join('')}</nav>
  <nav class="account" aria-label="Account"><a href="/login">Sign in</a><a class="button ${plain ? '' : 'light '}small" href="/register">Create account</a></nav>
</header>
${body}
<footer class="wrap">
  <p><strong>Jeeta</strong> The marketplace of modules for AI agents</p>
  <nav aria-label="More"><a href="/blog/">Blog</a><a href="/how-to-use/">How to use</a><a href="/privacy">Privacy</a><a href="/terms">Terms</a><a href="/data-deletion">Data deletion</a><a href="/terms#en-module-sales">Sales and refunds</a><a href="/terms#en-about">About us</a></nav>
</footer>
</body>
</html>
`;
}
