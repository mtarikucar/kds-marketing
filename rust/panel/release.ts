import { execFileSync } from 'node:child_process';
import { readFileSync, readdirSync } from 'node:fs';
import { join } from 'node:path';

/** What a release tells the customer, in the panel's two languages. */
export interface ReleaseText { title: string; body: string }
export interface ReleaseNote { version: number; date: string; tr: ReleaseText; en: ReleaseText }
export interface Release { version: number; date: string; notes: ReleaseNote[] }

/** The newest notes the panel carries; older ones stay in the repository. */
const KEPT = 30;

function text(file: string, language: string, value: unknown): ReleaseText {
  const { title, body } = (value ?? {}) as Partial<ReleaseText>;
  if (!title?.trim() || !body?.trim()) throw new Error(`${file}: "${language}" needs a title and a body`);
  return { title, body };
}

/**
 * The release this checkout is, read from Git alone (README, "Sürüm ve yenilikler").
 *
 * - The version is the number of steps on the release branch (`--first-parent`): a merged pull
 *   request is one step however many commits it holds, so each release is one above the last.
 * - A note in `release-notes/` belongs to the version that added its file; its author names no
 *   number. `"version"` in the file overrides that, for notes written after the fact.
 *
 * Null where the history is missing (no Git, or a shallow clone, whose count would be wrong). A
 * release build names the number it expects in `JEETA_RELEASE_NUMBER` and fails on any other.
 */
export function readRelease(panelDir: string, expected = process.env.JEETA_RELEASE_NUMBER): Release | null {
  const release = fromGit(panelDir);
  if (expected && String(release?.version) !== expected) {
    throw new Error(`release ${expected} expected, Git says ${release?.version ?? 'nothing'}`);
  }
  return release;
}

function fromGit(panelDir: string): Release | null {
  const git = (...args: string[]) =>
    execFileSync('git', ['-C', panelDir, ...args], { encoding: 'utf8', stdio: ['ignore', 'pipe', 'ignore'], maxBuffer: 1 << 26 }).trim();
  let steps: [string, string][];
  try {
    if (git('rev-parse', '--is-shallow-repository') !== 'false') return null;
    steps = git('log', '--first-parent', '--reverse', '--format=%H %cs').split('\n').map((line) => line.split(' ') as [string, string]);
  } catch {
    return null;
  }
  const version = steps.length;
  const dateOf = (at: number) => steps[at - 1][1];
  const versionOf = new Map(steps.map(([sha], i) => [sha, i + 1]));

  // Oldest first, so a file keeps the version that first added it.
  const addedIn = new Map<string, number>();
  let at = version;
  for (const line of git('log', '--first-parent', '--diff-merges=first-parent', '--no-renames', '--reverse', '--diff-filter=A', '--name-only', '--format=%H', '--', 'release-notes').split('\n')) {
    if (versionOf.has(line)) at = versionOf.get(line)!;
    else if (line) {
      const name = line.slice(line.lastIndexOf('/') + 1);
      if (!addedIn.has(name)) addedIn.set(name, at);
    }
  }

  const dir = join(panelDir, 'release-notes');
  const notes = readdirSync(dir).filter((name) => name.endsWith('.json')).map((name): ReleaseNote => {
    const raw = JSON.parse(readFileSync(join(dir, name), 'utf8')) as Record<string, unknown>;
    // A note not committed yet belongs to the release being worked on.
    const of = (raw.version as number | undefined) ?? addedIn.get(name) ?? version;
    if (!Number.isInteger(of) || of < 1 || of > version) throw new Error(`${name}: no release ${of}`);
    return { version: of, date: dateOf(of), tr: text(name, 'tr', raw.tr), en: text(name, 'en', raw.en) };
  });
  notes.sort((a, b) => b.version - a.version);
  return { version, date: dateOf(version), notes: notes.slice(0, KEPT) };
}
