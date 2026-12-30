import { afterEach, expect, it, vi } from 'vitest';
import { toast } from '@/components/ui';
import { say } from './said';

afterEach(() => vi.restoreAllMocks());

it('words what was done from what was sent, and renews the same words instead of piling them up', () => {
  const success = vi.spyOn(toast, 'success');
  say<{ stage: string }>((v) => `Moved to ${v.stage}`, { stage: 'Print' });
  say('Saved', undefined);
  expect(success.mock.calls).toEqual([['Moved to Print', { id: 'Moved to Print' }], ['Saved', { id: 'Saved' }]]);
});

it('says nothing where a write has no words', () => {
  const success = vi.spyOn(toast, 'success');
  say(undefined, 1);
  expect(success).not.toHaveBeenCalled();
});
