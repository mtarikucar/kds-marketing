/**
 * Where the tours are remembered: per person, in this browser (the server keeps no preference of
 * a member's). A key names the person, the tour and its version, so a rewritten tour shows again.
 * Storage can be missing or refuse (a private window, blocked site data): every read and write is
 * guarded, and what was seen in this tab is also kept in memory so a tour never repeats in it.
 */

const PREFIX = 'jeeta.tour';

/** How much of a tour was shown: its steps, or only its purpose (none of its elements were there). */
export type Seen = 'steps' | 'purpose';

const memory = new Map<string, string>();

function read(key: string): string | null {
  try {
    const value = window.localStorage.getItem(key);
    if (value !== null) return value;
  } catch {
    // Unavailable: what this tab remembers is all there is.
  }
  return memory.get(key) ?? null;
}

function write(key: string, value: string): void {
  memory.set(key, value);
  try {
    window.localStorage.setItem(key, value);
  } catch {
    // Not kept beyond this tab.
  }
}

const seenKey = (person: string, tour: string, version: string) => `${PREFIX}:${person}:${tour}:v${version}`;
const offKey = (person: string) => `${PREFIX}:${person}:off`;

export function seenOf(person: string, tour: string, version: string): Seen | null {
  const value = read(seenKey(person, tour, version));
  return value === 'steps' || value === 'purpose' ? value : null;
}

/** Records what was shown; never lowers `steps` to `purpose`. */
export function markSeen(person: string, tour: string, version: string, seen: Seen): void {
  if (seen === 'purpose' && seenOf(person, tour, version) === 'steps') return;
  write(seenKey(person, tour, version), seen);
}

/** "Bir daha gösterme": no tour starts by itself for this person any more. */
export function isOff(person: string): boolean {
  return read(offKey(person)) === '1';
}

export function turnOff(person: string): void {
  write(offKey(person), '1');
}

/** Tests only: forget what this tab remembers. */
export function forgetTours(): void {
  memory.clear();
}
