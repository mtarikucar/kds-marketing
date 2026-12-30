import { afterEach, expect, it, vi } from 'vitest';
import { toast } from '@/components/ui';
import { putBack, say } from './said';

afterEach(() => vi.restoreAllMocks());

it('renews the same words instead of piling them up, and says nothing without words', () => {
  const success = vi.spyOn(toast, 'success');
  say('Saved');
  say(undefined);
  expect(success.mock.calls).toEqual([['Saved', { id: 'Saved' }]]);
});

it('puts an item back where it stood, whatever the list became', () => {
  const of = (...keys: string[]) => keys.map((key) => ({ key }));
  expect(putBack(of('b', 'c'), { key: 'a' }, 0)).toEqual(of('a', 'b', 'c'));
  expect(putBack(of('b'), { key: 'a' }, 5)).toEqual(of('b', 'a'));
});
