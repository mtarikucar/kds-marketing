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
const words = { title: 'Title', body: 'Body' };
const note = (name: string, extra: object = {}) =>
  writeFileSync(join(panel, 'release-notes', `${name}.json`), JSON.stringify({ ...words, ...extra }));

beforeEach(() => {
  repo = mkdtempSync(join(tmpdir(), 'jeeta-release-'));
  panel = join(repo, 'rust/panel');
  mkdirSync(join(panel, 'release-notes'), { recursive: true });
  git('init', '-q', '-b', 'trunk');
  writeFileSync(join(panel, 'release-base.json'), JSON.stringify({ major: 3, step: 1 }));
  note('first');
  commit('one');
});
afterEach(() => rmSync(repo, { recursive: true, force: true }));

describe('the release read from Git', () => {
  it('raises the last number for each merged change, the middle one when it brings a note', () => {
    commit('two');
    expect(readRelease(panel, '')!.version).toBe('v3.0.1');
    git('checkout', '-q', '-b', 'change');
    note('merged');
    commit('a');
    commit('b');
    git('checkout', '-q', 'trunk');
    git('merge', '-q', '--no-ff', '-m', 'three', 'change');
    expect(readRelease(panel, '')!.version).toBe('v3.1.0');
    note('first', { title: 'Corrected', body: 'Body' });
    commit('four: rewording a note keeps its version');
    const release = readRelease(panel, '')!;
    expect([release.step, release.version]).toEqual([4, 'v3.1.1']);
    expect(release.notes.map((n) => [n.version, n.title])).toEqual([['v3.1.0', 'Title'], ['v3.0.0', 'Corrected']]);
    expect(release.notes[0].date).toMatch(/^\d{4}-\d{2}-\d{2}$/);
  });

  it('takes a step written into a note without renaming that release, and refuses one that does not exist', () => {
    commit('two');
    note('late', { version: 2 });
    commit('three');
    const release = readRelease(panel, '')!;
    expect(release.version).toBe('v3.1.0');
    expect(release.notes.map((n) => n.version)).toEqual(['v3.0.1', 'v3.0.0']);
    note('late', { version: 9 });
    expect(() => readRelease(panel, '')).toThrow('late.json');
  });

  it('opens a new major at the step that brings the note named for it', () => {
    writeFileSync(join(panel, 'release-base.json'), JSON.stringify({ major: 3, step: 1, then: ['own'] }));
    commit('two: the note is not written yet');
    expect(readRelease(panel, '')!.version).toBe('v3.0.1');
    note('own');
    commit('three');
    expect(readRelease(panel, '')!.version).toBe('v4.0.0');
    note('next');
    commit('four');
    commit('five');
    const release = readRelease(panel, '')!;
    expect(release.version).toBe('v4.1.1');
    expect(release.notes.map((n) => n.version)).toEqual(['v4.1.0', 'v4.0.0', 'v3.0.0']);
  });

  it('refuses a note without a body', () => {
    writeFileSync(join(panel, 'release-notes/half.json'), JSON.stringify({ title: 'Only a title' }));
    expect(() => readRelease(panel, '')).toThrow('half.json');
  });

  it('names no version without the whole history, and then fails a release build', () => {
    writeFileSync(join(repo, '.git/shallow'), `${git('rev-parse', 'HEAD')}\n`);
    expect(readRelease(panel, '')).toBeNull();
    expect(() => readRelease(panel, 'v3.0.0')).toThrow('release v3.0.0 expected');
  });
});
