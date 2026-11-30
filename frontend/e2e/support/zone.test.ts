/**
 * Unit test for the E2E date helpers (runs under VITEST, as workspaceName.test.ts does).
 *
 * What it guards: a date a spec asserts against what the page shows must be in the page's month.
 * The page runs in the zone the config pins (Europe/Istanbul, UTC+3); CI's runner runs in UTC.
 * The Takvim spec once built its task's due date from the runner's month, and in the last three
 * hours (UTC) of a month the page was already in the next one: the chip was "not found".
 */
import { describe, it, expect } from 'vitest';
import { midMonthIn, monthIn } from './zone';

const ISTANBUL = 'Europe/Istanbul';

/** The old computation, as a runner whose clock is UTC (CI) made it. */
function runnerMidMonthUtc(now: Date): Date {
  return new Date(Date.UTC(now.getUTCFullYear(), now.getUTCMonth(), 15, 12, 0, 0));
}

describe('dates as the page sees them', () => {
  it('is already December in Istanbul at 21:21 UTC on November 30th, where the runner is still in November', () => {
    const now = new Date('2026-11-30T21:21:00Z');
    expect(monthIn(ISTANBUL, now)).toEqual({ year: 2026, month: 12 });
    expect(midMonthIn(ISTANBUL, now).toISOString()).toBe('2026-12-15T12:00:00.000Z');
    // The failure on 2026-11-30 at 21:07Z and 21:21Z: the runner's 15th was November's.
    expect(runnerMidMonthUtc(now).toISOString()).toBe('2026-11-15T12:00:00.000Z');
  });

  it('agrees with the old computation once both are in the same month (December 1st, 00:10 UTC)', () => {
    const now = new Date('2026-12-01T00:10:00Z');
    expect(midMonthIn(ISTANBUL, now).toISOString()).toBe(runnerMidMonthUtc(now).toISOString());
    expect(midMonthIn(ISTANBUL, now).toISOString()).toBe('2026-12-15T12:00:00.000Z');
  });

  it('turns the year with the page: New Year’s Eve 21:30 UTC is already January in Istanbul', () => {
    const now = new Date('2026-12-31T21:30:00Z');
    expect(monthIn(ISTANBUL, now)).toEqual({ year: 2027, month: 1 });
    expect(midMonthIn(ISTANBUL, now).toISOString()).toBe('2027-01-15T12:00:00.000Z');
  });

  it('keeps the 15th the 15th in zones within eleven hours on both sides of UTC', () => {
    const due = midMonthIn(ISTANBUL, new Date('2026-06-10T08:00:00Z'));
    // Honolulu −10, Sydney +10 (no daylight time in June): the widest the claim covers.
    for (const timeZone of ['Pacific/Honolulu', 'America/New_York', 'UTC', ISTANBUL, 'Asia/Tokyo', 'Australia/Sydney']) {
      const day = new Intl.DateTimeFormat('en-US', { timeZone, day: 'numeric' }).format(due);
      expect(day, timeZone).toBe('15');
    }
  });
});
