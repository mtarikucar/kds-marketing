import { describe, expect, it, vi } from 'vitest';
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { render, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { MemoryRouter } from 'react-router-dom';
import en from '@/i18n/en.json';
import { me } from '@/test/fixtures';
import { delayed, mockFetch, renderAt, withStatus, type FetchCall } from '@/test/render';
import { postsAnswers, postsOut, setViewport } from '@/test/postsPage';
import { legacyModules } from '@/test/modules';
import { UploadProvider } from '../content/uploads';
import { addFiles } from './SpecialDays';

// No upload is left staged at the server (design 2026-11-29 §5.6.5: a person holds five, a
// workspace ten): taking a file away, closing the tray or the composer gives its bytes up, and a
// file tried again goes on under its own key.

vi.setConfig({ testTimeout: 20_000 });

const STREAM = '/api/studio/files/stream';
const withIdeas = { ...legacyModules, modules: [...legacyModules.modules, { ...legacyModules.modules[0], blueprint: { ...legacyModules.modules[0].blueprint, id: 'ideas', name: 'Ideas and campaigns' } }] };
const of = (calls: FetchCall[], method: string) => calls.filter((c) => c.method === method && c.path === STREAM);
const keyOf = (c: FetchCall | undefined) => c?.headers.get('X-Jeeta-Request-Key');

function tray() {
  render(
    <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
      <MemoryRouter>
        <UploadProvider enabled dropAnywhere={false}><span /></UploadProvider>
      </MemoryRouter>
    </QueryClientProvider>,
  );
  return screen.getByTestId('content-upload-input');
}

describe('Dosyalar', () => {
  it('shows how far a file has come, and Vazgeç stops it and gives its bytes up', async () => {
    const user = userEvent.setup();
    const calls = mockFetch({ 'GET /api/auth/me': me, [`POST ${STREAM}`]: delayed(3000, { id: 'f-1' }), [`DELETE ${STREAM}`]: { discarded: true } });
    await user.upload(tray(), new File(['mp4'], 'atolye.mp4', { type: 'video/mp4' }));
    const region = await screen.findByRole('region', { name: en.content.upload.tray });
    await user.click(within(region).getByRole('button', { name: `${en.postsStudio.upload.cancel}: atolye.mp4` }));
    await waitFor(() => expect(of(calls, 'DELETE')).toHaveLength(1));
    expect(keyOf(of(calls, 'DELETE')[0])).toBe(keyOf(of(calls, 'POST')[0]));
    expect(within(region).queryByText('atolye.mp4')).not.toBeInTheDocument();
  });

  it('closing the tray gives a failed file’s staged bytes up', async () => {
    const user = userEvent.setup();
    const calls = mockFetch({ 'GET /api/auth/me': me, [`POST ${STREAM}`]: withStatus(500, { code: 'INTERNAL', message: 'x', details: {} }), [`DELETE ${STREAM}`]: { discarded: true } });
    await user.upload(tray(), new File(['jpeg'], 'kupa.jpg', { type: 'image/jpeg' }));
    const region = await screen.findByRole('region', { name: en.content.upload.tray });
    await within(region).findByRole('button', { name: en.common.retry });
    await user.click(within(region).getByRole('button', { name: en.kit.close }));
    await waitFor(() => expect(of(calls, 'DELETE')).toHaveLength(1));
    expect(keyOf(of(calls, 'DELETE')[0])).toBe(keyOf(of(calls, 'POST')[0]));
  });
});

describe('the composer', () => {
  it('taking a file away while the send runs stops the send, gives the bytes up and keeps the draft', async () => {
    const user = userEvent.setup();
    setViewport('desk');
    const calls = mockFetch(postsAnswers(postsOut(), {
      'GET /api/workspace/modules': withIdeas,
      'GET /api/flow/modules/ideas/records': { module_id: 'ideas', view: 'produced', records: [] },
      [`POST ${STREAM}`]: delayed(3000, { id: 'f-1' }),
      [`DELETE ${STREAM}`]: { discarded: true },
      'POST /api/content/post-requests': { row: postsOut().rows[0] },
    }));
    renderAt('/ideas');
    const region = await screen.findByRole('region', { name: en.postsPage.composer.region }, { timeout: 5000 });
    await user.upload(screen.getByTestId('composer-file-input'), new File(['mp4'], 'atolye.mp4', { type: 'video/mp4' }));
    await user.type(within(region).getByLabelText(en.postsPage.composer.label), 'Bir kupa');
    await user.click(within(region).getByRole('button', { name: en.postsPage.composer.send }));
    await waitFor(() => expect(of(calls, 'POST')).toHaveLength(1));
    await user.click(within(region).getByRole('button', { name: en.postsPage.composer.remove.replace('{{name}}', 'atolye.mp4') }));
    await waitFor(() => expect(of(calls, 'DELETE')).toHaveLength(1));
    expect(keyOf(of(calls, 'DELETE')[0])).toBe(keyOf(of(calls, 'POST')[0]));
    // The send ends (once the part's answer is in: the test's server ignores the abort); no
    // request without its video, and the draft stays as typed.
    await waitFor(() => expect(within(region).getByRole('button', { name: en.postsPage.composer.send })).toBeEnabled(), { timeout: 6000 });
    expect(calls.find((c) => c.path === '/api/content/post-requests')).toBeUndefined();
    expect(within(region).getByLabelText(en.postsPage.composer.label)).toHaveValue('Bir kupa');
    expect(within(region).queryByRole('alert')).not.toBeInTheDocument();
  });

  it('a file taken away before Gönder: the post goes without it', async () => {
    const user = userEvent.setup();
    setViewport('desk');
    const calls = mockFetch(postsAnswers(postsOut(), {
      'GET /api/workspace/modules': withIdeas,
      'GET /api/flow/modules/ideas/records': { module_id: 'ideas', view: 'produced', records: [] }, 'POST /api/content/post-requests': { row: postsOut().rows[0] } }));
    renderAt('/ideas');
    const region = await screen.findByRole('region', { name: en.postsPage.composer.region }, { timeout: 5000 });
    await user.upload(screen.getByTestId('composer-file-input'), new File(['mp4'], 'atolye.mp4', { type: 'video/mp4' }));
    await user.click(within(region).getByRole('button', { name: en.postsPage.composer.remove.replace('{{name}}', 'atolye.mp4') }));
    await user.type(within(region).getByLabelText(en.postsPage.composer.label), 'Bir kupa');
    await user.click(within(region).getByRole('button', { name: en.postsPage.composer.send }));
    await waitFor(() => expect(calls.find((c) => c.path === '/api/content/post-requests')?.body).toMatchObject({ text: 'Bir kupa', file_ids: [] }));
    expect(of(calls, 'POST')).toHaveLength(0);
  });
});

describe('a file tried again', () => {
  it('goes on under the key it had in this tab', async () => {
    const calls = mockFetch({ 'GET /api/auth/me': me });
    let n = 0;
    vi.stubGlobal('fetch', vi.fn(async (url: string, init: RequestInit) => {
      const headers = new Headers(init.headers);
      calls.push({ method: init.method ?? 'GET', path: new URL(url, 'http://x').pathname, search: '', headers, body: null });
      if (new URL(url, 'http://x').pathname === STREAM) {
        n += 1;
        return n === 1
          ? new Response(JSON.stringify({ code: 'INTERNAL', message: 'x', details: {} }), { status: 500, headers: { 'content-type': 'application/json' } })
          : new Response(JSON.stringify({ id: 'f-1' }), { status: 200, headers: { 'content-type': 'application/json' } });
      }
      return new Response(JSON.stringify({ row: null, day: null }), { status: 200, headers: { 'content-type': 'application/json' } });
    }));
    const file = new File(['jpeg'], 'gun.jpg', { type: 'image/jpeg', lastModified: 7 });
    const target = { kind: 'special_day' as const, key: 'teachers', year: 2026 };
    await expect(addFiles([file], target)).rejects.toBeTruthy();
    await addFiles([file], target);
    const posts = of(calls, 'POST');
    expect(posts).toHaveLength(2);
    expect(keyOf(posts[1])).toBe(keyOf(posts[0]));
  });
});
