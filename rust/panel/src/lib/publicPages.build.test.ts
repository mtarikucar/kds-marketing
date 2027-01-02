import { readdirSync, readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import { render } from '../../../../site/landing/pages.mjs';

const note = (date: string, title: string) => ({ date, version: 'v3.1.0', title, body: `${title} body` });
const files = render([note('2026-12-30', 'Mail <b>& more</b>'), note('2026-12-30', 'Second'), note('2026-12-28', 'Older')]);

describe('the public pages the build writes', () => {
  it('gives each day with news one page that links to the days beside it', () => {
    expect(files['blog/2026-12-29/index.html']).toBeUndefined();
    expect(files['blog/2026-12-30/index.html']).toContain('Second body');
    expect(files['blog/2026-12-30/index.html']).toContain('href="/blog/2026-12-28/"');
    expect(files['blog/2026-12-28/index.html']).toContain('href="/blog/2026-12-30/"');
  });

  it('shows a note as words, never as markup', () => {
    for (const [name, text] of Object.entries(files)) expect(text, name).not.toContain('<b>& more</b>');
  });

  it('keeps every note of a day with dozens of them', () => {
    const many = render(Array.from({ length: 40 }, (_, i) => note('2026-12-30', `News ${i}.`)))['blog/2026-12-30/index.html'];
    for (let i = 0; i < 40; i += 1) expect(many).toContain(`News ${i}. body`);
  });

  it('names every page in the sitemap, and only pages there are', () => {
    const named = [...files['sitemap.xml'].matchAll(/<loc>https:\/\/jeetagrowth\.com\/(.*?)<\/loc>/g)].map((m) => `${m[1]}index.html`).sort();
    expect(named).toEqual(['index.html', ...Object.keys(files).filter((f) => f.endsWith('.html'))].sort());
  });

  it('links only to pages there are, the home page or the application', () => {
    const app = /^\/(landing|login|register|privacy|terms|data-deletion)(\/|$)/;
    for (const [name, text] of Object.entries(files)) {
      for (const [, path] of text.matchAll(/href="(\/[^"#?]*)/g)) {
        if (path === '/' || app.test(path)) continue;
        expect(files[path.endsWith('/') ? `${path.slice(1)}index.html` : path.slice(1)], `${name} links to ${path}`).toBeDefined();
      }
    }
  });

  it('leaves the two marks the server puts the offered modules between', () => {
    expect(files['blog/modules/index.html']).toMatch(/<!--offers-->.+<!--\/offers-->/s);
  });

  it('holds only files the server agrees to install', () => {
    const root = `${process.cwd()}/../../`;
    const rule = readFileSync(`${root}rust/deploy/ci-deploy.sh`, 'utf8').match(/\|(assets\/\[A-Za-z0-9\].*?\\\.\(.*?\))\)\$'/)?.[1];
    expect(rule).toBeDefined();
    for (const entry of readdirSync(`${root}site/landing/assets`, { withFileTypes: true })) {
      expect(entry.isFile(), `${entry.name} is a folder; the server takes plain files only`).toBe(true);
      expect(`assets/${entry.name}`).toMatch(new RegExp(`^${rule}$`));
    }
  });
});
