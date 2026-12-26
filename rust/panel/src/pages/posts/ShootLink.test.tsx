import { expect, it } from 'vitest';
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { render, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { MemoryRouter } from 'react-router-dom';
import { me } from '@/test/fixtures';
import { mockFetch } from '@/test/render';
import { ShootLinkButton } from './ShootLink';

const draw = () =>
  render(<QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}><MemoryRouter><ShootLinkButton /></MemoryRouter></QueryClientProvider>);

it('opens the link, ready to copy or send on WhatsApp, and closes it', async () => {
  const user = userEvent.setup();
  const calls = mockFetch({
    'GET /api/auth/me': me,
    'POST /api/studio/shoot-link': { path: '/cek/abc', opened_at: '2026-12-26T09:00:00Z' },
    'DELETE /api/studio/shoot-link': { path: null, opened_at: null },
  });
  draw();
  await user.click(await screen.findByRole('button', { name: 'Çekecek kişiye gönder' }));
  const url = `${window.location.origin}/cek/abc`;
  expect(await screen.findByDisplayValue(url)).toBeInTheDocument();
  expect(decodeURIComponent(screen.getByRole('link', { name: 'WhatsApp ile gönder' }).getAttribute('href')!)).toContain(url);
  await user.click(screen.getByRole('button', { name: 'Bağlantıyı kapat' }));
  expect(await screen.findByText('Bağlantı kapalı')).toBeInTheDocument();
  expect(calls.filter((c) => c.path === '/api/studio/shoot-link').map((c) => c.method)).toEqual(['POST', 'DELETE']);
});
