import { describe, expect, it } from 'vitest';
import { render, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import '@/i18n/config';
import type { InboxMessage } from '@/api/types';
import { MessageText } from './MessageFiles';
import { isPlain, readMail, tidyMail } from './readMail';

// The shapes below are what each mail program really sent, with the names and words changed.
const GMAIL =
  'Hello again,\r\n\r\nWe can print these for you, and we would be glad to talk about a longer\r\nagreement with you.\r\n\r\n   - *Contract:* a fixed number of pieces for a period we agree on together\r\n   in advance.\r\n\r\n*Print Shop*\r\n\r\nOn Wed, Dec 30, 2026 at 4:11 PM Ada Lovelace - Studio <\r\nada@example.com> wrote:\r\n\r\n> Hello,\r\n>\r\n> Do you print in colour?\r\n>\r\n> On Ara 30 2026, at 3:51 PM, Print Shop <order@example.com> wrote:\r\n>\r\n>> Thank you for writing.\r\n>>\r\n>> On Wed, Dec 30, 2026 at 3:36 PM Ada <ada@example.com> wrote:\r\n>>\r\n>> The very first email.\r\n';
const TITAN =
  'Hello,\nYes, go on.\nAda\nOn Ara 30 2026, at 3:51 ös, Print Shop | Shop <order@example.com> wrote:\nThank you for writing.\nPrint Shop';
const OUTLOOK =
  'Hello,\r\n\r\nWrite to desk@example.com<mailto:desk@example.com>.\r\n[cid:image001.png@01DD97B0.03126B80]\r\n\r\nFrom: Ada <ada@example.com>\r\nSent: Tuesday, December 29, 2026 4:12 PM\r\nTo: Desk <desk@example.com>\r\nSubject: A question\r\n\r\nWhich papers do you need?\r\n';

const shape = (body: string, subject?: string) =>
  readMail(body, subject).map((p) => (p.kind === 'text' ? tidyMail(p.text, isPlain(body)) : p));

const message = (body: string, over: Partial<InboxMessage> = {}) =>
  ({ id: 'm', direction: 'inbound', author: 'customer', status: 'received', body, mail: { subject: 'Re: Hi', to: null, cc: null, bcc: null }, ...over }) as InboxMessage;

describe('an email reply in the thread', () => {
  it('shows the new words and opens the earlier emails, every one of them, on demand', async () => {
    const { container } = render(<MessageText message={message(GMAIL)} />);
    expect(container).toHaveTextContent('talk about a longer agreement with you.');
    expect(container).not.toHaveTextContent('wrote:');
    expect(container).not.toHaveTextContent('Do you print in colour?');
    await userEvent.click(screen.getByRole('button', { name: 'Show earlier emails' }));
    expect(container).toHaveTextContent('Ada Lovelace - Studio <ada@example.com> wrote:');
    for (const words of ['Do you print in colour?', 'Thank you for writing.', 'The very first email.']) expect(container).toHaveTextContent(words);
    expect(container).not.toHaveTextContent('> Do you');
    expect(container).not.toHaveTextContent('>>');
    await userEvent.click(screen.getByRole('button', { name: 'Hide earlier emails' }));
    expect(container).not.toHaveTextContent('The very first email.');
  });

  it('joins lines the mail program broke, keeps the writer’s own, and reads *bold*', () => {
    const { container } = render(<MessageText message={message(GMAIL)} />);
    expect(container.querySelector('p')!.textContent).toBe(
      'Hello again,\n\nWe can print these for you, and we would be glad to talk about a longer agreement with you.\n\n   - Contract: a fixed number of pieces for a period we agree on together in advance.\n\nPrint Shop',
    );
    expect([...container.querySelectorAll('strong')].map((b) => b.textContent)).toEqual(['Contract:', 'Print Shop']);
  });

  it('knows an earlier email kept without marks, and Outlook’s header block', () => {
    expect(shape(TITAN)).toEqual(['Hello,\nYes, go on.\nAda', expect.objectContaining({ body: 'Thank you for writing.\nPrint Shop' })]);
    expect(shape(OUTLOOK)).toEqual([
      'Hello,\n\nWrite to desk@example.com.',
      expect.objectContaining({ head: expect.stringContaining('Subject: A question'), body: expect.stringContaining('Which papers do you need?') }),
    ]);
  });

  it.each([
    'Ada Yılmaz <ada@example.com>, 30 Ara 2026 Çar, 15:36\ntarihinde şunu yazdı:\n\n> Merhaba',
    'Ada Yılmaz <ada@example.com>, 30 Ara 2026 Çar,\n15:36 tarihinde şunu yazdı:\n\n> Merhaba',
    'Ada Yılmaz <ada@example.com> şunları yazdı (30 Ara 2026 15:36):\nMerhaba',
    'Kimden: Ada <ada@example.com>\nGönderim Tarihi: 30 Aralık 2026 Çarşamba 15:36\nKime: Desk\nKonu: Fiyat\nMerhaba',
    'On Wed, Dec 30, 2026 at 4:11 PM Ada <ada@example.com\n> wrote:\n\nMerhaba',
    '-----Original Message-----\nFrom: Ada\nSent: Monday\nTo: Desk\nSubject: Price\n\nMerhaba',
  ])('knows where the earlier email starts: %s', (earlier) => {
    expect(shape(`Tamam\n\n${earlier}`)).toEqual(['Tamam', expect.objectContaining({ body: expect.stringMatching(/^\s*Merhaba$/), folded: true })]);
  });

  it('keeps the writer’s own lines apart, and their own ">" lines and sentences in sight', () => {
    const flat = 'Merhaba, yüz adet tabela için fiyat almak istiyorum, teşekkürler.\nTeslimat süresi ne kadar?';
    expect(shape(flat)).toEqual([flat]);
    for (const body of ['Fiyat alabilir miyim?\n> 500 adet\n> 1000 adet', 'Merhaba,\n\nSaat 10:30 için şunu demiştiniz:\n> Kapalıyız']) {
      const { container, unmount } = render(<MessageText message={message(body)} />);
      expect(screen.queryByRole('button')).toBeNull();
      expect(container).toHaveTextContent(/1000 adet|demiştiniz:Kapalıyız/);
      unmount();
    }
  });

  it('keeps a short quote in sight when the answer is written under it', () => {
    const { container } = render(<MessageText message={message('> Which day?\n\nMonday.\n\n> What time?\n\nAt ten.')} />);
    expect(container).toHaveTextContent('Which day?Monday.What time?At ten.');
    expect(screen.queryByRole('button')).toBeNull();
  });

  it('never folds what is not history: a forwarded email, a quote alone, plain sentences', () => {
    for (const [body, subject] of [
      ['See below\n\nFrom: B <b@example.com>\nSent: Monday\nTo: Ada\nSubject: Offer\n\nThe offer', 'FW: Offer'],
      ['See below\n\nFrom: B <b@example.com>\nSent: Monday\nTo: Ada\nSubject: Offer\n\nThe offer', '[EXTERNAL] FW: Offer'],
      ['Bakın\n\nİletilen ileti başlangıcı:\n\nKimden: B <b@example.com>\nTarih: 30 Aralık 2026\nKime: Ada\nKonu: Teklif\n\nTeklif', 'Teklif'],
      ['See below\n\n---------- Forwarded message ---------\nFrom: B <b@example.com>\nDate: Mon\nSubject: Offer\nTo: <a@example.com>\n\nThe offer', 'Offer'],
      ['On Mon, Dec 28, 2026 at 10:00 AM Ada <ada@example.com> wrote:\n> Hello', 'Re: Hi'],
      ['Our hours are:\nMonday 10:00\nFrom: the station, walk.\nThis is what she wrote:\nnothing', 'Hi'],
      ['The trip:\nFrom: Ankara\nDate: Monday\nTo: Rome\nTwo people', 'Hi'],
    ] as const) expect(readMail(body, subject)).toEqual([{ kind: 'text', text: body }]);
  });

  it('leaves an email not gone yet and a chat message exactly as written', () => {
    const body = 'Yes\n\nOn Mon, Dec 28, 2026 at 10:00 AM Ada <ada@example.com> wrote:\n> Hello';
    for (const over of [{ held: 'o-1' }, { status: 'queued' as const }, { mail: null }]) {
      const { container, unmount } = render(<MessageText message={message(body, over)} />);
      expect(container.textContent).toBe(body);
      unmount();
    }
  });
});
