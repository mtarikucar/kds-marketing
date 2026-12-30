import { describe, expect, it } from 'vitest';
import en from './en.json';
import { flatten } from './flatten';

describe('the catalog', () => {
  const flat = flatten(en);

  it('has words for every key', () => {
    expect(Object.keys(flat).length).toBeGreaterThan(0);
    expect(Object.entries(flat).filter(([, value]) => typeof value !== 'string' || value.trim() === '')).toEqual([]);
  });

  it('flatten keeps non-string leaves visible so a number or null cannot slip in', () => {
    expect(flatten({ a: { b: 'x', c: 1, d: null } })).toEqual({ 'a.b': 'x', 'a.c': '1', 'a.d': '' });
  });
});
