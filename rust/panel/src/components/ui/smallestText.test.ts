import { readdirSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { expect, it } from 'vitest';

const SRC = join(__dirname, '../..');
const files = readdirSync(SRC, { recursive: true, encoding: 'utf8' }).filter((f) => f.endsWith('.tsx') && !f.endsWith('.test.tsx'));

it('nothing in the panel is written smaller than 12px (`text-xs`)', () => {
  const small = files.flatMap((file) =>
    [...readFileSync(join(SRC, file), 'utf8').matchAll(/text-\[([\d.]+)(px|rem)\]/g)]
      .filter(([, size, unit]) => Number(size) * (unit === 'rem' ? 16 : 1) < 12)
      .map(([found]) => `${file}: ${found}`));
  expect(files.length).toBeGreaterThan(100);
  expect(small).toEqual([]);
});
