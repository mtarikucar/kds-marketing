import { describe, expect, it } from 'vitest';
import { fireEvent, screen, waitFor } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { mockFetch, renderAt, withStatus } from '@/test/render';

const TOKEN = 'a'.repeat(64);
const item = { id: 'r-1', text: 'Figürün boyanmasını yandan çek, 10 saniye', title: 'Gri figür renk alıyor', format: 'reel', day: '2099-01-08', by: '2099-01-05', person: null, hook: null, files: 0, room: 20 };
const page = { business: 'Atölye Örnek', items: [item] };

describe('the shoot page', () => {
  it('opens with no account and says what to shoot, and by when', async () => {
    const calls = mockFetch({ [`GET /api/shoot/${TOKEN}`]: page });
    renderAt(`/cek/${TOKEN}`);
    expect(await screen.findByRole('heading', { name: item.text })).toBeInTheDocument();
    expect(screen.getByText('Atölye Örnek')).toBeInTheDocument();
    expect(screen.getByText(/By Monday 5 January/)).toBeInTheDocument();
    // Nothing of the signed-in panel is asked.
    expect(calls.map((c) => c.path)).toEqual([`/api/shoot/${TOKEN}`]);
  });

  it('takes an iPhone video, sends it to the item and says it arrived', async () => {
    const user = userEvent.setup();
    const calls = mockFetch({
      [`GET /api/shoot/${TOKEN}`]: page,
      [`POST /api/shoot/${TOKEN}/files`]: { id: 'f-1' },
      [`POST /api/shoot/${TOKEN}/requests/r-1`]: { ...page, items: [{ ...item, files: 1 }] },
    });
    renderAt(`/cek/${TOKEN}`);
    await user.upload(await screen.findByLabelText(`Film or choose: ${item.text}`), new File(['mov'], 'IMG_1.MOV', { type: 'video/quicktime' }));
    expect(await screen.findByText('1 file arrived')).toBeInTheDocument();
    const send = calls.find((c) => c.path.endsWith('/requests/r-1'));
    expect(send?.body).toMatchObject({ file_ids: ['f-1'] });
  });

  it('says what can be sent when a file is neither a photo nor a video', async () => {
    const calls = mockFetch({ [`GET /api/shoot/${TOKEN}`]: page });
    renderAt(`/cek/${TOKEN}`);
    fireEvent.change(await screen.findByLabelText(`Film or choose: ${item.text}`), { target: { files: [new File(['x'], 'liste.pdf', { type: 'application/pdf' })] } });
    expect(await screen.findByText(/Only photos and videos/)).toBeInTheDocument();
    expect(calls.filter((c) => c.method === 'POST')).toHaveLength(0);
  });

  it('asks for nothing more once enough files have arrived', async () => {
    mockFetch({ [`GET /api/shoot/${TOKEN}`]: { ...page, items: [{ ...item, files: 20, room: 0 }] } });
    renderAt(`/cek/${TOKEN}`);
    expect(await screen.findByText('Enough files have arrived for this one.')).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: /Add another/ })).not.toBeInTheDocument();
  });

  it('a closed link says so and never sends anyone to the sign-in', async () => {
    mockFetch({ [`GET /api/shoot/${TOKEN}`]: withStatus(404, { code: 'NOT_FOUND', message: 'x', details: {} }) });
    const { router } = renderAt(`/cek/${TOKEN}`);
    expect(await screen.findByRole('heading', { name: 'This link is no longer open' })).toBeInTheDocument();
    await waitFor(() => expect(router.state.location.pathname).toBe(`/cek/${TOKEN}`));
  });
});
