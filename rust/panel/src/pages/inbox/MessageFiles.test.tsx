import { afterEach, describe, expect, it, vi } from 'vitest';
import { fireEvent, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { mockFetch, renderAt } from '@/test/render';
import { WS_ID } from '@/test/fixtures';
import { inboxAnswers } from '@/test/inbox';
import type { InboxAttachment } from '@/api/types';
import i18n from '@/i18n/config';

const base = {
  conversation_id: 'conv-1',
  workspace_id: WS_ID,
  direction: 'inbound',
  author: 'customer',
  status: 'received',
  external_id: null,
  cost_minor: null,
};

function file(over: Partial<InboxAttachment>): InboxAttachment {
  return {
    index: 0,
    kind: 'image',
    file_id: 'file-1',
    filename: '',
    declared_mime: 'image/jpeg',
    mime: 'image/jpeg',
    size_bytes: 1200,
    width: 640,
    height: 480,
    state: 'stored',
    reason: null,
    skip_reason: null,
    ...over,
  };
}

function thread(items: unknown[]) {
  return {
    ...inboxAnswers,
    'GET /api/inbox/conversations/conv-1/messages': { items, next_cursor: null },
    'GET /api/inbox/messages/m-photo/media': {
      ...file({}),
      message_id: 'm-photo',
      url: 'https://files.example/files/file-1?signature=x',
      expires_at: '2026-10-23T10:10:00Z',
    },
    'GET /api/inbox/messages/m-doc/media': {
      ...file({ kind: 'document', filename: 'teklif.pdf', file_id: 'file-2' }),
      message_id: 'm-doc',
      url: 'https://files.example/files/file-2?purpose=attachment',
      expires_at: '2026-10-23T10:10:00Z',
    },
  };
}

afterEach(() => {
  vi.unstubAllGlobals();
});

describe('Files in the thread', () => {
  it('shows a customer photo small, in its place, and larger on click', async () => {
    const calls = mockFetch(
      thread([
        { ...base, id: 'm-photo', body: '[image]\nBu tarzda olsun', at: '2026-10-23T10:00:00Z', attachments: [file({})] },
      ]),
    );
    renderAt('/inbox/conv-1');
    const list = await screen.findByRole('list', { name: 'Mesajlar' });
    const photo = await within(list).findByRole('img', { name: 'Fotoğraf' });
    expect(photo).toHaveAttribute('src', 'https://files.example/files/file-1?signature=x');
    // The marker line is not shown; the caption is.
    expect(within(list).getByText('Bu tarzda olsun')).toBeInTheDocument();
    expect(within(list).queryByText(/\[image\]/)).not.toBeInTheDocument();
    expect(calls.filter((c) => c.path === '/api/inbox/messages/m-photo/media')).toHaveLength(1);
    expect(calls.find((c) => c.path === '/api/inbox/messages/m-photo/media')?.search).toBe('?index=0');
    await userEvent.click(within(list).getByRole('button', { name: 'Fotoğrafı büyüt' }));
    const dialog = await screen.findByRole('dialog');
    expect(within(dialog).getByRole('img', { name: 'Fotoğraf' })).toHaveAttribute(
      'src',
      'https://files.example/files/file-1?signature=x',
    );
  });

  it('offers a document as a named download, asked for only on click', async () => {
    const assign = vi.fn();
    vi.stubGlobal('location', { ...window.location, assign });
    const calls = mockFetch(
      thread([
        {
          ...base,
          id: 'm-doc',
          body: '[document: teklif.pdf]',
          at: '2026-10-23T10:00:00Z',
          attachments: [file({ kind: 'document', filename: 'teklif.pdf', file_id: 'file-2', mime: 'application/pdf' })],
        },
      ]),
    );
    renderAt('/inbox/conv-1');
    const button = await screen.findByRole('button', { name: 'teklif.pdf dosyasını indir' });
    expect(calls.some((c) => c.path === '/api/inbox/messages/m-doc/media')).toBe(false);
    await userEvent.click(button);
    await waitFor(() => expect(assign).toHaveBeenCalledWith('https://files.example/files/file-2?purpose=attachment'));
  });

  it('says plainly why a file is not there instead of a broken picture', async () => {
    const calls = mockFetch(
      thread([
        {
          ...base,
          id: 'm-old',
          body: '[image]',
          at: '2026-10-23T10:00:00Z',
          attachments: [file({ state: 'failed', reason: 'expired', file_id: null })],
        },
        {
          ...base,
          id: 'm-new',
          body: '[image]',
          at: '2026-10-23T10:01:00Z',
          attachments: [file({ state: 'pending', file_id: null, mime: null })],
        },
      ]),
    );
    renderAt('/inbox/conv-1');
    expect(await screen.findByText('Dosya artık alınamıyor')).toBeInTheDocument();
    expect(screen.getByText('Dosya alınıyor…')).toBeInTheDocument();
    expect(screen.queryByRole('img', { name: 'Fotoğraf' })).not.toBeInTheDocument();
    expect(calls.some((c) => c.path.includes('/media'))).toBe(false);
  });

  it('leaves a message without files as it was', async () => {
    mockFetch(thread([{ ...base, id: 'm-text', body: '[image] yazdım', at: '2026-10-23T10:00:00Z', attachments: [] }]));
    renderAt('/inbox/conv-1');
    expect(await screen.findByText('[image] yazdım')).toBeInTheDocument();
  });
});

/** The answer of `GET /api/inbox/messages/{id}/media` for `over`: an address of its own. */
function media(id: string, over: Partial<InboxAttachment>) {
  return {
    [`GET /api/inbox/messages/${id}/media`]: {
      ...file(over),
      message_id: id,
      url: `https://files.example/files/${id}?signature=x`,
      expires_at: '2099-01-01T00:10:00Z',
    },
  };
}

const voice = { kind: 'audio', mime: 'audio/ogg', declared_mime: 'audio/ogg', width: null, height: null } as const;
const clip = { kind: 'video', mime: 'video/mp4', declared_mime: 'video/mp4', width: 720, height: 1280 } as const;

describe('Every kind of chat file in the thread', () => {
  it('shows a voice message as a short labelled row and asks for its address only on play', async () => {
    const play = vi.spyOn(HTMLMediaElement.prototype, 'play');
    const calls = mockFetch({
      ...thread([{ ...base, id: 'm-voice', body: '[audio]', at: '2026-10-23T10:00:00Z', attachments: [file(voice)] }]),
      ...media('m-voice', voice),
    });
    renderAt('/inbox/conv-1');
    const list = await screen.findByRole('list', { name: 'Mesajlar' });
    const button = await within(list).findByRole('button', { name: 'Sesli mesajı oynat' });
    expect(button).toHaveTextContent('Sesli mesaj');
    expect(within(list).queryByText(/\[audio\]/)).not.toBeInTheDocument();
    expect(calls.some((c) => c.path.endsWith('/media'))).toBe(false);
    await userEvent.click(button);
    const player = await within(list).findByLabelText('Sesli mesaj');
    expect(player.tagName).toBe('AUDIO');
    expect(player).toHaveAttribute('src', 'https://files.example/files/m-voice?signature=x');
    expect(player).toHaveAttribute('controls');
    expect(player).toHaveAttribute('preload', 'none');
    expect(player).not.toHaveAttribute('autoplay');
    expect(calls.filter((c) => c.path === '/api/inbox/messages/m-voice/media')).toHaveLength(1);
    expect(calls.find((c) => c.path === '/api/inbox/messages/m-voice/media')?.search).toBe('?index=0');
    await waitFor(() => expect(play).toHaveBeenCalled());
    play.mockRestore();
  });

  it('asks again for an address that ended while playing, and goes on from where it was', async () => {
    const play = vi.spyOn(HTMLMediaElement.prototype, 'play');
    const calls = mockFetch({
      ...thread([{ ...base, id: 'm-voice', body: '[audio]', at: '2026-10-23T10:00:00Z', attachments: [file(voice)] }]),
      ...media('m-voice', voice),
    });
    renderAt('/inbox/conv-1');
    await userEvent.click(await screen.findByRole('button', { name: 'Sesli mesajı oynat' }));
    const player = (await screen.findByLabelText('Sesli mesaj')) as HTMLAudioElement;
    fireEvent.playing(player);
    player.currentTime = 42;
    // The browser's next request for more of the file is refused: the address has ended.
    fireEvent.error(player);
    await waitFor(() => expect(calls.filter((c) => c.path === '/api/inbox/messages/m-voice/media')).toHaveLength(2));
    await waitFor(() => expect(play).toHaveBeenCalledTimes(2));
    const again = screen.getByLabelText('Sesli mesaj') as HTMLAudioElement;
    again.currentTime = 0;
    fireEvent.loadedMetadata(again);
    expect(again.currentTime).toBe(42);
    play.mockRestore();
  });

  it('asks for a new address when play is pressed again after the old one ended', async () => {
    const answers = media('m-voice', voice);
    const ended = { ...answers['GET /api/inbox/messages/m-voice/media'], expires_at: '2020-01-01T00:00:00Z' };
    const calls = mockFetch({
      ...thread([{ ...base, id: 'm-voice', body: '[audio]', at: '2026-10-23T10:00:00Z', attachments: [file(voice)] }]),
      'GET /api/inbox/messages/m-voice/media': ended,
    });
    renderAt('/inbox/conv-1');
    await userEvent.click(await screen.findByRole('button', { name: 'Sesli mesajı oynat' }));
    const player = await screen.findByLabelText('Sesli mesaj');
    expect(calls.filter((c) => c.path === '/api/inbox/messages/m-voice/media')).toHaveLength(1);
    fireEvent.play(player);
    await waitFor(() => expect(calls.filter((c) => c.path === '/api/inbox/messages/m-voice/media')).toHaveLength(2));
  });

  it('says a file cannot be played when a fresh address fails, without asking in a loop', async () => {
    const calls = mockFetch({
      ...thread([{ ...base, id: 'm-voice', body: '[audio]', at: '2026-10-23T10:00:00Z', attachments: [file(voice)] }]),
      ...media('m-voice', voice),
    });
    renderAt('/inbox/conv-1');
    await userEvent.click(await screen.findByRole('button', { name: 'Sesli mesajı oynat' }));
    fireEvent.error(await screen.findByLabelText('Sesli mesaj'));
    expect(await screen.findByText('Sesli mesaj · Dosya alınamadı')).toBeInTheDocument();
    expect(calls.filter((c) => c.path === '/api/inbox/messages/m-voice/media')).toHaveLength(1);
  });

  it('plays a video in its place, small, asked for only on play', async () => {
    const calls = mockFetch({
      ...thread([
        { ...base, id: 'm-video', body: '[video]\nŞuna bak', at: '2026-10-23T10:00:00Z', attachments: [file(clip)] },
      ]),
      ...media('m-video', clip),
    });
    renderAt('/inbox/conv-1');
    const list = await screen.findByRole('list', { name: 'Mesajlar' });
    expect(await within(list).findByText('Şuna bak')).toBeInTheDocument();
    expect(within(list).queryByText(/\[video\]/)).not.toBeInTheDocument();
    const button = within(list).getByRole('button', { name: 'Videoyu oynat' });
    expect(calls.some((c) => c.path.endsWith('/media'))).toBe(false);
    await userEvent.click(button);
    const player = await within(list).findByLabelText('Video');
    expect(player.tagName).toBe('VIDEO');
    expect(player).toHaveAttribute('src', 'https://files.example/files/m-video?signature=x');
    expect(player).toHaveAttribute('playsinline');
    expect(player).toHaveAttribute('preload', 'none');
    expect(player).toHaveClass('max-h-72');
    expect(calls.filter((c) => c.path === '/api/inbox/messages/m-video/media')).toHaveLength(1);
  });

  it('shows a GIF and a sticker through the photo path, the sticker small', async () => {
    const gif = { mime: 'image/gif', declared_mime: 'image/gif' };
    const sticker = { mime: 'image/webp', declared_mime: 'image/webp', width: 512, height: 512 };
    mockFetch({
      ...thread([
        { ...base, id: 'm-gif', body: '[image]', at: '2026-10-23T10:00:00Z', attachments: [file(gif)] },
        { ...base, id: 'm-sticker', body: '[sticker]', at: '2026-10-23T10:01:00Z', attachments: [file(sticker)] },
      ]),
      ...media('m-gif', gif),
      ...media('m-sticker', sticker),
    });
    renderAt('/inbox/conv-1');
    const list = await screen.findByRole('list', { name: 'Mesajlar' });
    expect(await within(list).findByRole('img', { name: 'GIF' })).toHaveAttribute(
      'src',
      'https://files.example/files/m-gif?signature=x',
    );
    const stickerImg = await within(list).findByRole('img', { name: 'Çıkartma' });
    expect(stickerImg).toHaveAttribute('src', 'https://files.example/files/m-sticker?signature=x');
    expect(stickerImg).toHaveClass('h-24', 'w-24', 'object-contain');
    expect(within(list).getByRole('button', { name: 'Çıkartmayı büyüt' })).not.toHaveClass('border');
    expect(within(list).queryByText(/\[(image|sticker)\]/)).not.toBeInTheDocument();
  });

  it('shows a file the business sent from its phone on the outbound bubble', async () => {
    mockFetch({
      ...thread([
        {
          ...base,
          id: 'm-sent',
          direction: 'outbound',
          author: 'business_app',
          status: 'sent',
          body: '[image]\nKatalog bu',
          at: '2026-10-23T10:00:00Z',
          attachments: [file({})],
        },
      ]),
      ...media('m-sent', {}),
    });
    renderAt('/inbox/conv-1');
    const list = await screen.findByRole('list', { name: 'Mesajlar' });
    const photo = await within(list).findByRole('img', { name: 'Fotoğraf' });
    expect(photo).toHaveAttribute('src', 'https://files.example/files/m-sent?signature=x');
    expect(within(list).getByText('Katalog bu')).toBeInTheDocument();
    expect(photo.closest('li')).toHaveClass('ml-auto');
  });

  it('lays out several files on one message: photos together, the rest one under another', async () => {
    const files = [
      file({ index: 0 }),
      file({ index: 1, file_id: 'file-b' }),
      file({ ...voice, index: 2, file_id: 'file-c' }),
      file({ index: 3, kind: 'document', filename: 'fiyat.pdf', file_id: 'file-d', mime: 'application/pdf' }),
      file({ ...clip, index: 4, file_id: null, state: 'failed', reason: 'too_large' }),
    ];
    const calls = mockFetch({
      ...thread([{ ...base, id: 'm-many', body: '[image]\nHepsi burada', at: '2026-10-23T10:00:00Z', attachments: files }]),
      ...media('m-many', {}),
    });
    renderAt('/inbox/conv-1');
    const list = await screen.findByRole('list', { name: 'Mesajlar' });
    await waitFor(() => expect(within(list).getAllByRole('img', { name: 'Fotoğraf' })).toHaveLength(2));
    const grid = within(list).getAllByRole('button', { name: 'Fotoğrafı büyüt' })[0].parentElement;
    expect(grid).toHaveClass('grid');
    expect(within(list).getByRole('button', { name: 'Sesli mesajı oynat' })).toBeInTheDocument();
    expect(within(list).getByRole('button', { name: 'fiyat.pdf dosyasını indir' })).toBeInTheDocument();
    expect(within(list).getByText('Video · Dosya çok büyük')).toBeInTheDocument();
    expect(within(list).getByText('Hepsi burada')).toBeInTheDocument();
    // Only the photos ask for their addresses on their own.
    expect(calls.filter((c) => c.path.endsWith('/media')).map((c) => c.search).sort()).toEqual(['?index=0', '?index=1']);
  });

  it.each([
    ['[story mention]', 'Hikâyesinde senden bahsetti'],
    ['[story reply]\nÇok güzel olmuş', 'Hikâyeye yanıt'],
    ['[shared post]', 'Paylaşılan gönderi'],
    ['[shared post: Yaz indirimi]\nBu hâlâ geçerli mi?', 'Paylaşılan gönderi: Yaz indirimi'],
    ['[reel]', 'Reels'],
    ['[reel: Atölyeden bir gün]', 'Reels: Atölyeden bir gün'],
    ['[link: Fiyat listesi]\nŞuna baktım', 'Bağlantı: Fiyat listesi'],
    ['[unsupported]', 'Gösterilemeyen içerik'],
  ])('reads %j as a quiet label, with its text', async (body, label) => {
    mockFetch(thread([{ ...base, id: 'm-content', body, at: '2026-10-23T10:00:00Z', attachments: [] }]));
    renderAt('/inbox/conv-1');
    const list = await screen.findByRole('list', { name: 'Mesajlar' });
    expect(await within(list).findByText(label)).toBeInTheDocument();
    expect(within(list).queryByText(/\[(story|shared|reel|link|unsupported)/)).not.toBeInTheDocument();
    const text = body.split('\n')[1];
    if (text) expect(within(list).getByText(text)).toBeInTheDocument();
  });

  it("reads the business's own story mention and story reply right on an outbound bubble", async () => {
    const own = { ...base, direction: 'outbound', author: 'business_app', status: 'sent', attachments: [] };
    mockFetch(
      thread([
        { ...base, id: 'm-in', body: '[story mention]', at: '2026-10-23T10:00:00Z', attachments: [] },
        { ...own, id: 'm-out', body: '[story mention]', at: '2026-10-23T10:01:00Z' },
        { ...own, id: 'm-reply', body: '[story reply]\nTeşekkürler!', at: '2026-10-23T10:02:00Z' },
      ]),
    );
    renderAt('/inbox/conv-1');
    const list = await screen.findByRole('list', { name: 'Mesajlar' });
    expect(await within(list).findByText('Hikâyesinde senden bahsetti')).toBeInTheDocument();
    const mine = within(list).getByText('Hikâyende ondan bahsettin');
    expect(mine.closest('li')).toHaveClass('ml-auto');
    expect(within(list).getAllByText(/bahsett/)).toHaveLength(2);
    const reply = within(list).getByText('Hikâyeye yanıt');
    expect(reply.closest('li')).toHaveClass('ml-auto');
    expect(within(list).getByText('Teşekkürler!')).toBeInTheDocument();
  });

  it("reads the business's own story mention right in English", async () => {
    await i18n.changeLanguage('en');
    try {
      mockFetch(
        thread([
          {
            ...base,
            id: 'm-out',
            direction: 'outbound',
            author: 'business_app',
            status: 'sent',
            body: '[story mention]',
            at: '2026-10-23T10:00:00Z',
            attachments: [],
          },
        ]),
      );
      renderAt('/inbox/conv-1');
      const list = await screen.findByRole('list', { name: 'Messages' });
      expect(await within(list).findByText('You mentioned them in your story')).toBeInTheDocument();
      expect(within(list).queryByText('Mentioned you in their story')).not.toBeInTheDocument();
    } finally {
      await i18n.changeLanguage('tr');
    }
  });

  it('labels the markers in English too', async () => {
    await i18n.changeLanguage('en');
    try {
      mockFetch(
        thread([
          { ...base, id: 'm-1', body: '[story mention]', at: '2026-10-23T10:00:00Z', attachments: [] },
          { ...base, id: 'm-2', body: '[reel: A day]', at: '2026-10-23T10:01:00Z', attachments: [] },
          { ...base, id: 'm-3', body: '[document: offer.pdf]', at: '2026-10-23T10:02:00Z', attachments: [] },
        ]),
      );
      renderAt('/inbox/conv-1');
      const list = await screen.findByRole('list', { name: 'Messages' });
      expect(await within(list).findByText('Mentioned you in their story')).toBeInTheDocument();
      expect(within(list).getByText('Reel: A day')).toBeInTheDocument();
      expect(within(list).getByText('Document: offer.pdf · no file')).toBeInTheDocument();
    } finally {
      await i18n.changeLanguage('tr');
    }
  });

  it('shows a shared post with its picture under the label', async () => {
    mockFetch({
      ...thread([
        { ...base, id: 'm-post', body: '[shared post: Yeni koleksiyon]', at: '2026-10-23T10:00:00Z', attachments: [file({})] },
      ]),
      ...media('m-post', {}),
    });
    renderAt('/inbox/conv-1');
    const list = await screen.findByRole('list', { name: 'Mesajlar' });
    expect(await within(list).findByText('Paylaşılan gönderi: Yeni koleksiyon')).toBeInTheDocument();
    expect(await within(list).findByRole('img', { name: 'Fotoğraf' })).toBeInTheDocument();
  });

  it('says a file was named but not kept instead of showing the raw marker', async () => {
    mockFetch(
      thread([
        { ...base, id: 'm-1', body: '[video]\nBak', at: '2026-10-23T10:00:00Z', attachments: [] },
        { ...base, id: 'm-2', body: '[document: teklif.pdf]', at: '2026-10-23T10:01:00Z', attachments: [] },
        { ...base, id: 'm-3', body: '[sticker]', at: '2026-10-23T10:02:00Z', attachments: [] },
      ]),
    );
    renderAt('/inbox/conv-1');
    const list = await screen.findByRole('list', { name: 'Mesajlar' });
    expect(await within(list).findByText('Video · dosyası yok')).toBeInTheDocument();
    expect(within(list).getByText('Bak')).toBeInTheDocument();
    expect(within(list).getByText('Belge: teklif.pdf · dosyası yok')).toBeInTheDocument();
    expect(within(list).getByText('Çıkartma · dosyası yok')).toBeInTheDocument();
    expect(within(list).queryByText(/\[(video|document|sticker)/)).not.toBeInTheDocument();
  });

  it('never leaves an empty bubble: no text and no file reads as content that cannot be shown', async () => {
    mockFetch(thread([{ ...base, id: 'm-empty', body: '', at: '2026-10-23T10:00:00Z' }]));
    renderAt('/inbox/conv-1');
    const list = await screen.findByRole('list', { name: 'Mesajlar' });
    expect(await within(list).findByText('Gösterilemeyen içerik')).toBeInTheDocument();
  });

  it('says why a voice message or a video is not there', async () => {
    const calls = mockFetch(
      thread([
        {
          ...base,
          id: 'm-1',
          body: '[audio]',
          at: '2026-10-23T10:00:00Z',
          attachments: [file({ ...voice, state: 'failed', reason: 'expired', file_id: null })],
        },
        {
          ...base,
          id: 'm-2',
          body: '[video]',
          at: '2026-10-23T10:01:00Z',
          attachments: [file({ ...clip, state: 'skipped', reason: 'daily_limit', file_id: null })],
        },
        {
          ...base,
          id: 'm-3',
          body: '[audio]',
          at: '2026-10-23T10:02:00Z',
          attachments: [file({ ...voice, state: 'pending', file_id: null })],
        },
      ]),
    );
    renderAt('/inbox/conv-1');
    expect(await screen.findByText('Sesli mesaj · Dosya artık alınamıyor')).toBeInTheDocument();
    expect(screen.getByText('Video · Günlük dosya sınırı doldu')).toBeInTheDocument();
    expect(screen.getByText('Sesli mesaj · Dosya alınıyor…')).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: /oynat/ })).not.toBeInTheDocument();
    expect(calls.some((c) => c.path.includes('/media'))).toBe(false);
  });
});
