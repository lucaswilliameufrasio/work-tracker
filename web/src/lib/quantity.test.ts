import { describe, expect, it } from 'vitest';
import { formatBytes, formatMilliseconds } from './quantity';

describe('formatBytes', () => {
  it('keeps small sizes in bytes', () => {
    expect(formatBytes(0, 'pt-BR')).toBe('0 B');
    expect(formatBytes(999, 'en')).toBe('999 B');
  });

  it('uses decimal units with one fraction digit in the locale', () => {
    expect(formatBytes(4_152, 'pt-BR')).toBe('4,2 kB');
    expect(formatBytes(47_681_536, 'pt-BR')).toBe('47,7 MB');
    expect(formatBytes(13_413_715_968, 'en')).toBe('13.4 GB');
    expect(formatBytes(2_500_000_000_000, 'en')).toBe('2.5 TB');
  });

  it('moves to the next unit instead of showing 1000', () => {
    expect(formatBytes(999_960, 'en')).toBe('1 MB');
  });
});

describe('formatMilliseconds', () => {
  it('keeps short durations in milliseconds', () => {
    expect(formatMilliseconds(464, 'pt-BR')).toBe('464 ms');
  });

  it('uses seconds below a minute', () => {
    expect(formatMilliseconds(12_340, 'pt-BR')).toBe('12,3 s');
  });

  it('uses minutes and seconds from one minute up', () => {
    expect(formatMilliseconds(185_400, 'en')).toBe('3 min 5 s');
  });

  it('uses hours and minutes from one hour up', () => {
    expect(formatMilliseconds(7_380_000, 'en')).toBe('2 h 3 min');
  });
});
