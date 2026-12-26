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
    const first = await screen.findByRole('textbox', { name: /Ne yapıyorsunuz/ });
    expect(calls.map((c) => c.path)).toEqual([`/api/intake/${TOKEN}`]);
    await user.type(screen.getByRole('textbox', { name: /Adın/ }), 'Ayşe');
    await user.click(screen.getByRole('button', { name: 'Gönder' }));
    expect(screen.getByText('En az bir soruyu yanıtla.')).toBeInTheDocument();
    await user.type(first, 'Kişiye özel figür');
    await user.click(screen.getByRole('button', { name: 'Gönder' }));
    expect(await screen.findByText('Teşekkürler, ulaştı')).toBeInTheDocument();
    expect(calls.at(-1)?.body).toEqual({ name: 'Ayşe', answers: { business: 'Kişiye özel figür' } });
    await waitFor(() => expect(window.localStorage.length).toBe(0));
  });

  it('keeps what was typed when the page is opened again', async () => {
    const user = userEvent.setup();
    mockFetch({ [`GET /api/intake/${TOKEN}`]: page });
    const { unmount } = renderAt(`/tanisma/${TOKEN}`);
    await user.type(await screen.findByRole('textbox', { name: /Ne yapıyorsunuz/ }), 'Figür');
    unmount();
    renderAt(`/tanisma/${TOKEN}`);
    expect(await screen.findByRole('textbox', { name: /Ne yapıyorsunuz/ })).toHaveValue('Figür');
  });

  it('says a closed link is closed', async () => {
    mockFetch({ [`GET /api/intake/${TOKEN}`]: withStatus(404, { code: 'NOT_FOUND', message: 'no', details: {} }) });
    renderAt(`/tanisma/${TOKEN}`);
    expect(await screen.findByRole('heading', { name: 'Bu bağlantı artık açık değil' })).toBeInTheDocument();
  });
});
