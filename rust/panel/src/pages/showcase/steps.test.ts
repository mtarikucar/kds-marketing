import { describe, expect, it } from 'vitest';
import { stepWords } from './shared';

describe('a step of a module', () => {
  it('is a short name first, and how it is done apart', () => {
    expect(stepWords('Define the audience: who it is for and what they need.')).toEqual({ name: 'Define the audience', how: 'Who it is for and what they need.' });
  });

  it('stays whole where it has no short name', () => {
    expect(stepWords('Set the purpose.')).toEqual({ name: 'Set the purpose', how: '' });
    const long = `${'a long sentence that never pauses '.repeat(3)}here. Then more.`;
    expect(stepWords(long).name).toContain('Then more');
  });
});
