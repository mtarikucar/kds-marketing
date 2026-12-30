import { materialsPage } from '@/test/materials';
import { describe, expect, it } from 'vitest';
import { fireEvent, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { mockFetch, renderAt, withStatus } from '@/test/render';
import { WS_ID } from '@/test/fixtures';
import { conversation, inboxAnswers } from '@/test/inbox';

const material = {
  id: 'mat-1',
  workspace_id: WS_ID,
  file_id: 'file-9',
  mime: 'image/jpeg',
  title: 'Örnek kupa',
  origin: { kind: 'real' },
  binding: { kind: 'genel' },
  freed: null,
  share: { permission: 'shareable', by: 'user-1', at: '2026-10-23T10:00:00Z' },
  tags: {},
  tags_reviewed_by: null,
  people: [],
  captured_at: null,
  created_by: { kind: 'system', component: 'test' },
  revision: 1,
  created_at: '2026-10-23T10:00:00Z',
  erased_at: null,
};

function answers(extra: Record<string, unknown> = {}) {
  return {
    ...inboxAnswers,
    'GET /api/studio/materials': materialsPage(material),
    'GET /api/studio/materials/mat-1/preview': { url: 'https://files.example/files/file-9', expires_at: '2026-10-23T11:00:00Z' },
    'POST /api/inbox/conversations/conv-1/reply': { message_id: 'm-out', state: 'sent' },
    ...extra,
  };
}

/** The conversation as one on a channel of `kind_key`. */
const on = (kind_key: string) => ({ 'GET /api/inbox/conversations/conv-1': { ...conversation, kind_key } });

async function pickFromComputer(files: File | File[], applyAccept = false) {
  const user = userEvent.setup({ applyAccept });
  await user.click(screen.getByRole('button', { name: 'Add a file' }));
  await user.click(await screen.findByRole('menuitem', { name: 'From the computer' }));
  await user.upload(screen.getByTestId('reply-file'), files);
  return user;
}

describe('Attaching files to a reply', () => {
  it('sends a library photo with the typed text as its caption', async () => {
    const calls = mockFetch(answers());
    renderAt('/inbox/conv-1');
    const box = await screen.findByRole('textbox', { name: 'Your reply' });
    await userEvent.click(screen.getByRole('button', { name: 'Add a file' }));
    await userEvent.click(await screen.findByRole('menuitem', { name: 'From the library' }));
    const dialog = await screen.findByRole('dialog');
    const choices = await within(dialog).findAllByRole('button', { name: 'Örnek kupa' });
    expect(choices).toHaveLength(1);
    // Only a material that may be sent, of a type WhatsApp takes, is asked for (no GIF there).
    const asked = new URLSearchParams(calls.find((c) => c.path === '/api/studio/materials')!.search);
    expect(asked.get('state')).toBe('shared');
    expect(asked.get('mime')).toContain('image/jpeg');
    expect(asked.get('mime')).not.toContain('image/gif');
    await userEvent.click(choices[0]!);
    await userEvent.type(box, 'Böyle olacak');
    await userEvent.click(screen.getByRole('button', { name: 'Send reply' }));
    await waitFor(() => expect(calls.some((c) => c.method === 'POST' && c.path.endsWith('/reply'))).toBe(true));
    const sent = calls.find((c) => c.method === 'POST' && c.path.endsWith('/reply'))!;
    expect(sent.body).toMatchObject({ text: 'Böyle olacak', intent: 'reply', files: [{ material_id: 'mat-1' }] });
  });

  it('shows the small picture the list names, and the file itself once that one fails', async () => {
    const small = 'https://files.example/files/file-9?purpose=small';
    const calls = mockFetch(answers({ 'GET /api/studio/materials': { ...materialsPage(material), small_urls: { 'mat-1': small } } }));
    renderAt('/inbox/conv-1');
    await userEvent.click(await screen.findByRole('button', { name: 'Add a file' }));
    await userEvent.click(await screen.findByRole('menuitem', { name: 'From the library' }));
    const picture = await within(await screen.findByRole('dialog')).findByRole('img', { name: 'Örnek kupa' });
    expect(picture).toHaveAttribute('src', small);
    expect(calls.some((c) => c.path.endsWith('/preview'))).toBe(false);
    fireEvent.error(picture);
    await waitFor(() => expect(screen.getByRole('img', { name: 'Örnek kupa' })).toHaveAttribute('src', 'https://files.example/files/file-9'));
  });

  it('shows why the server refused a file', async () => {
    mockFetch(
      answers({
        'POST /api/inbox/conversations/conv-1/reply': withStatus(422, {
          code: 'VALIDATION',
          message: 'the file cannot be sent',
          details: { field: 'files', reason: 'material_not_shareable' },
        }),
      }),
    );
    renderAt('/inbox/conv-1');
    await screen.findByRole('textbox', { name: 'Your reply' });
    await userEvent.click(screen.getByRole('button', { name: 'Add a file' }));
    await userEvent.click(await screen.findByRole('menuitem', { name: 'From the library' }));
    await userEvent.click(within(await screen.findByRole('dialog')).getByRole('button', { name: 'Örnek kupa' }));
    await userEvent.click(screen.getByRole('button', { name: 'Send reply' }));
    expect(await screen.findByText('This photo may not be shared')).toBeInTheDocument();
  });

  it('uploads a PDF from the computer with its type, shows it, and sends it as a file', async () => {
    const calls = mockFetch(answers({ 'POST /api/studio/files': { id: 'file-1' } }));
    renderAt('/inbox/conv-1');
    await screen.findByRole('textbox', { name: 'Your reply' });
    await pickFromComputer(new File(['%PDF-1.7 x'], 'teklif.pdf', { type: 'application/pdf' }));
    expect(screen.getByTestId('reply-attached')).toHaveTextContent('teklif.pdf');
    // Nothing is uploaded until the reply is sent.
    expect(calls.some((c) => c.path === '/api/studio/files')).toBe(false);
    await userEvent.click(screen.getByRole('button', { name: 'Send reply' }));
    await waitFor(() => expect(calls.some((c) => c.method === 'POST' && c.path.endsWith('/reply'))).toBe(true));
    const upload = calls.find((c) => c.path === '/api/studio/files')!;
    expect(upload.body).toMatchObject({ filename: 'teklif.pdf', mime: 'application/pdf' });
    const sent = calls.find((c) => c.method === 'POST' && c.path.endsWith('/reply'))!;
    expect(sent.body).toMatchObject({ text: '', files: [{ file_id: 'file-1' }] });
  });

  it('refuses a type or a size the channel does not take before uploading, and lets a file be removed', async () => {
    const calls = mockFetch(answers());
    renderAt('/inbox/conv-1');
    await screen.findByRole('textbox', { name: 'Your reply' });
    await pickFromComputer(new File(['GIF89a'], 'hareket.gif', { type: 'image/gif' }));
    expect(await screen.findByRole('alert')).toHaveTextContent('This channel does not take this file type');
    const big = new File(['x'], 'buyuk.jpg', { type: 'image/jpeg' });
    Object.defineProperty(big, 'size', { value: 6 * 1024 * 1024 });
    await pickFromComputer(big);
    expect(await screen.findByRole('alert')).toHaveTextContent('at most 5 MB');
    expect(screen.queryByTestId('reply-attached')).toBeNull();
    // An Office file is a document WhatsApp takes; removing it leaves nothing attached.
    await pickFromComputer(new File(['PK'], 'liste.docx', { type: '' }));
    expect(screen.getByTestId('reply-attached')).toHaveTextContent('liste.docx');
    await userEvent.click(screen.getByRole('button', { name: 'Remove the file' }));
    expect(screen.queryByTestId('reply-attached')).toBeNull();
    expect(calls.some((c) => c.path === '/api/studio/files')).toBe(false);
  });

  it('says the text goes after a voice note on WhatsApp', async () => {
    mockFetch(answers());
    renderAt('/inbox/conv-1');
    const box = await screen.findByRole('textbox', { name: 'Your reply' });
    await pickFromComputer(new File(['OggS'], 'not.ogg', { type: 'audio/ogg' }));
    await userEvent.type(box, 'Dinler misin');
    expect(screen.getByText(/once WhatsApp accepts the file/)).toBeInTheDocument();
  });

  it('takes several files on an email, within its count', async () => {
    const calls = mockFetch(
      answers({
        ...on('mailbox'),
        'POST /api/studio/files': { id: 'file-2' },
      }),
    );
    renderAt('/inbox/conv-1');
    await screen.findByRole('textbox', { name: 'Your reply' });
    await pickFromComputer([
      new File(['%PDF-1.7'], 'teklif.pdf', { type: 'application/pdf' }),
      new File(['x'], 'foto.png', { type: 'image/png' }),
    ]);
    expect(screen.getAllByTestId('reply-attached')).toHaveLength(2);
    await userEvent.click(screen.getByRole('button', { name: 'Send reply' }));
    await waitFor(() => expect(calls.some((c) => c.method === 'POST' && c.path.endsWith('/reply'))).toBe(true));
    const sent = calls.find((c) => c.method === 'POST' && c.path.endsWith('/reply'))!;
    expect(sent.body).toMatchObject({ files: [{ file_id: 'file-2' }, { file_id: 'file-2' }] });
  });

  it('sends a 512 square WebP as a sticker on WhatsApp and refuses an animated one of another size', async () => {
    mockFetch(answers());
    renderAt('/inbox/conv-1');
    const box = await screen.findByRole('textbox', { name: 'Your reply' });
    const webp = (side: number, animated: boolean, name: string) => {
      const head = new Uint8Array(30);
      head.set([...'RIFF'].map((c) => c.charCodeAt(0)), 0);
      head.set([...'WEBPVP8X'].map((c) => c.charCodeAt(0)), 8);
      head[20] = animated ? 0x02 : 0;
      head[24] = (side - 1) & 0xff;
      head[25] = (side - 1) >> 8;
      head[27] = (side - 1) & 0xff;
      head[28] = (side - 1) >> 8;
      return new File([head], name, { type: 'image/webp' });
    };
    await pickFromComputer(webp(300, true, 'hareket.webp'));
    expect(await screen.findByRole('alert')).toHaveTextContent('512×512');
    await pickFromComputer(webp(512, false, 'cikartma.webp'));
    expect(await screen.findByTestId('reply-attached')).toHaveTextContent('cikartma.webp');
    await userEvent.type(box, 'Selam');
    expect(screen.getByText(/once WhatsApp accepts the file/)).toBeInTheDocument();
  });

  it('takes one JPEG or PNG of at most 3 MB on TikTok, the text after it', async () => {
    mockFetch(answers(on('tiktok_dm')));
    renderAt('/inbox/conv-1');
    const box = await screen.findByRole('textbox', { name: 'Your reply' });
    expect(screen.getByRole('button', { name: 'Add a file' })).toBeEnabled();
    await pickFromComputer(new File(['%PDF-1.7'], 'teklif.pdf', { type: 'application/pdf' }));
    expect(await screen.findByRole('alert')).toHaveTextContent('JPEG, PNG');
    const big = new File(['x'], 'buyuk.png', { type: 'image/png' });
    Object.defineProperty(big, 'size', { value: 4 * 1024 * 1024 });
    await pickFromComputer(big);
    expect(await screen.findByRole('alert')).toHaveTextContent('at most 3 MB');
    await pickFromComputer(new File(['x'], 'kupa.jpg', { type: 'image/jpeg' }));
    expect(await screen.findByTestId('reply-attached')).toHaveTextContent('kupa.jpg');
    // TikTok carries no text with an image: it goes as a message of its own after it.
    await userEvent.type(box, 'Böyle olacak');
    expect(screen.getByText(/TikTok never carries an image and text in one message/)).toBeInTheDocument();
  });

  it('turns the attach control off where TikTok takes no image, and says why', async () => {
    mockFetch(
      answers({
        'GET /api/inbox/conversations/conv-1': { ...conversation, kind_key: 'tiktok_dm', files_refused: 'tiktok_media_unavailable' },
      }),
    );
    renderAt('/inbox/conv-1');
    await screen.findByRole('textbox', { name: 'Your reply' });
    const attach = screen.getByRole('button', { name: 'Add a file' });
    expect(attach).toBeDisabled();
    const why = 'TikTok does not allow images in this conversation (a regional limit). You can still send text.';
    expect(screen.getByText(why)).toBeInTheDocument();
    expect(attach).toHaveAccessibleDescription(why);
    // The text still goes.
    expect(screen.getByRole('textbox', { name: 'Your reply' })).toBeEnabled();
  });

  it('says why TikTok refused an image the server would not queue', async () => {
    mockFetch(
      answers({
        ...on('tiktok_dm'),
        'POST /api/studio/files': { id: 'file-1' },
        'POST /api/inbox/conversations/conv-1/reply': withStatus(422, {
          code: 'VALIDATION',
          message: 'the file cannot be sent',
          details: { field: 'files', reason: 'tiktok_media_unavailable' },
        }),
      }),
    );
    renderAt('/inbox/conv-1');
    await screen.findByRole('textbox', { name: 'Your reply' });
    await pickFromComputer(new File(['x'], 'kupa.png', { type: 'image/png' }));
    await userEvent.click(screen.getByRole('button', { name: 'Send reply' }));
    expect(await screen.findByText('TikTok takes no image in this conversation; you can still send text.')).toBeInTheDocument();
  });

  it('offers no attach control on SMS', async () => {
    mockFetch(answers(on('sms_line')));
    renderAt('/inbox/conv-1');
    await screen.findByRole('textbox', { name: 'Your reply' });
    expect(screen.queryByRole('button', { name: 'Add a file' })).toBeNull();
  });
});
