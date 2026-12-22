import type { Release } from '../../release';

declare const __JEETA_RELEASE__: Release | null;

/** The release this panel was built as (`release.ts` at build time); null when Git had no history. */
export const RELEASE: Release | null = __JEETA_RELEASE__;

const TOLD_KEY = 'jeeta.release.told';
const OPENED_KEY = 'jeeta.release.opened';

function read(key: string): number | null {
  try { return Number(window.localStorage.getItem(key)) || null; } catch { return null; }
}
function write(key: string, step: number) {
  try { window.localStorage.setItem(key, String(step)); } catch { /* a convenience only */ }
}

/** The last release (its step) whose news were opened on this browser. */
export const openedStep = () => read(OPENED_KEY);
export const rememberOpened = (step: number) => write(OPENED_KEY, step);

/**
 * Whether to announce `release` now: its version moved since this browser last ran the panel and a
 * note came with it. Asked once per version; a browser new to Jeeta is told nothing.
 */
export function takeAnnouncement(release: Release): boolean {
  const told = read(TOLD_KEY);
  if (told === release.step) return false;
  write(TOLD_KEY, release.step);
  return told !== null && release.notes.some((note) => note.step > told);
}
