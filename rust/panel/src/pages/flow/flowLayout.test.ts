import { describe, expect, it } from 'vitest';
import { HH, HW, flowPlan, flowRoutes, moduleGroups } from './flowLayout';

describe('the flow layout', () => {
  it('stands modules in their steps, puts the knowledge base on the rail, runs feedback back and seats what serves them', () => {
    const links = [
      ...['ideas', 'inbox', 'outreach', 'prospects', 'design'].map(to => ({ from: 'strategy', to })),
      { from: 'results', to: 'ideas' }, { from: 'ideas', to: 'content' }, { from: 'content', to: 'social' },
      { from: 'social', to: 'ads' }, { from: 'social', to: 'results', feedback: true }, { from: 'ads', to: 'results', feedback: true },
      { from: 'ads', to: 'inbox' }, { from: 'ads', to: 'outreach' }, { from: 'inbox', to: 'outreach' },
      { from: 'prospects', to: 'inbox' }, { from: 'prospects', to: 'outreach' },
    ];
    const plan = flowPlan(
      ['strategy', 'results', 'ideas', 'content', 'social', 'ads', 'inbox', 'outreach', 'prospects', 'design'],
      links,
      [{ id: 'src:ig', homes: ['social'] }, { id: 'src:mail', homes: ['outreach', 'inbox'] }, { id: 'wk:agent:claude', homes: [] }],
    );
    expect(plan.rails).toEqual(['strategy']);
    // Groups with nothing between them but a one-way hand-over stand apart, each as its own flow.
    expect(plan.islands.map(i => i.members)).toEqual([['results', 'ideas', 'content', 'social', 'ads'], ['inbox', 'outreach', 'prospects'], ['design']]);
    const steps = (ms: string[]) => ms.slice(1).forEach((m, i) => expect(plan.pos[m].x).toBeGreaterThan(plan.pos[ms[i]].x));
    steps(['results', 'ideas', 'content', 'social', 'ads']);
    steps(['prospects', 'inbox', 'outreach']);
    expect(plan.pos.prospects.x).toBe(0);
    expect(plan.pos.prospects.y).toBeGreaterThan(plan.islands[0].bottom);
    expect(plan.back.has('social>results')).toBe(true);
    expect(plan.back.has('ads>inbox')).toBe(false);
    expect(plan.pos.design.y).toBeGreaterThan(plan.islands[1].bottom);
    // An account stands under the first module along the steps it serves; an agent with no place is in the tray.
    expect(plan.home['src:mail']).toBe('inbox');
    expect(plan.pos['src:ig'].x).toBe(plan.pos.social.x);
    expect(plan.pos['src:ig'].y).toBeGreaterThan(plan.pos.social.y);
    expect(plan.tray).toEqual(['wk:agent:claude']);
    // No two lines run along the same stretch: they may cross, never lie on one another.
    const routes = flowRoutes(plan, links);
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

  it('runs from top to bottom on a phone: steps under one another, groups below each other, no line on another', () => {
    const links = [
      { from: 'ideas', to: 'content' }, { from: 'content', to: 'social' }, { from: 'social', to: 'ads' }, { from: 'social', to: 'ideas', feedback: true },
      { from: 'prospects', to: 'inbox' }, { from: 'inbox', to: 'sales' }, { from: 'prospects', to: 'sales' }, { from: 'ads', to: 'inbox' },
    ];
    const plan = flowPlan(['ideas', 'content', 'social', 'ads', 'prospects', 'inbox', 'sales'], links, [], true);
    const down = (ms: string[]) => ms.slice(1).forEach((m, i) => expect(plan.pos[m].y).toBeGreaterThan(plan.pos[ms[i]].y));
    down(['ideas', 'content', 'social', 'ads']);
    down(['prospects', 'inbox', 'sales']);
    const boxes = Object.values(plan.pos);
    boxes.forEach((a, i) => boxes.slice(i + 1).forEach(b => expect(Math.abs(a.x - b.x) >= HW * 2 || Math.abs(a.y - b.y) >= HH * 2).toBe(true)));
    const [first, second] = plan.islands;
    expect(second.top).toBeGreaterThanOrEqual(first.bottom);
    const routes = flowRoutes(plan, links);
    expect(routes.size).toBe(links.length);
    const segs = [...routes].flatMap(([key, pts]) => pts.slice(1).map((q, i) => ({ key, p: pts[i], q })));
    for (const [along, across] of [['x', 'y'], ['y', 'x']] as const) {
      const runs = segs.filter(s => Math.abs(s.p[across] - s.q[across]) < 0.5 && Math.abs(s.p[along] - s.q[along]) > 0.5);
      for (const a of runs) for (const b of runs) {
        if (a.key >= b.key || Math.abs(a.p[across] - b.p[across]) >= 0.5) continue;
        const shared = Math.min(Math.max(a.p[along], a.q[along]), Math.max(b.p[along], b.q[along])) - Math.max(Math.min(a.p[along], a.q[along]), Math.min(b.p[along], b.q[along]));
        expect(shared, `${a.key} on ${b.key}`).toBeLessThan(1);
      }
    }
  });

  it('keeps a group whole when records go both ways between its halves, and runs the loop back', () => {
    const links = [
      { from: 'a', to: 'b' }, { from: 'b', to: 'c' }, { from: 'c', to: 'd' },
      { from: 'd', to: 'e' }, { from: 'e', to: 'f' }, { from: 'f', to: 'c' },
    ];
    const plan = flowPlan(['a', 'b', 'c', 'd', 'e', 'f'], links, []);
    expect(plan.islands).toHaveLength(1);
    expect(plan.back.has('f>c')).toBe(true);
  });
});

describe('moduleGroups', () => {
  it('puts modules that hand records to each other together in step order, the rest apart', () => {
    const links = [
      { from: 'kb', to: 'a' }, { from: 'kb', to: 'b' }, { from: 'kb', to: 'c' }, { from: 'kb', to: 'x' },
      { from: 'b', to: 'c' }, { from: 'a', to: 'b' },
    ];
    const groups = moduleGroups(['kb', 'c', 'b', 'a', 'x', 'lone'], links);
    expect(groups[0]).toEqual({ island: 0, members: ['a', 'b', 'c'] });
    expect(groups).toHaveLength(2);
    const rest = groups.at(-1)!;
    expect(rest.island).toBeNull();
    expect(rest.members).toEqual(expect.arrayContaining(['kb', 'x', 'lone']));
  });
});
