import { beforeEach, describe, expect, it } from 'vitest';
import { screen, waitFor } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { mockFetch, renderAt, withStatus } from '@/test/render';

const TOKEN = 'c'.repeat(64);
const page = { business: 'Atölye Örnek', questions: ['business', 'products'], sent: false };

describe('the welcome form', () => {
  beforeEach(() => window.localStorage.clear());

  it('opens with no account and sends only what was answered', async () => {
    const user = userEvent.setup();
    const calls = mockFetch({ [`GET /api/intake/${TOKEN}`]: page, [`POST /api/intake/${TOKEN}`]: { ...page, sent: true } });
    renderAt(`/tanisma/${TOKEN}`);
    const first = await screen.findByRole('textbox', { name: /What do you do/ });
    expect(calls.map((c) => c.path)).toEqual([`/api/intake/${TOKEN}`]);
    await user.type(screen.getByRole('textbox', { name: /Your name/ }), 'Ayşe');
    await user.click(screen.getByRole('button', { name: 'Send' }));
    expect(screen.getByText('Answer at least one question.')).toBeInTheDocument();
    await user.type(first, 'Kişiye özel figür');
    await user.click(screen.getByRole('button', { name: 'Send' }));
    expect(await screen.findByText('Thank you, it arrived')).toBeInTheDocument();
    expect(calls.at(-1)?.body).toEqual({ name: 'Ayşe', answers: { business: 'Kişiye özel figür' } });
    await waitFor(() => expect(window.localStorage.length).toBe(0));
  });

  it('keeps what was typed when the page is opened again', async () => {
    const user = userEvent.setup();
    mockFetch({ [`GET /api/intake/${TOKEN}`]: page });
    const { unmount } = renderAt(`/tanisma/${TOKEN}`);
    await user.type(await screen.findByRole('textbox', { name: /What do you do/ }), 'Figure');
    unmount();
    renderAt(`/tanisma/${TOKEN}`);
    expect(await screen.findByRole('textbox', { name: /What do you do/ })).toHaveValue('Figure');
  });

  it('says a closed link is closed', async () => {
    mockFetch({ [`GET /api/intake/${TOKEN}`]: withStatus(404, { code: 'NOT_FOUND', message: 'no', details: {} }) });
    renderAt(`/tanisma/${TOKEN}`);
    expect(await screen.findByRole('heading', { name: 'This link is no longer open' })).toBeInTheDocument();
  });
});
