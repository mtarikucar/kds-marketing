import { describe, expect, it } from 'vitest';
import { addGroup, dissolve, leaves, visibleId, type MapGroup } from './groups';

const g = (id: string, members: string[], collapsed = false): MapGroup => ({ id, name: id, color: '#000', members, collapsed });

describe('groups inside groups', () => {
  it('puts a new group inside the group its members came from, and reaches every box through it', () => {
    const outer = g('o', ['a', 'b', 'c']);
    const out = addGroup([outer], g('i', ['a', 'b']));
    expect(out.find(x => x.id === 'o')?.members).toEqual(['c', 'grp:i']);
    expect(leaves(out, out.find(x => x.id === 'o')!)).toEqual(['c', 'a', 'b']);
  });

  it('takes a whole group into a new one', () => {
    const out = addGroup([g('i', ['a', 'b'])], g('o', ['grp:i', 'c']));
    expect(leaves(out, out.find(x => x.id === 'o')!).sort()).toEqual(['a', 'b', 'c']);
  });

  it('draws every box at the outermost folded group, and an open inner group stays hidden inside it', () => {
    const groups = [g('o', ['grp:i', 'c'], true), g('i', ['a', 'b'], false)];
    const vis = visibleId(groups, new Set(['a', 'b', 'c']));
    expect(['a', 'b', 'c', 'grp:i'].map(vis)).toEqual(['grp:o', 'grp:o', 'grp:o', 'grp:o']);
    const inner = visibleId([g('o', ['grp:i', 'c']), g('i', ['a', 'b'], true)], new Set(['a', 'b', 'c']));
    expect(['a', 'c', 'grp:i'].map(inner)).toEqual(['grp:i', 'c', 'grp:i']);
  });

  it('gives what a dissolved group held back to the group around it, and drops groups left empty', () => {
    const out = dissolve([g('o', ['grp:i', 'c']), g('i', ['a', 'b'])], new Set(['grp:i']));
    expect(out).toEqual([g('o', ['a', 'b', 'c'])]);
    expect(dissolve([g('o', ['grp:i']), g('i', ['a'])], new Set(['grp:o', 'grp:i']))).toEqual([]);
  });
});
