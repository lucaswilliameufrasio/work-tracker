// Readable sizes and durations for the administration readout. Exact values
// stay available to the caller; these strings are for reading at a glance.

const BYTE_UNITS = ['kilobyte', 'megabyte', 'gigabyte', 'terabyte'] as const;

function decimal(value: number, locale: string, unit?: string): string {
  return new Intl.NumberFormat(locale, {
    maximumFractionDigits: 1,
    ...(unit === undefined
      ? {}
      : { style: 'unit', unit, unitDisplay: 'short' }),
  }).format(value);
}

/** Bytes in decimal units (kB, MB, GB, TB) with one fraction digit. */
export function formatBytes(bytes: number, locale: string): string {
  if (bytes < 1000) {
    return `${decimal(bytes, locale)} B`;
  }
  let value = bytes;
  let index = -1;
  // Round first so 999 960 bytes reads "1 MB", not "1.000 kB".
  while (index < BYTE_UNITS.length - 1 && Math.round(value * 10) / 10 >= 1000) {
    value /= 1000;
    index += 1;
  }
  return decimal(value, locale, BYTE_UNITS[index]);
}

/** A duration: ms below one second, then s, min s, or h min. */
export function formatMilliseconds(
  milliseconds: number,
  locale: string,
): string {
  if (milliseconds < 1000) {
    return `${decimal(milliseconds, locale)} ms`;
  }
  const seconds = milliseconds / 1000;
  if (seconds < 60) {
    return `${decimal(seconds, locale)} s`;
  }
  const whole = Math.floor(seconds);
  if (whole < 3600) {
    return `${decimal(Math.floor(whole / 60), locale)} min ${decimal(whole % 60, locale)} s`;
  }
  return `${decimal(Math.floor(whole / 3600), locale)} h ${decimal(Math.floor(whole / 60) % 60, locale)} min`;
}
