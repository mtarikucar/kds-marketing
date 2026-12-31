import { execFileSync } from 'node:child_process';
import { readFileSync, readdirSync } from 'node:fs';
import { join } from 'node:path';

/** What a release tells the customer. */
export interface ReleaseText { title: string; body: string }
/** `step` orders releases (steps on the release branch); `version` is what people read, `v3.2.1`. */
export interface ReleaseNote { step: number; version: string; date: string; title: string; body: string }
export interface Release { step: number; version: string; date: string; notes: ReleaseNote[] }

/** The newest notes the panel carries; older ones stay in the repository. */
const KEPT = 30;

function text(file: string, note: Partial<ReleaseText>): ReleaseText {
  const { title, body } = note;
  if (!title?.trim() || !body?.trim()) throw new Error(`${file}: a note needs a title and a body`);
  return { title, body };
}

/**
 * The release this checkout is, read from Git alone (README, "Version and news").
 *
 * - The history is counted in steps on the release branch (`--first-parent`): a merged pull
 *   request is one step however many commits it holds, and each step is one release.
 * - `release-base.json` names the step a major version starts at (`v3.0.0`), and the release notes
 *   that open the majors after it, each at the step that added the note (`v4.0.0`). Within one, a
 *   step that brings a release note raises the middle number, any other step the last one. Only what a step
 *   added counts, so a version once shipped never changes its name.
 * - A note in `release-notes/` belongs to the step that added its file; its author names no
 *   number. `"version"` in the file (a step) overrides that, for notes written after the fact.
 *
 * Null where the history is missing (no Git, or a shallow clone, whose count would be wrong). A
 * release build names the version it expects in `JEETA_RELEASE_VERSION` and fails on any other.
 */
export function readRelease(panelDir: string, expected = process.env.JEETA_RELEASE_VERSION): Release | null {
  const release = fromGit(panelDir);
  if (expected && release?.version !== expected) {
    throw new Error(`release ${expected} expected, Git says ${release?.version ?? 'nothing'}`);
  }
  return release && { ...release, notes: release.notes.slice(0, KEPT) };
}

/** Every note there is, newest first, for the public blog; none where the history is missing. */
export const allNotes = (panelDir: string): ReleaseNote[] => fromGit(panelDir)?.notes ?? [];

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
  const step = steps.length;
  const dateOf = (at: number) => steps[at - 1][1];
  const stepOf = new Map(steps.map(([sha], i) => [sha, i + 1]));

  // Oldest first, so a file keeps the step that first added it.
  const addedIn = new Map<string, number>();
  const withNotes = new Set<number>();
  let at = step;
  for (const line of git('log', '--first-parent', '--diff-merges=first-parent', '--no-renames', '--reverse', '--diff-filter=A', '--name-only', '--format=%H', '--', 'release-notes').split('\n')) {
    if (stepOf.has(line)) at = stepOf.get(line)!;
    else if (line) {
      withNotes.add(at);
      const name = line.slice(line.lastIndexOf('/') + 1);
      if (!addedIn.has(name)) addedIn.set(name, at);
    }
  }

  const base = JSON.parse(readFileSync(join(panelDir, 'release-base.json'), 'utf8')) as { major: number; step: number; then?: string[] };
  const starts = [base.step, ...(base.then ?? []).flatMap((note) => addedIn.get(`${note}.json`) ?? [])];
  const versionOf = (of: number) => {
    if (of < base.step) throw new Error(`release-base.json: step ${of} is before v${base.major}.0.0`);
    const begun = starts.filter((start) => start <= of);
    const from = Math.max(...begun);
    const minors = [...withNotes].filter((n) => n > from && n <= of);
    return `v${base.major + begun.length - 1}.${minors.length}.${of - Math.max(from, ...minors)}`;
  };

  const dir = join(panelDir, 'release-notes');
  const notes = readdirSync(dir).filter((name) => name.endsWith('.json')).map((name): ReleaseNote => {
    const raw = JSON.parse(readFileSync(join(dir, name), 'utf8')) as Partial<ReleaseText> & { version?: number };
    // A note not committed yet belongs to the release being worked on.
    const of = raw.version ?? addedIn.get(name) ?? step;
    if (!Number.isInteger(of) || of < 1 || of > step) throw new Error(`${name}: no step ${of}`);
    return { step: of, version: versionOf(of), date: dateOf(of), ...text(name, raw) };
  });
  notes.sort((a, b) => b.step - a.step);
  return { step, version: versionOf(step), date: dateOf(step), notes };
}
