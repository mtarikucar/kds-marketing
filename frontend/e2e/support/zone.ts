/**
 * Dates as the PAGE sees them.
 *
 * The browser is pinned to a time zone (`timezoneId` in playwright.config.ts) while the runner's
 * clock runs in its own (CI: UTC, no TZ set). A date built from the runner's local fields
 * (`getFullYear()`, `getMonth()`, …) is then another day, near a month's end another MONTH, than
 * the one the page shows: in the last three hours (UTC) of every month the runner is still in the
 * old month while a page in Europe/Istanbul is already in the new one.
 *
 * Specs take the zone from Playwright's own `timezoneId` fixture, the value the config pins, so
 * the spec and the page cannot drift apart.
 */

/** The year and month (1–12) it is at `now` in `timeZone`. */
export function monthIn(timeZone: string, now: Date = new Date()): { year: number; month: number } {
  const parts = new Intl.DateTimeFormat('en-US', { timeZone, year: 'numeric', month: 'numeric' }).formatToParts(now);
  const part = (type: 'year' | 'month') => Number(parts.find((p) => p.type === type)?.value);
  return { year: part('year'), month: part('month') };
}

/**
 * The 15th of the month it is at `now` in `timeZone`, at 12:00 UTC. That instant is the 15th in
 * every zone within eleven hours of UTC, so no zone's rounding can move it to another day or
 * month: mid-month, as far from both ends as a date gets.
 */
export function midMonthIn(timeZone: string, now: Date = new Date()): Date {
  const { year, month } = monthIn(timeZone, now);
  return new Date(Date.UTC(year, month - 1, 15, 12, 0, 0));
}
