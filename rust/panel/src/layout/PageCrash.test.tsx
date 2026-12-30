import { screen } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { me } from '@/test/fixtures';
import { mockFetch, renderAt } from '@/test/render';

vi.mock('@/pages/BillingPage', () => ({ BillingPage: () => { throw new Error('broken'); } }));

describe('a page that breaks', () => {
  afterEach(() => vi.restoreAllMocks());

  it('says so in its own place, with the menu still there and a way on', async () => {
    vi.spyOn(console, 'error').mockImplementation(() => undefined);
    mockFetch({ 'GET /api/auth/me': me });
    renderAt('/billing');
    expect(await screen.findByRole('heading', { name: 'This page stopped working' })).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Try again' })).toBeInTheDocument();
    expect(screen.getByRole('link', { name: 'Back to home' })).toHaveAttribute('href', '/');
    expect(screen.getAllByRole('navigation').length).toBeGreaterThan(0);
    expect(document.title).toBe('This page stopped working · Jeeta');
  });
});
