import { expect, it } from 'vitest';
import { phoneLabel } from './phone';

it('writes a Turkish number as people do, and leaves any other alone', () => {
  for (const n of ['908500000001', '+908500000001', '08500000001', '8500000001', '0850 000 00 01']) expect(phoneLabel(n)).toBe('0850 000 00 01');
  expect(phoneLabel('+4915112345678')).toBe('+4915112345678');
  expect(phoneLabel('101')).toBe('101');
});
