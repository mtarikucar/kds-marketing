import { Layers } from 'lucide-react';
import { describe, expect, it } from 'vitest';
import type { Item } from '@/pages/showcase/items';
import { suggestionKey, readDoc } from './canvas';
import { SUGGEST, placeFor, suggestAt } from './Suggest';

const item = (id: string, takes: string[], businesses?: number): Item => ({ id, name: id, seller: null, text: '', takes, gives: [], pricing: { kind: 'free' }, here: false, Icon: Layers, businesses });
const end = (id: string) => ({ n: { id } });
const kinds: Record<string, string[]> = { sales: ['order'], ideas: ['idea'], inbox: ['order'] };
const pick = (items: Item[], passed: string[] = [], ends = ['sales', 'ideas', 'inbox']) => suggestAt(ends.map(end), id => kinds[id] ?? [], items, passed).map(s => `${s.end.n.id}:${s.item.id}`);

describe('suggestAt', () => {
  it('suggests what most businesses use of what takes the end, and none where nothing does', () => {
    expect(pick([item('invoice', ['order'], 2), item('shipping', ['order', 'person'], 34)], [], ['sales', 'ideas'])).toEqual(['sales:shipping']);
  });
  it('says no module twice', () => {
    expect(pick([item('shipping', ['order'], 34)])).toEqual(['sales:shipping']);
    expect(pick([item('shipping', ['order'], 34), item('invoice', ['order'], 2)])).toEqual(['sales:shipping', 'inbox:invoice']);
  });
  it('leaves an end alone once its suggestion was closed, on every device', () => {
    const { closedSuggestions } = readDoc({ closedSuggestions: [suggestionKey('sales', 'shipping'), 3] });
    expect(pick([item('shipping', ['order'], 34), item('invoice', ['order'], 2)], closedSuggestions, ['sales'])).toEqual([]);
  });
});

describe('placeFor', () => {
  const plus = { x: 100, y: 100 };
  it('goes on from the plus, lower where that is taken, and nowhere where all is', () => {
    expect(placeFor(plus, false, [])).toEqual({ left: 135, top: 100 - SUGGEST.h / 2, right: 135 + SUGGEST.w, bottom: 100 + SUGGEST.h / 2 });
    expect(placeFor(plus, false, [{ left: 200, right: 300, top: 60, bottom: 90 }])?.top).toBe(110);
    expect(placeFor(plus, false, [{ left: 0, right: 500, top: 0, bottom: 500 }])).toBeNull();
  });
  it('stays on the screen of a phone, under the plus', () => {
    expect(placeFor(plus, true, [], { left: 60, right: 400 })).toMatchObject({ left: 60, top: 127 });
  });
});
