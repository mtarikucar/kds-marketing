import { execFileSync } from 'node:child_process';
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { readRelease } from '../../release';

let repo: string;
let panel: string;
const git = (...args: string[]) =>
  execFileSync('git', ['-C', repo, '-c', 'user.name=t', '-c', 'user.email=t@example.test', '-c', 'commit.gpgsign=false', ...args], { encoding: 'utf8' }).trim();
const commit = (message: string) => { git('add', '-A'); git('commit', '-q', '--allow-empty', '-m', message); };
const words = { title: 'Başlık', body: 'Gövde' };
const note = (name: string, extra: object = {}) =>
  writeFileSync(join(panel, 'release-notes', `${name}.json`), JSON.stringify({ tr: words, en: words, ...extra }));

beforeEach(() => {
  repo = mkdtempSync(join(tmpdir(), 'jeeta-release-'));
  panel = join(repo, 'rust/panel');
  mkdirSync(join(panel, 'release-notes'), { recursive: true });
  git('init', '-q', '-b', 'trunk');
  note('first');
  commit('one');
});
afterEach(() => rmSync(repo, { recursive: true, force: true }));

describe('the release read from Git', () => {
  it('goes up by one for each merged change and dates notes by the version that added them', () => {
    commit('two');
    git('checkout', '-q', '-b', 'change');
    note('merged');
    commit('a');
    commit('b');
    git('checkout', '-q', 'trunk');
    git('merge', '-q', '--no-ff', '-m', 'three', 'change');
    note('first', { tr: { title: 'Düzeltildi', body: 'Gövde' } });
    commit('four: rewording a note keeps its version');
    const release = readRelease(panel, '')!;
    expect(release.version).toBe(4);
    expect(release.notes.map((n) => [n.version, n.tr.title])).toEqual([[3, 'Başlık'], [1, 'Düzeltildi']]);
    expect(release.notes[0].date).toMatch(/^\d{4}-\d{2}-\d{2}$/);
  });

  it('takes a version written into a note, and refuses one that does not exist', () => {
    commit('two');
    note('late', { version: 1 });
    commit('three');
    expect(readRelease(panel, '')!.notes.map((n) => n.version)).toEqual([1, 1]);
    note('late', { version: 9 });
    expect(() => readRelease(panel, '')).toThrow('late.json');
  });

  it('refuses a note without both languages', () => {
    note('half', { en: { title: 'Only a title' } });
    expect(() => readRelease(panel, '')).toThrow('half.json');
  });

  it('names no version without the whole history, and then fails a release build', () => {
    writeFileSync(join(repo, '.git/shallow'), `${git('rev-parse', 'HEAD')}\n`);
    expect(readRelease(panel, '')).toBeNull();
    expect(() => readRelease(panel, '1')).toThrow('release 1 expected');
  });
});
