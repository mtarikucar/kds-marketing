import { describe, expect, it } from 'vitest';
import { graphLayout } from './layout';

describe('the map layout', () => {
  const ids = ['strategy', 'inbox', 'prospects', 'outreach', 'content', 'social', 'ads'];
  const edges = [
    { from: 'strategy', to: 'inbox' }, { from: 'strategy', to: 'prospects' }, { from: 'strategy', to: 'outreach' },
    { from: 'strategy', to: 'content' }, { from: 'prospects', to: 'outreach' }, { from: 'content', to: 'social' }, { from: 'social', to: 'ads' },
  ];

  it('holds the knowledge base in the middle and every other box around it, apart', () => {
    const at = graphLayout(ids, edges, 'strategy');
    expect(at.strategy).toEqual({ x: 0, y: 0 });
    for (const id of ids.filter(i => i !== 'strategy')) expect(Math.hypot(at[id].x, at[id].y)).toBeGreaterThan(100);
    for (const a of ids) for (const b of ids) if (a < b) expect(Math.hypot(at[a].x - at[b].x, at[a].y - at[b].y)).toBeGreaterThan(80);
    // What hangs off the chain sits further out than what the centre feeds.
    expect(Math.hypot(at.ads.x, at.ads.y)).toBeGreaterThan(Math.hypot(at.content.x, at.content.y));
  });

  it('is the same every time and places a box nothing links to as well', () => {
    const a = graphLayout([...ids, 'alone'], edges, 'strategy');
    const b = graphLayout([...ids, 'alone'], edges, 'strategy');
    expect(a).toEqual(b);
    expect(a.alone).toBeDefined();
  });
});
