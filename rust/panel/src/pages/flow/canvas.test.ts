import { describe, expect, it } from 'vitest';
import { cutAt, aligned, bendIndex, midOf, readDoc, routePoints } from './canvas';

describe('the map’s arrangement', () => {
  it('reads a stored document defensively', () => {
    const d = readDoc({ pos: { a: { x: 1, y: 2 }, b: 'x' }, hidden: ['c', 3], bends: { 'a>b': [{ x: 5, y: 5 }, null] }, route: 'nope' });
    expect(d.pos).toEqual({ a: { x: 1, y: 2 } });
    expect(d.hidden).toEqual(['c']);
    expect(d.bends).toEqual({ 'a>b': [{ x: 5, y: 5 }] });
    expect(d.route).toBe('square');
  });

  it('draws a square line with right angles only, its ends on the boxes’ rims', () => {
    const pts = routePoints({ x: 0, y: 0 }, { x: 200, y: 100 }, [], 'square', 10, 10);
    for (let i = 1; i < pts.length; i++) expect(pts[i].x === pts[i - 1].x || pts[i].y === pts[i - 1].y).toBe(true);
    expect(pts[0]).toEqual({ x: 10, y: 0 });
    expect(pts[pts.length - 1]).toEqual({ x: 190, y: 100 });
  });

  it('passes through the bends a person put, and a new bend goes on the nearest segment', () => {
    const pts = routePoints({ x: 0, y: 0 }, { x: 100, y: 0 }, [{ x: 50, y: 80 }], 'straight', 0, 0);
    expect(pts).toEqual([{ x: 0, y: 0 }, { x: 50, y: 80 }, { x: 100, y: 0 }]);
    expect(bendIndex({ x: 0, y: 0 }, { x: 100, y: 0 }, [{ x: 50, y: 80 }], { x: 80, y: 40 })).toBe(1);
    expect(midOf([{ x: 0, y: 0 }, { x: 100, y: 0 }])).toEqual({ x: 50, y: 0 });
  });

  it('aligns and spaces boxes evenly', () => {
    const at = (id: string) => ({ a: { x: 0, y: 0 }, b: { x: 30, y: 50 }, c: { x: 100, y: 20 } } as Record<string, { x: number; y: number }>)[id];
    expect(aligned(['a', 'b', 'c'], at, 'top')).toEqual({ a: { x: 0, y: 0 }, b: { x: 30, y: 0 }, c: { x: 100, y: 0 } });
    expect(aligned(['a', 'b', 'c'], at, 'hspace').b.x).toBe(50);
  });
});

describe('where a line meets its box', () => {
  const card = { x: 0, y: 0 };
  it('ends on the edge it comes through, from either end', () => {
    expect(cutAt([{ x: 200, y: 0 }, { x: 0, y: 0 }], card, 76, 32, 'end')).toEqual([{ x: 200, y: 0 }, { x: 76, y: 0 }]);
    expect(cutAt([{ x: 0, y: 0 }, { x: 0, y: 100 }], card, 76, 32, 'start')).toEqual([{ x: 0, y: 32 }, { x: 0, y: 100 }]);
  });
  it('drops the bends that lie under the box, and leaves a line that never enters it', () => {
    expect(cutAt([{ x: 200, y: 10 }, { x: 40, y: 10 }, { x: 40, y: 0 }, { x: 0, y: 0 }], card, 76, 32, 'end')).toEqual([{ x: 200, y: 10 }, { x: 76, y: 10 }]);
    const clear = [{ x: 300, y: 0 }, { x: 76, y: 0 }];
    expect(cutAt(clear, card, 76, 32, 'end')).toEqual(clear);
  });
});
