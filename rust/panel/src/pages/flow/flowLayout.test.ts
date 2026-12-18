import { describe, expect, it } from 'vitest';
import { flowPlan } from './flowLayout';

describe('the flow layout', () => {
  it('stands modules in their steps, puts the knowledge base on the rail, runs feedback back and seats what serves them', () => {
    const plan = flowPlan(
      ['strategy', 'results', 'ideas', 'content', 'social', 'ads', 'inbox', 'outreach', 'prospects', 'design'],
      [
        ...['ideas', 'inbox', 'outreach', 'prospects', 'design'].map(to => ({ from: 'strategy', to })),
        { from: 'results', to: 'ideas' }, { from: 'ideas', to: 'content' }, { from: 'content', to: 'social' },
        { from: 'social', to: 'ads' }, { from: 'social', to: 'results', feedback: true }, { from: 'ads', to: 'results', feedback: true },
        { from: 'ads', to: 'inbox' }, { from: 'ads', to: 'outreach' }, { from: 'inbox', to: 'outreach' },
        { from: 'prospects', to: 'inbox' }, { from: 'prospects', to: 'outreach' }, { from: 'outreach', to: 'ads' },
      ],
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
  });
});
