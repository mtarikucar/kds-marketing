import { describe, expect, it } from 'vitest';
import { cleared, conditionsOf, narrowed, NEWEST_FIRST, readView, writeView } from './view';

const at = (search: string) => readView(new URLSearchParams(search));

describe('the pool’s view in the address', () => {
  it('is the same list after a reload', () => {
    const search = 'status=new%7Cqualified&bucket=-&city=%C4%B0zmir&q=kafe&recent=week&sort=score&order=desc&page=3';
    const view = at(search);
    expect(view.among.status).toEqual(['new', 'qualified']);
    expect(view.sort).toEqual({ by: 'score', descending: true });
    expect(view.page).toBe(3);
    expect(readView(writeView(view))).toEqual(view);
    expect(writeView(at('')).toString()).toBe('');
  });

  it('reads an address it does not know as the usual list', () => {
    expect(at('recent=toString&sort=password&page=-4')).toEqual(at(''));
    expect(at('').sort).toEqual(NEWEST_FIRST);
  });

  it('asks the server for every condition by its own name', () => {
    const now = new Date(2026, 11, 25, 21, 30);
    expect(conditionsOf(at('task=a%7Cb&segment=kafeler&purpose=-&sector=kafe&recent=week'), now)).toEqual({
      research_task_id: 'a|b',
      segment_key: 'kafeler',
      icp_key: '-',
      sector: 'kafe',
      created_from: new Date(2026, 11, 19).toISOString(),
    });
  });

  it('keeps the order when what narrows it is let go', () => {
    const view = at('q=kafe&sort=city&order=asc&page=2');
    expect(narrowed(view)).toBe(true);
    expect(narrowed(cleared(view))).toBe(false);
    expect(cleared(view)).toMatchObject({ sort: { by: 'city', descending: false }, page: 1 });
  });
});
