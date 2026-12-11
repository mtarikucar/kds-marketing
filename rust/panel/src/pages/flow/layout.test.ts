import { describe, expect, it } from 'vitest';
import { layout } from './layout';

describe('layout', () => {
  it('puts a producer left of what it feeds', () => {
    const l = layout(['social', 'content', 'materials'], [
      { from: 'materials', to: 'content' },
      { from: 'content', to: 'social' },
    ]);
    expect(l.at.materials.col).toBe(0);
    expect(l.at.content.col).toBe(1);
    expect(l.at.social.col).toBe(2);
    expect(l.cols).toBe(3);
    expect(l.back.size).toBe(0);
  });

  it('breaks a loop at one edge and still places everything', () => {
    const l = layout(['ads', 'social', 'inbox'], [
      { from: 'social', to: 'ads' },
      { from: 'ads', to: 'inbox' },
      { from: 'inbox', to: 'social' },
    ]);
    expect(l.back.size).toBe(1);
    expect(Object.keys(l.at).sort()).toEqual(['ads', 'inbox', 'social']);
    expect(new Set(Object.values(l.at).map(p => p.col)).size).toBe(3);
  });

  it('places modules with no edges in the first column', () => {
    const l = layout(['a', 'b'], []);
    expect(l.at.a).toEqual({ col: 0, row: 0 });
    expect(l.at.b).toEqual({ col: 0, row: 1 });
    expect(l.rows).toBe(2);
  });
});
