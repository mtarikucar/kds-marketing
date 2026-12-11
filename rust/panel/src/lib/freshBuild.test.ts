import { describe, expect, it } from 'vitest';
import { entryOf } from './freshBuild';

describe('the build a page names', () => {
  it('reads the entry script of a built index.html', () => {
    expect(entryOf('<script type="module" crossorigin src="/assets/index-CwFaTlYo.js"></script><link rel="stylesheet" href="/assets/index-Dl2bc5FM.css">')).toBe('/assets/index-CwFaTlYo.js');
  });
  it('names none for a page without one', () => {
    expect(entryOf('<html><body>landing</body></html>')).toBeNull();
  });
});
