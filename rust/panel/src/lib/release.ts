import type { Release } from '../../release';

declare const __JEETA_RELEASE__: Release | null;

/** The release this panel was built as (`release.ts` at build time); null when Git had no history. */
export const RELEASE: Release | null = __JEETA_RELEASE__;

const TOLD_KEY = 'jeeta.release.told';
const OPENED_KEY = 'jeeta.release.opened';

function read(key: string): number | null {
  try { return Number(window.localStorage.getItem(key)) || null; } catch { return null; }
}
function write(key: string, version: number) {
  try { window.localStorage.setItem(key, String(version)); } catch { /* a convenience only */ }
}

/** The last version whose news were opened on this browser. */
export const openedVersion = () => read(OPENED_KEY);
export const rememberOpened = (version: number) => write(OPENED_KEY, version);

/**
 * Whether to announce `release` now: its number moved since this browser last ran the panel and a
 * note came with it. Asked once per version; a browser new to Jeeta is told nothing.
 */
export function takeAnnouncement(release: Release): boolean {
  const told = read(TOLD_KEY);
  if (told === release.version) return false;
  write(TOLD_KEY, release.version);
  return told !== null && release.notes.some((note) => note.version > told);
}
