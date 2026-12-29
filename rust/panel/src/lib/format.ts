/** A date and time as people read it, e.g. `22 Oct 2026, 12:00`. */
export function formatDateTime(iso: string | null | undefined): string {
  if (!iso) return '';
  const date = new Date(iso);
  if (Number.isNaN(date.getTime())) return iso;
  return new Intl.DateTimeFormat('en-GB', { dateStyle: 'medium', timeStyle: 'short' }).format(date);
}

/** A date as people read it, e.g. `22 Oct 2026`; a bare day (`2026-10-22`) is that day everywhere. */
export function formatDate(day: string): string {
  const date = new Date(`${day}T00:00:00Z`);
  if (Number.isNaN(date.getTime())) return day;
  return new Intl.DateTimeFormat('en-GB', { dateStyle: 'medium', timeZone: 'UTC' }).format(date);
}

/** A whole number as people read it, e.g. `1,234`. */
export function formatNumber(value: number): string {
  return new Intl.NumberFormat('en-GB').format(value);
}

/**
 * How long ago `iso` was, relative to `now`, in words (e.g. `3 hours ago`); the
 * largest unit that fits, from seconds to days.
 */
export function formatRelative(iso: string | null | undefined, now: Date = new Date()): string {
  if (!iso) return '';
  const date = new Date(iso);
  if (Number.isNaN(date.getTime())) return iso;
  const seconds = Math.round((date.getTime() - now.getTime()) / 1000);
  const rtf = new Intl.RelativeTimeFormat('en-GB', { numeric: 'auto' });
  const abs = Math.abs(seconds);
  if (abs < 60) return rtf.format(seconds, 'second');
  if (abs < 3600) return rtf.format(Math.round(seconds / 60), 'minute');
  if (abs < 86_400) return rtf.format(Math.round(seconds / 3600), 'hour');
  return rtf.format(Math.round(seconds / 86_400), 'day');
}

/**
 * A compact timestamp for lists: the time today (`16:48`), day and time within the year
 * (`10 Nov, 16:48`), else the date (`10 Nov 2025`).
 */
export function formatWhen(iso: string | null | undefined, now: Date = new Date()): string {
  if (!iso) return '';
  const date = new Date(iso);
  if (Number.isNaN(date.getTime())) return iso;
  const time: Intl.DateTimeFormatOptions = { hour: '2-digit', minute: '2-digit' };
  if (date.toDateString() === now.toDateString()) return new Intl.DateTimeFormat('en-GB', time).format(date);
  if (date.getFullYear() === now.getFullYear()) return new Intl.DateTimeFormat('en-GB', { day: 'numeric', month: 'short', ...time }).format(date);
  return new Intl.DateTimeFormat('en-GB', { day: 'numeric', month: 'short', year: 'numeric' }).format(date);
}

/** The number of minor-unit digits of an ISO 4217 currency (2 for TRY, 0 for JPY). */
export function minorDigits(currency: string): number {
  try {
    return new Intl.NumberFormat('en', { style: 'currency', currency }).resolvedOptions()
      .maximumFractionDigits ?? 2;
  } catch {
    return 2;
  }
}

/** An amount in minor units of `currency`, as money (e.g. `TRY 1,250.00`). */
export function formatMoney(minor: number, currency: string): string {
  const digits = minorDigits(currency);
  try {
    return new Intl.NumberFormat('en-GB', { style: 'currency', currency }).format(minor / 10 ** digits);
  } catch {
    return `${formatNumber(minor)} ${currency}`;
  }
}

/**
 * A decimal amount typed by a person (`12,50` or `12.50`) in minor units with `digits` decimals,
 * or `null` when it is not a number with at most that many decimals. Thousands grouping is
 * understood in strict groups of three (`14,900.50`), so `12,50` stays a decimal.
 */
export function parseMinor(text: string, digits: number): number | null {
  let typed = text.trim().replace(/\s/g, '');
  if (/^-?\d{1,3}(,\d{3})+(\.\d+)?$/.test(typed)) typed = typed.replace(/,/g, '');
  const normalised = typed.replace(',', '.');
  if (!/^-?\d+(\.\d+)?$/.test(normalised)) return null;
  const [whole, fraction = ''] = normalised.replace('-', '').split('.');
  if (fraction.length > digits) return null;
  const minor = Number(whole) * 10 ** digits + Number(fraction.padEnd(digits, '0') || '0');
  if (!Number.isSafeInteger(minor)) return null;
  return normalised.startsWith('-') ? -minor : minor;
}

/**
 * An amount in minor units as a person would type it in major units: `1050` with 2 digits is
 * `10.5`, `1000` with 0 digits (JPY) stays `1000`. Trailing decimal zeros are dropped, never the
 * zeros of the whole part.
 */
export function minorToInput(minor: number, digits: number): string {
  const text = (minor / 10 ** digits).toFixed(digits);
  return digits > 0 ? text.replace(/\.?0+$/, '') : text;
}

/** ISO weekday `day` (1 = Monday … 7 = Sunday) as a short name. */
export function weekdayName(day: number): string {
  // 2024-01-01 was a Monday.
  const date = new Date(Date.UTC(2024, 0, day));
  return new Intl.DateTimeFormat('en-GB', {
    weekday: 'short',
    timeZone: 'UTC',
  }).format(date);
}

/** An hour of the day as `09:00`; 24 is the end of the day. */
export function formatHour(hour: number): string {
  return `${String(hour).padStart(2, '0')}:00`;
}

/** A size the way people read one: `2.4 MB`. */
export function formatBytes(bytes: number): string {
  const units = ['byte', 'kilobyte', 'megabyte', 'gigabyte', 'terabyte'] as const;
  let value = bytes; let unit = 0;
  while (value >= 1024 && unit < units.length - 1) { value /= 1024; unit += 1; }
  return new Intl.NumberFormat('en-GB', { style: 'unit', unit: units[unit], unitDisplay: 'short', maximumFractionDigits: 1 }).format(value);
}
