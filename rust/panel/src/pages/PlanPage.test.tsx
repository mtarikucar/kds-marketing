import { describe, expect, it } from 'vitest';
import { screen, waitFor } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { mockFetch, renderAt, withStatus } from '@/test/render';

const TOKEN = 'b'.repeat(64);
const waits = { row_id: 'slot:1', day: '2099-01-08', at: '2099-01-08T16:00:00Z', title: 'Gri figür renk alıyor', format: 'carousel', channel: 'Instagram', cover_url: null, state: 'waiting' };
const planned = { row_id: null, day: '2099-01-10', at: null, title: 'Kutu açılışı', format: 'reel', channel: null, cover_url: null, state: 'planned' };
const page = { business: 'Atölye Örnek', may_approve: true, items: [waits, planned] };
const post = { item: waits, text: 'Gri figür renk alıyor.\n\n#figür', media: [], revision: 3, can_ask_change: true };

describe('the plan page', () => {
  it('opens with no account, what waits first, and an approval is to the text shown', async () => {
    const user = userEvent.setup();
    const calls = mockFetch({
      [`GET /api/plan/${TOKEN}`]: page,
      [`GET /api/plan/${TOKEN}/posts/slot%3A1`]: post,
      [`POST /api/plan/${TOKEN}/posts/slot%3A1/approve`]: { ...page, items: [{ ...waits, state: 'ready' }, planned] },
    });
    renderAt(`/plan/${TOKEN}`);
    expect(await screen.findByRole('heading', { name: 'Waiting for your approval' })).toBeInTheDocument();
    expect(screen.getByText('Kutu açılışı')).toBeInTheDocument();
    // Nothing of the signed-in panel is asked.
    expect(calls.map((c) => c.path)).toEqual([`/api/plan/${TOKEN}`]);
    await user.click(screen.getByRole('button', { name: /Gri figür renk alıyor/ }));
    await user.click(await screen.findByRole('button', { name: 'Approve' }));
    await waitFor(() => expect(screen.queryByRole('heading', { name: 'Waiting for your approval' })).not.toBeInTheDocument());
    expect(calls.find((c) => c.path.endsWith('/approve'))?.body).toEqual({ revision: 3 });
  });

  it('a change is asked for in words', async () => {
    const user = userEvent.setup();
    const calls = mockFetch({
      [`GET /api/plan/${TOKEN}`]: page,
      [`GET /api/plan/${TOKEN}/posts/slot%3A1`]: post,
      [`POST /api/plan/${TOKEN}/posts/slot%3A1/change`]: { ...page, items: [planned] },
    });
    renderAt(`/plan/${TOKEN}`);
    await user.click(await screen.findByRole('button', { name: /Gri figür renk alıyor/ }));
    await user.click(await screen.findByRole('button', { name: 'Ask for a change' }));
    await user.type(screen.getByRole('textbox', { name: 'What should change?' }), 'İlk görsel daha aydınlık olsun');
    await user.click(screen.getByRole('button', { name: 'Send' }));
    await waitFor(() => expect(calls.find((c) => c.path.endsWith('/change'))?.body).toEqual({ revision: 3, note: 'İlk görsel daha aydınlık olsun' }));
  });

  it('a change names the slides it is about', async () => {
    const user = userEvent.setup();
    const media = [1, 2, 3].map((n) => ({ url: `https://dosya.ornek/${n}.jpg`, mime: 'image/jpeg' }));
    const calls = mockFetch({
      [`GET /api/plan/${TOKEN}`]: page,
      [`GET /api/plan/${TOKEN}/posts/slot%3A1`]: { ...post, media },
      [`POST /api/plan/${TOKEN}/posts/slot%3A1/change`]: { ...page, items: [planned] },
    });
    renderAt(`/plan/${TOKEN}`);
    await user.click(await screen.findByRole('button', { name: /Gri figür renk alıyor/ }));
    await user.click(await screen.findByRole('button', { name: 'Ask for a change' }));
    await user.click(screen.getByRole('button', { name: 'Image 3 of 3' }));
    await user.click(screen.getByRole('button', { name: 'Image 1 of 3' }));
    await user.type(screen.getByRole('textbox', { name: 'What should change?' }), 'Yazı küçülsün');
    await user.click(screen.getByRole('button', { name: 'Send' }));
    await waitFor(() => expect(calls.find((c) => c.path.endsWith('/change'))?.body).toEqual({ revision: 3, note: 'Image 1, 3: Yazı küçülsün' }));
  });

  it('a link that only shows offers no answer', async () => {
    const user = userEvent.setup();
    mockFetch({
      [`GET /api/plan/${TOKEN}`]: { ...page, may_approve: false },
      [`GET /api/plan/${TOKEN}/posts/slot%3A1`]: { ...post, revision: null, can_ask_change: false },
    });
    renderAt(`/plan/${TOKEN}`);
    await user.click(await screen.findByRole('button', { name: /Gri figür renk alıyor/ }));
    expect(await screen.findByText(/#figür/)).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Approve' })).not.toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Ask for a change' })).not.toBeInTheDocument();
  });

  it('a closed link says so and never sends anyone to the sign-in', async () => {
    mockFetch({ [`GET /api/plan/${TOKEN}`]: withStatus(404, { code: 'NOT_FOUND', message: 'x', details: {} }) });
    const { router } = renderAt(`/plan/${TOKEN}`);
    expect(await screen.findByRole('heading', { name: 'This link is no longer open' })).toBeInTheDocument();
    expect(router.state.location.pathname).toBe(`/plan/${TOKEN}`);
  });
});
