import { describe, expect, it } from 'vitest';
import { act, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import type { DirectorPageOut, OwnModulesOut } from '@/api/director';
import tr from '@/i18n/tr.json';
import { me } from '@/test/fixtures';
import { mockFetch, renderAt, withStatus } from '@/test/render';

const calendar = { key: 'teslim', title: 'Teslim takvimi', about: 'Hangi iş ne zaman', place: 'calls', screens: [{ name: 'liste', title: 'Teslim günleri' }] };
const own: OwnModulesOut = { local: true, modules: [calendar], gone: [] };
const page: DirectorPageOut = {
  may_decide: true, map: [], map_first: [], map_at: null, modules: [calendar], learned: [{ topic: 'Nasıl kazanıyor', text: 'Kapora alınca başlar', at: '2026-12-27T10:00:00Z' }],
  versions: [{ n: 3, at: '2026-12-27T10:00:00Z', by: 'Sahip', title: 'Teslim takvimi', reason: '' }],
  waiting: [{
    id: 7, at: '2026-12-27T10:00:00Z', kind: 'module', title: 'Kapora takibi eklensin', reason: 'Kaporası gelmeyenler görünmüyor.', module: 'kapora', payload: null,
    report: { ok: true, place: 'calls', steps: [{ step: 'Bütün testler', ok: true, detail: '4 test geçti' }], changes: [], warnings: [], screens: [['liste', 'Kaporalar']] },
    touches: [{ tool: 'jeeta_calls_list', module: 'calls', write: false }],
  }],
  decided: [], talk: [], owes: false, noticed: 0, visited: null, open: true, busy: '',
};
const answers = { 'GET /api/auth/me': me, 'GET /api/director/modules': own, 'GET /api/director': page };

describe('the operations director', () => {
  it('shows nothing of itself on a server without one', async () => {
    mockFetch({ 'GET /api/auth/me': me });
    renderAt('/budget');
    const sidebar = await screen.findByTestId('sidebar');
    expect(await within(sidebar).findByRole('link', { name: tr.nav.knowledge })).toBeInTheDocument();
    expect(within(sidebar).queryByText('Operasyon direktörü')).toBeNull();
    expect(within(sidebar).queryByText('Yerel kopya')).toBeNull();
  });

  it('puts what waits before the owner and sends the yes', async () => {
    const user = userEvent.setup();
    const calls = mockFetch({ ...answers, 'POST /api/director/requests/7': { status: 'live' } });
    renderAt('/director');
    const card = await screen.findByTestId('proposal-7');
    expect(within(card).getByText('Kaporası gelmeyenler görünmüyor.')).toBeInTheDocument();
    expect(within(card).getByText('Aramalar: okur')).toBeInTheDocument();
    expect(await screen.findAllByText('Yerel kopya')).not.toHaveLength(0);
    await user.click(within(card).getByRole('button', { name: 'Evet' }));
    await waitFor(() => expect(calls.find((c) => c.method === 'POST')?.body).toEqual({ yes: true, why: '' }));
  });

  it('shows how the business runs and what a step lacks', async () => {
    const user = userEvent.setup();
    const step = (key: string, title: string, state: 'covered' | 'missing' | 'partial', gap = '') => ({ key, title, how: `${title} elle`, state, count: null, gap });
    mockFetch({ ...answers, 'GET /api/director': {
      ...page, map_first: ['teslim', 'kapora'], map_at: page.waiting[0].at, waiting: [{ ...page.waiting[0], step: 'kapora' }, { ...page.waiting[0], id: 8, title: 'Teslim günü', step: 'teslim' }],
      map: [step('mesaj', 'İlk mesaj', 'covered'), step('kapora', 'Kapora', 'missing', 'Kimse yazmıyor'), step('teslim', 'Teslim', 'partial', 'Tarihi defterde')],
    } });
    renderAt('/director');
    // What hurts most comes first, on the map and among what waits.
    expect(await screen.findByText('Tarihi defterde')).toBeInTheDocument();
    expect(screen.getAllByTestId(/^proposal-/).map((c) => c.dataset.testid)).toEqual(['proposal-8', 'proposal-7']);
    expect(screen.getByText(/3 adımın 1 tanesi/)).toBeInTheDocument();
    expect(screen.getByRole('button', { name: /3.*TeslimÖnce bu/ })).toHaveAttribute('aria-pressed', 'true');
    await user.click(screen.getByRole('button', { name: /2.*Kapora/ }));
    expect(screen.getByText('Kimse yazmıyor')).toBeInTheDocument();
    expect(screen.getByRole('link', { name: 'Kapora takibi eklensin' })).toHaveAttribute('href', '#oneri-7');
    expect(screen.queryByText('Tarihi defterde')).toBeNull();
  });

  it('says what a second look found', async () => {
    const [one] = page.waiting;
    mockFetch({ ...answers, 'GET /api/director': { ...page, waiting: [one, { ...one, id: 8, faults: '' }, { ...one, id: 9, faults: '1. Bir kayıt iki kez sayılıyor' }] } });
    renderAt('/director');
    expect(within(await screen.findByTestId('proposal-7')).getByText('İkinci göz henüz bakmadı')).toBeInTheDocument();
    expect(within(screen.getByTestId('proposal-8')).getByText(/kusur bulmadı/)).toBeInTheDocument();
    expect(within(screen.getByTestId('proposal-9')).getByText('1. Bir kayıt iki kez sayılıyor')).toBeInTheDocument();
  });

  it('asks why before a no', async () => {
    const user = userEvent.setup();
    const calls = mockFetch({ ...answers, 'POST /api/director/requests/7': { status: 'refused' } });
    renderAt('/director');
    const card = await screen.findByTestId('proposal-7');
    await user.click(within(card).getByRole('button', { name: 'Hayır' }));
    expect(calls.some((c) => c.method === 'POST')).toBe(false);
    await user.type(within(card).getByRole('textbox'), 'Kapora almıyoruz');
    await user.click(within(card).getByRole('button', { name: 'Hayır de' }));
    await waitFor(() => expect(calls.find((c) => c.method === 'POST')?.body).toEqual({ yes: false, why: 'Kapora almıyoruz' }));
  });

  it('is written to at any moment, and says it is answering', async () => {
    const user = userEvent.setup();
    const calls = mockFetch({
      ...answers, 'POST /api/director/talk': {},
      'GET /api/director': { ...page, owes: true, talk: [{ id: 1, at: '2026-12-27T10:00:00Z', by: '', mine: true, text: '**İki müşteri** iade bekliyor' }, { id: 2, at: '2026-12-27T10:01:00Z', by: 'Sahip', mine: false, text: 'Hangileri?' }] },
    });
    renderAt('/director');
    const talk = await screen.findByRole('log');
    expect(within(talk).getByText('İki müşteri').tagName).toBe('STRONG');
    expect(within(talk).getByText('Cevap yazıyor')).toBeInTheDocument();
    await user.type(screen.getByRole('textbox', { name: 'Sor ya da iste' }), 'Bugün ne var?{Enter}');
    await waitFor(() => expect(calls.find((c) => c.method === 'POST')?.body).toEqual({ text: 'Bugün ne var?' }));
  });

  it('shows what the modules call the owner for, and marks what was said as seen', async () => {
    const calls = mockFetch({ ...answers, 'POST /api/director/seen': {}, 'GET /api/director': {
      ...page, unread: 1, alerts: [{ module: 'teslim', watch: 'geciken', key: 'a', title: 'A işi yarın teslim edilecek', detail: '', at: '2026-12-27T10:00:00Z' },
        { module: 'teslim', watch: 'geciken', key: 'b', title: 'B işi gecikti', detail: '', open: '/inbox/b', at: '2026-12-27T10:00:00Z' }],
    } });
    renderAt('/director');
    expect(await screen.findByRole('link', { name: /B işi gecikti/ })).toHaveAttribute('href', '/inbox/b');
    expect(await screen.findByRole('link', { name: /A işi yarın teslim edilecek/ })).toHaveAttribute('href', expect.stringContaining('gorunum=teslim.liste'));
    // One proposal, two calls, one message.
    expect(within(screen.getByTestId('sidebar')).getByRole('link', { name: /Operasyon direktörü/ })).toHaveTextContent('4');
    await waitFor(() => expect(calls.some((c) => c.method === 'POST' && c.path?.includes('/seen'))).toBe(true));
  });

  it('leaves the answer to the owner', async () => {
    mockFetch({ ...answers, 'GET /api/director': { ...page, may_decide: false } });
    renderAt('/director');
    const card = await screen.findByTestId('proposal-7');
    expect(within(card).queryByRole('button', { name: 'Evet' })).toBeNull();
  });
});

describe('a module’s added screen', () => {
  const opened = {
    ...answers,
    'GET /api/director/screen': { title: 'Teslim günleri', html: '<p>merhaba</p>' },
    'POST /api/director/run': withStatus(422, { code: 'VALIDATION', message: 'girdi.gun: gerekli', details: { director: true } }),
  };

  it('is a further tab of the module’s own page', async () => {
    const user = userEvent.setup();
    mockFetch(opened);
    renderAt('/calls');
    await user.click(await screen.findByRole('button', { name: 'Teslim günleri' }));
    const frame = await screen.findByTitle<HTMLIFrameElement>('Teslim günleri', { selector: 'iframe' } as never);
    // Without allow-same-origin the code in it has no access to the panel or its cookie.
    expect(frame.getAttribute('sandbox')).toBe('allow-scripts');
    expect(frame.getAttribute('srcdoc')).toContain("default-src 'none'");
    expect(frame.getAttribute('srcdoc')).toContain('<p>merhaba</p>');
  });

  it('runs only what its own frame asks, and answers with the module’s refusal', async () => {
    const calls = mockFetch(opened);
    renderAt('/calls?gorunum=teslim.liste');
    const frame = await screen.findByTitle<HTMLIFrameElement>('Teslim günleri', { selector: 'iframe' } as never);
    const inside = frame.contentWindow!;
    const heard: unknown[] = [];
    inside.postMessage = ((m: unknown) => { heard.push(m); }) as typeof inside.postMessage;
    const say = (source: Window, data: unknown) => act(async () => { window.dispatchEvent(new MessageEvent('message', { source, data })); });
    await say(window, { id: 1, fn: 'ekle', input: {} });
    expect(calls.some((c) => c.method === 'POST')).toBe(false);
    await say(inside, { id: 2, fn: 'ekle', input: { ad: 'a' } });
    await waitFor(() => expect(heard).toEqual([{ id: 2, error: 'girdi.gun: gerekli' }]));
    expect(calls.find((c) => c.method === 'POST')?.body).toEqual({ module: 'teslim', name: 'ekle', input: { ad: 'a' } });
  });
});
