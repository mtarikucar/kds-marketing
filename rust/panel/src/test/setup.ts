import '@testing-library/jest-dom/vitest';
import { afterEach, beforeEach, vi } from 'vitest';
import { cleanup, configure } from '@testing-library/react';
import '@/i18n/config';
import { forgetSigned } from '@/pages/posts/studio/signed';
import { tourEnv } from '@/tour/TourProvider';
import { forgetTours } from '@/tour/store';

// Each page is a file of its own (`lazyPage`): the first test to open one waits for it to load.
configure({ asyncUtilTimeout: 5_000 });
vi.setConfig({ testTimeout: 20_000 });

const tourDefaults = { ...tourEnv };

beforeEach(async () => {
  // A module's tour starts by itself only in the tour's own tests: elsewhere its card would
  // cover the page under test.
  Object.assign(tourEnv, tourDefaults, { autoStart: false });
  forgetTours();
  try {
    window.localStorage.clear();
    window.sessionStorage.clear();
  } catch {
    // Storage may be unavailable; the panel works without it.
  }
});

afterEach(() => {
  cleanup();
  // The preview addresses kept by material: each test starts with none.
  forgetSigned();
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

// jsdom lacks matchMedia and the ResizeObserver / pointer-capture bits Radix needs.
if (!window.matchMedia) {
  window.matchMedia = (query: string) =>
    ({
      matches: false,
      media: query,
      onchange: null,
      addEventListener: () => {},
      removeEventListener: () => {},
      addListener: () => {},
      removeListener: () => {},
      dispatchEvent: () => false,
    }) as unknown as MediaQueryList;
}
class NoopResizeObserver {
  observe() {}
  unobserve() {}
  disconnect() {}
}
(globalThis as unknown as { ResizeObserver: typeof NoopResizeObserver }).ResizeObserver =
  NoopResizeObserver;
const proto = Element.prototype as unknown as Record<string, unknown>;
if (!proto.hasPointerCapture) {
  proto.hasPointerCapture = () => false;
  proto.setPointerCapture = () => {};
  proto.releasePointerCapture = () => {};
}
if (!proto.scrollIntoView) {
  proto.scrollIntoView = () => {};
}
// jsdom plays no media: the studio's preview starts, pauses and seeks its videos (tests spy on these).
const media = HTMLMediaElement.prototype as unknown as Record<string, unknown>;
media.play = function play() { return Promise.resolve(); };
media.pause = function pause() {};
media.load = function load() {};
Object.defineProperty(HTMLMediaElement.prototype, 'currentTime', {
  configurable: true,
  get(this: { _currentTime?: number }) { return this._currentTime ?? 0; },
  set(this: { _currentTime?: number }, value: number) { this._currentTime = value; },
});
// React Flow reads the viewport's zoom through DOMMatrixReadOnly (design 2026-11-29 §11.3); jsdom
// has none. The studio's nodes come with fixed sizes, so nothing else needs measuring.
if (!(globalThis as { DOMMatrixReadOnly?: unknown }).DOMMatrixReadOnly) {
  class TestDOMMatrixReadOnly {
    m22: number;
    constructor(transform?: string) {
      const scale = transform?.match(/scale\(([0-9.]+)\)/)?.[1];
      this.m22 = scale !== undefined ? Number(scale) : 1;
    }
  }
  (globalThis as unknown as { DOMMatrixReadOnly: typeof TestDOMMatrixReadOnly }).DOMMatrixReadOnly = TestDOMMatrixReadOnly;
}

// The data router builds a `Request` with jsdom's AbortSignal on every navigation, which Node's
// own `Request` refuses ("Expected signal to be an instance of AbortSignal"). Browsers have one
// AbortSignal, so only tests need this: navigations here are never aborted.
const NodeRequest = globalThis.Request;
class TestRequest extends NodeRequest {
  constructor(input: RequestInfo | URL, init?: RequestInit) {
    const { signal: _signal, ...rest } = init ?? {};
    super(input, rest);
  }
}
globalThis.Request = TestRequest as typeof Request;
