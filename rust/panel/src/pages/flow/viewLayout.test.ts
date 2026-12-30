import { describe, expect, it } from 'vitest';
import { viewPlan, type ViewLink } from './viewLayout';

const link = (from: string, to: string, feedback = false): ViewLink => ({ from, to, kinds: ['idea'], moved: 1, waiting: null, feedback });
const cols = (ids: string[], links: ViewLink[]) => Object.fromEntries(viewPlan(ids, links).boxes.map(b => [b.id, b.col]));

describe('one line of work, left to right', () => {
  it('puts a module after the last one that feeds it', () => {
    expect(cols(['c', 'a', 'b'], [link('a', 'b'), link('b', 'c'), link('a', 'c')])).toEqual({ a: 0, b: 1, c: 2 });
  });
  it('lays out work that goes round, and what comes back at the end', () => {
    expect(cols(['a', 'b'], [link('a', 'b'), link('b', 'a')])).toEqual({ a: 0, b: 1 });
    expect(cols(['r', 'a', 'b'], [link('r', 'a'), link('a', 'b'), link('b', 'r', true)])).toEqual({ a: 0, b: 1, r: 2 });
    expect(cols(['r', 'a'], [link('a', 'r', true)])).toEqual({ a: 0, r: 1 });
  });
  it('keeps modules nothing joins, and leaves out lines to others', () => {
    const p = viewPlan(['a', 'b'], [link('a', 'elsewhere')]);
    expect(p.boxes.map(b => b.id)).toEqual(['a', 'b']);
    expect(p.lines).toEqual([]);
  });
  it('draws a line nothing went along only at a module nothing else joins', () => {
    const quiet = (from: string, to: string) => ({ ...link(from, to), moved: 0 });
    const p = viewPlan(['a', 'b', 'c', 'd'], [link('a', 'b'), link('a', 'c'), quiet('b', 'c'), quiet('b', 'd')]);
    expect(p.lines.map(l => l.from + l.to)).toEqual(['ab', 'ac', 'bd']);
    expect(p.boxes.find(b => b.id === 'c')!.col).toBe(1);
  });
  it('runs a line that skips a column below the boxes', () => {
    const p = viewPlan(['a', 'b', 'c'], [link('a', 'b'), link('b', 'c'), link('a', 'c')]);
    const skip = p.lines.find(l => l.from === 'a' && l.to === 'c')!;
    expect(skip.label.y).toBeGreaterThan(Math.max(...p.boxes.map(b => b.y)) + 88);
    expect(p.height).toBeGreaterThan(skip.label.y);
  });
});
