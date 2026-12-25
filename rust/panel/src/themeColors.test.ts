import { describe, expect, it } from 'vitest';
// @ts-expect-error the config is plain JavaScript
import config from '../tailwind.config.js';

describe('the theme’s colours', () => {
  it('all take an opacity: a plain var(--…) would drop bg-primary/10 from the build', () => {
    const plain: string[] = [];
    const walk = (value: unknown, path: string) => {
      if (typeof value === 'string') { if (value.startsWith('var(')) plain.push(path); }
      else if (value && typeof value === 'object') for (const [key, inner] of Object.entries(value)) walk(inner, `${path}.${key}`);
    };
    walk(config.theme.extend.colors, 'colors');
    expect(plain).toEqual([]);
    const primary = config.theme.extend.colors.primary.DEFAULT as (o: { opacityValue?: string }) => string;
    expect(primary({})).toBe('var(--primary)');
    expect(primary({ opacityValue: 'var(--tw-bg-opacity)' })).toBe('var(--primary)');
    expect(primary({ opacityValue: '0.1' })).toBe('color-mix(in srgb, var(--primary) calc(0.1 * 100%), transparent)');
  });
});
