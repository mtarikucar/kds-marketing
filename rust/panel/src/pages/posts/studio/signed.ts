import type { MediaRef, StudioNodeOut } from '@/api/postsStudio';

// One preview address per material while it is good (design 2026-11-29 §5.6.4). Every read of a
// node signs its previews again, so each read brings new addresses for the same files; drawn as
// they come, a playing video would start over and every poster would load again at each read (every
// 30 s, every 5 s while the agent works). The panel keeps the address it first drew until shortly
// before it lapses, then takes the newest one.

/** An address is given up this long before it lapses (the node is read again by then). */
export const KEEP_MARGIN_MS = 5 * 60_000;

const kept = new Map<string, { url: string; until: number }>();

/**
 * `out` with each material's address as first drawn while that address is good; the read's
 * `preview_expires_at` becomes the earliest lapse of what it now holds, so the node is read again
 * before any address it shows runs out. A file that cannot be signed now (`url: null`) shows none.
 */
export function steadyMedia(out: StudioNodeOut, now = Date.now()): StudioNodeOut {
  const until = out.preview_expires_at ? Date.parse(out.preview_expires_at) : NaN;
  const media: Record<string, MediaRef> = {};
  let earliest = Number.isFinite(until) ? until : Infinity;
  for (const [id, ref] of Object.entries(out.media)) {
    if (!ref.url) {
      kept.delete(id);
      media[id] = ref;
      continue;
    }
    const was = kept.get(id);
    if (was && was.until - KEEP_MARGIN_MS > now) {
      media[id] = { ...ref, url: was.url };
      earliest = Math.min(earliest, was.until);
      continue;
    }
    if (Number.isFinite(until)) kept.set(id, { url: ref.url, until });
    media[id] = ref;
  }
  return {
    ...out,
    media,
    preview_expires_at: Number.isFinite(earliest) ? new Date(earliest).toISOString() : out.preview_expires_at,
  };
}

/** Forgets every kept address (tests start clean). */
export function forgetSigned() {
  kept.clear();
}
