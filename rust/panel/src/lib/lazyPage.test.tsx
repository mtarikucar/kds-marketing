import { Suspense } from 'react';
import { describe, expect, it, vi } from 'vitest';
import { render, screen, waitFor } from '@testing-library/react';
import { matchRoutes, type RouteObject } from 'react-router-dom';
import en from '@/i18n/en.json';
import { fetchPagesOf, lazyPage } from './lazyPage';

const Hello = () => <p>Hello</p>;
const gone = () => Promise.reject<{ Hello: typeof Hello }>(new Error('Failed to fetch dynamically imported module'));

function open(load: () => Promise<{ Hello: typeof Hello }>) {
  const reload = vi.fn();
  vi.spyOn(window, 'location', 'get').mockReturnValue({ ...window.location, reload } as Location);
  const Page = lazyPage(load, 'Hello');
  render(<Suspense fallback={<p>Waiting</p>}><Page /></Suspense>);
  return reload;
}

describe('a page in a file of its own', () => {
  it('shows once its file is here', async () => {
    const reload = open(() => Promise.resolve({ Hello }));
    expect(await screen.findByText('Hello')).toBeInTheDocument();
    expect(reload).not.toHaveBeenCalled();
  });

  it('reloads once when a release took the file away, then says so with a retry', async () => {
    const first = open(gone);
    await waitFor(() => expect(first).toHaveBeenCalledTimes(1));
    expect(screen.queryByText(en.common.pageNotLoaded)).not.toBeInTheDocument();
    const second = open(gone);
    expect(await screen.findByText(en.common.pageNotLoaded)).toBeInTheDocument();
    expect(second).not.toHaveBeenCalled();
  });

  it('does not reload without a connection', async () => {
    vi.spyOn(navigator, 'onLine', 'get').mockReturnValue(false);
    const reload = open(gone);
    expect(await screen.findByText(en.common.pageNotLoaded)).toBeInTheDocument();
    expect(reload).not.toHaveBeenCalled();
  });

  it('is fetched for the address opened, inside its gate, and for no other', () => {
    const [here, there] = [vi.fn(() => Promise.resolve({ Hello })), vi.fn(() => Promise.resolve({ Hello }))];
    const [Here, There] = [lazyPage(here, 'Hello'), lazyPage(there, 'Hello')];
    const routes: RouteObject[] = [{ path: '/', children: [{ path: 'here', element: <div><Here /></div> }, { path: 'there', element: <There /> }] }];
    fetchPagesOf(matchRoutes(routes, '/here'));
    expect(here).toHaveBeenCalledTimes(1);
    expect(there).not.toHaveBeenCalled();
  });

  it('is fetched ahead too, also in a browser without idle callbacks', async () => {
    vi.resetModules();
    const fresh = await import('./lazyPage');
    const [one, two] = [vi.fn(() => Promise.resolve({ Hello })), vi.fn(() => Promise.resolve({ Hello }))];
    fresh.lazyPage(one, 'Hello');
    fresh.lazyPage(two, 'Hello');
    expect('requestIdleCallback' in window).toBe(false);
    fresh.fetchRestWhenIdle();
    await waitFor(() => expect(two).toHaveBeenCalledTimes(1));
    expect(one).toHaveBeenCalledTimes(1);
  });
});
