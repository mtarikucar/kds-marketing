import { describe, expect, it } from 'vitest';
import { flowPlan, flowRoutes } from './flowLayout';

describe('the flow layout', () => {
  it('stands modules in their steps, puts the knowledge base on the rail, runs feedback back and seats what serves them', () => {
    const links = [
      ...['ideas', 'inbox', 'outreach', 'prospects', 'design'].map(to => ({ from: 'strategy', to })),
      { from: 'results', to: 'ideas' }, { from: 'ideas', to: 'content' }, { from: 'content', to: 'social' },
      { from: 'social', to: 'ads' }, { from: 'social', to: 'results', feedback: true }, { from: 'ads', to: 'results', feedback: true },
      { from: 'ads', to: 'inbox' }, { from: 'ads', to: 'outreach' }, { from: 'inbox', to: 'outreach' },
      { from: 'prospects', to: 'inbox' }, { from: 'prospects', to: 'outreach' }, { from: 'outreach', to: 'ads' },
    ];
    const plan = flowPlan(
      ['strategy', 'results', 'ideas', 'content', 'social', 'ads', 'inbox', 'outreach', 'prospects', 'design'],
      links,
      [{ id: 'src:ig', homes: ['social'] }, { id: 'src:mail', homes: ['outreach', 'inbox'] }, { id: 'wk:agent:claude', homes: [] }],
    );
    expect(plan.rails).toEqual(['strategy']);
    const order = ['results', 'ideas', 'content', 'social', 'ads', 'inbox', 'outreach'];
    order.slice(1).forEach((m, i) => expect(plan.pos[m].x).toBeGreaterThan(plan.pos[order[i]].x));
    // What feeds back, and what closes a loop, runs back; the rest goes forward.
    expect(plan.back.has('social>results')).toBe(true);
    expect(plan.back.has('outreach>ads')).toBe(true);
    expect(plan.back.has('ads>inbox')).toBe(false);
    // A start that only feeds later steps stands just before them.
    expect(plan.col.prospects).toBe(plan.col.inbox - 1);
    // A module only the rail feeds stands apart, under the lane what runs back goes along.
    expect(plan.pos.design.y).toBeGreaterThan(plan.backY);
    // An account stands under the first module along the steps it serves; an agent with no place is in the tray.
    expect(plan.home['src:mail']).toBe('inbox');
    expect(plan.pos['src:ig'].x).toBe(plan.pos.social.x);
    expect(plan.pos['src:ig'].y).toBeGreaterThan(plan.pos.social.y);
    expect(plan.tray).toEqual(['wk:agent:claude']);
    // No two lines run along the same stretch: they may cross, never lie on one another.
    const routes = flowRoutes(plan, links, 32);
    type Seg = { key: string; fixed: number; lo: number; hi: number };
    const along = (vertical: boolean) => [...routes].flatMap(([key, pts]) => pts.slice(1).map((q, i) => ({ p: pts[i], q }))
      .filter(({ p, q }) => (vertical ? Math.abs(p.x - q.x) < 0.5 && Math.abs(p.y - q.y) > 0.5 : Math.abs(p.y - q.y) < 0.5 && Math.abs(p.x - q.x) > 0.5))
      .map(({ p, q }): Seg => (vertical ? { key, fixed: p.x, lo: Math.min(p.y, q.y), hi: Math.max(p.y, q.y) } : { key, fixed: p.y, lo: Math.min(p.x, q.x), hi: Math.max(p.x, q.x) })));
    for (const segs of [along(true), along(false)]) {
      for (const a of segs) for (const b of segs) {
        if (a.key >= b.key || Math.abs(a.fixed - b.fixed) > 0.5) continue;
        expect(Math.min(a.hi, b.hi) - Math.max(a.lo, b.lo), `${a.key} / ${b.key}`).toBeLessThanOrEqual(0.5);
      }
    }
  });
});
