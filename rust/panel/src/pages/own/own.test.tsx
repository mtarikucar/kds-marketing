import { describe, expect, it } from 'vitest';
import { act, fireEvent, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import type { ModulesOut } from '@/api/modules';
import type { OwnCodeOut, OwnCodeState, OwnProposal } from '@/api/ownCode';
import { me } from '@/test/fixtures';
import { legacyModules } from '@/test/modules';
import { mockFetch, renderAt, withStatus } from '@/test/render';

const AT = '2026-12-27T10:00:00Z';
const calendar = { key: 'teslim', title: 'Teslim takvimi', about: 'Hangi iş ne zaman', place: 'calls', screens: [{ name: 'liste', title: 'Teslim günleri' }] };
const deposits = { key: 'kapora', title: 'Kapora', about: 'Gelen kaporalar', place: null, screens: [{ name: 'ozet', title: 'Kapora özeti' }] };
const alert = { module: 'teslim', watch: 'geciken', key: 'a', title: 'A işi yarın teslim edilecek', detail: '', open: null, at: AT };
const own: OwnCodeOut = { modules: [calendar], alerts: [], closed: [], stopped: [] };
const proposal: OwnProposal = {
  id: 7, at: AT, by: 'Sahip adına ajan', module: 'kapora', closes: false, from: null, title: 'Kapora takibi eklensin', reason: 'Kaporası gelmeyenler görünmüyor.',
  report: { ok: true, title: 'Kapora', place: 'calls', steps: [{ step: 'Bütün testler', ok: true, detail: '4 test geçti' }], changes: ['Yeni ekran: Kaporalar', 'New record type it handles by itself: sale'], warnings: ['Bir kayıt boş kaldı'], reads: [], writes: [], screens: [{ name: 'liste', title: 'Kaporalar' }], does: ['Her sabah gelmeyenleri sayar'] },
  status: 'waiting', decided_at: null, decided_by: null, note: null,
  touches: [{ tool: 'jeeta_calls_list', module: 'calls', reach: 'read' }, { tool: 'jeeta_calls_queue_add', module: 'calls', reach: 'write' }, { tool: 'jeeta_inbox_reply', module: 'inbox', reach: 'contact' }],
};
const state: OwnCodeState = {
  may_decide: true, version: 3, modules: [{ ...calendar, functions: [{ name: 'ekle', about: 'Teslim günü yazar' }], does: [] }], removed: [], stopped: {}, waiting: [proposal], decided: [],
  versions: [{ n: 3, at: AT, by: 'Sahip', title: 'Teslim takvimi', reason: '' }, { n: 2, at: AT, by: 'Sahip', title: 'İlk ekran', reason: '' }], faults: [], records: [],
};
const answers = { 'GET /api/auth/me': me, 'GET /api/code': own, 'GET /api/code/state': state };
const waitingOwn = { name: /suggested/ };

/** The registry with `key` standing in it as a module written for the business. */
function withOwn(key: string, name: string): ModulesOut {
  const [first] = legacyModules.modules;
  return { ...legacyModules, modules: [...legacyModules.modules, { ...first, installed: true, required: false, blueprint: { ...first.blueprint, id: key, name, builtin: false, requirements: [], workflow: [] } }] };
}
const frameOf = (title: string) => screen.findByTitle<HTMLIFrameElement>(title, { selector: 'iframe' } as never);

describe('without modules of its own', () => {
  it.each([['the call fails', {}], ['there is none', { 'GET /api/code': { modules: [], alerts: [], closed: [] }, 'GET /api/code/state': { ...state, version: 0, modules: [], waiting: [], versions: [] } }]])('shows nothing of them when %s', async (_, extra) => {
    const calls = mockFetch({ 'GET /api/auth/me': me, ...extra });
    renderAt('/calls');
    const sidebar = await screen.findByTestId('sidebar');
    expect(await within(sidebar).findByRole('link', { name: 'Calls' })).toBeInTheDocument();
    await waitFor(() => expect(calls.some((c) => c.path === '/api/code/state')).toBe(true));
    expect(within(sidebar).queryByRole('link', waitingOwn)).toBeNull();
    expect(screen.queryByRole('group', { name: 'Views' })).toBeNull();
  });
});

describe('a proposal', () => {
  it('tells what it does and sends the owner’s yes', async () => {
    const user = userEvent.setup();
    const calls = mockFetch({ ...answers, 'POST /api/code/proposals/7/decision': { ...proposal, status: 'live' } });
    renderAt('/own-modules');
    const card = within(await screen.findByTestId('proposal-7'));
    for (const said of [proposal.reason, 'Bir kayıt boş kaldı', 'Her sabah gelmeyenleri sayar', 'Yeni ekran: Kaporalar']) expect(card.getByText(said)).toBeInTheDocument();
    expect(card.getByText('New record type it handles by itself: Sale')).toBeInTheDocument();
    // Each module once, by the most the proposal may do there.
    expect(await card.findByText('Calls: makes changes')).toBeInTheDocument();
    expect(card.queryByText('Aramalar: okur')).toBeNull();
    expect(card.getByText(/: may reach customers/)).toBeInTheDocument();
    expect(await within(screen.getByTestId('sidebar')).findByRole('link', { name: /^Store/ })).toHaveTextContent('1 to answer');
    await user.click(card.getByRole('button', { name: 'Yes' }));
    await waitFor(() => expect(calls.find((c) => c.method === 'POST')?.body).toEqual({ yes: true, why: '' }));
    expect(await screen.findAllByText('In use')).not.toHaveLength(0);
  });

  it('asks why before a no', async () => {
    const user = userEvent.setup();
    const calls = mockFetch({ ...answers, 'POST /api/code/proposals/7/decision': { ...proposal, status: 'refused' } });
    renderAt('/own-modules');
    const card = within(await screen.findByTestId('proposal-7'));
    await user.click(card.getByRole('button', { name: 'No' }));
    expect(calls.some((c) => c.method === 'POST')).toBe(false);
    await user.type(card.getByRole('textbox'), 'Kapora almıyoruz');
    await user.click(card.getByRole('button', { name: 'Say no' }));
    await waitFor(() => expect(calls.find((c) => c.method === 'POST')?.body).toEqual({ yes: false, why: 'Kapora almıyoruz' }));
  });

  it('is looked at by who is not the owner, without the answer or the undo', async () => {
    mockFetch({ ...answers, 'GET /api/code/state': { ...state, may_decide: false } });
    renderAt('/own-modules');
    const card = within(await screen.findByTestId('proposal-7'));
    expect(card.getByRole('button', { name: 'Try it first' })).toBeInTheDocument();
    expect(card.queryByRole('button', { name: 'Yes' })).toBeNull();
    expect(card.queryByRole('button', { name: 'No' })).toBeNull();
    expect(screen.queryByRole('button', { name: 'Undo' })).toBeNull();
  });

  it('is not asked for by who may not manage the modules', async () => {
    const membership = me.memberships[0];
    const calls = mockFetch({ ...answers, 'GET /api/auth/me': { ...me, memberships: [{ ...membership, permissions: ['workspace.read'] }] } });
    renderAt('/calls');
    expect(await screen.findByRole('button', { name: 'Teslim günleri' })).toBeInTheDocument();
    expect(calls.some((c) => c.path === '/api/code/state')).toBe(false);
    expect(within(screen.getByTestId('sidebar')).queryByRole('link', waitingOwn)).toBeNull();
  });

  it('names the business that offers it', async () => {
    mockFetch({ ...answers, 'GET /api/code/state': { ...state, waiting: [{ ...proposal, from: { offer: 'x', version: 2, seller: 'Deniz Atölyesi' } }] } });
    renderAt('/own-modules');
    expect(await screen.findByText(/Offered by Deniz Atölyesi/)).toBeInTheDocument();
  });

  it('is tried over its own copy, and says what it left undone', async () => {
    const user = userEvent.setup();
    const calls = mockFetch({
      ...answers, 'GET /api/code/modules/kapora/screens/liste': { title: 'Kaporalar', html: '<p>deneme</p>' },
      'POST /api/code/modules/kapora/functions/ekle': { result: 1, done: [], would: [{ tool: 'jeeta_calls_queue_add', args: {} }] },
    });
    renderAt('/own-modules');
    await user.click(within(await screen.findByTestId('proposal-7')).getByRole('button', { name: 'Try it first' }));
    const inside = (await frameOf('Kaporalar')).contentWindow!;
    expect(calls.find((c) => c.path.endsWith('/screens/liste'))?.search).toBe('?proposal=7');
    await act(async () => { window.dispatchEvent(new MessageEvent('message', { source: inside, data: { id: 1, fn: 'ekle', input: { ad: 'a' } } })); });
    await waitFor(() => expect(calls.find((c) => c.method === 'POST')?.body).toEqual({ input: { ad: 'a' }, proposal: 7 }));
    expect(await screen.findByText('Not done in a trial: Calls')).toBeInTheDocument();
  });
});

describe('what runs', () => {
  it('says why Jeeta stopped a module', async () => {
    mockFetch({ ...answers, 'GET /api/code/state': { ...state, stopped: { teslim: 'It reads too much' } } });
    renderAt('/own-modules');
    expect(await screen.findByRole('heading', { name: 'Stopped by Jeeta' })).toBeInTheDocument();
    expect(screen.getByText('It reads too much')).toBeInTheDocument();
    expect(screen.queryByRole('heading', { name: 'In use' })).not.toBeInTheDocument();
  });

  it('does not count one that was removed', async () => {
    mockFetch({ ...answers, 'GET /api/code/state': { ...state, removed: ['teslim'] } });
    renderAt('/own-modules');
    const heading = await screen.findByRole('heading', { name: 'Removed' });
    expect(within(heading.closest('section')!).getByText('Teslim takvimi')).toBeInTheDocument();
    expect(screen.queryByRole('heading', { name: 'In use' })).toBeNull();
  });
});

describe('what ran before', () => {
  it('takes back only the current version, once confirmed', async () => {
    const user = userEvent.setup();
    const calls = mockFetch({ ...answers, 'POST /api/code/versions/3/undo': { ...state, version: 4 } });
    renderAt('/own-modules');
    await user.click(await screen.findByRole('button', { name: 'Undo' }));
    const dialog = within(await screen.findByRole('dialog'));
    expect(dialog.getByText(/before “Teslim takvimi”/)).toBeInTheDocument();
    expect(calls.some((c) => c.method === 'POST')).toBe(false);
    await user.click(dialog.getByRole('button', { name: 'Undo' }));
    await waitFor(() => expect(calls.some((c) => c.method === 'POST' && c.path === '/api/code/versions/3/undo')).toBe(true));
  });

  it('says why one was refused, where one failed and what a module could not do', async () => {
    const failed = { ...proposal, id: 5, title: 'İkinci attempts', status: 'failed' as const, report: { ...proposal.report, ok: false, steps: [{ step: 'Testler', ok: false, detail: 'Toplam yanlış' }] } };
    mockFetch({ ...answers, 'GET /api/code/state': {
      ...state, waiting: [], decided: [{ ...proposal, status: 'refused', note: 'Not needed', decided_at: AT, decided_by: 'Sahip' }, failed, { ...proposal, id: 4, status: 'live', title: 'Already in the history' }],
      faults: [{ module: 'teslim', what: 'ekle', error: 'Gün boş\nat functions.ekle:3', times: 3, at: AT }],
    } });
    renderAt('/own-modules');
    expect(await screen.findByText('Refused: Not needed')).toBeInTheDocument();
    expect(screen.getByText('Did not pass its trial: Toplam yanlış')).toBeInTheDocument();
    expect(screen.queryByText('Already in the history')).toBeNull();
    expect(screen.getByText('Teslim takvimi: Teslim günü yazar')).toBeInTheDocument();
    // Where in the code is for the agent.
    expect(screen.getByText('Gün boş')).toBeInTheDocument();
    expect(screen.getByText('3 times')).toBeInTheDocument();
  });
});

describe('a screen of a module', () => {
  const opened = {
    ...answers, 'GET /api/code/modules/teslim/screens/liste': { title: 'Teslim günleri', html: '<p>merhaba</p>' },
    'POST /api/code/modules/teslim/functions/ekle': withStatus(422, { code: 'VALIDATION', message: 'gun: gerekli', details: { own_code: true } }),
  };

  it('is a further tab of the page it joins', async () => {
    const user = userEvent.setup();
    mockFetch(opened);
    renderAt('/calls');
    await user.click(await screen.findByRole('button', { name: 'Teslim günleri' }));
    const frame = await frameOf('Teslim günleri');
    // Without allow-same-origin the code in it has no access to the panel or its cookie.
    expect(frame.getAttribute('sandbox')).toBe('allow-scripts');
    expect(frame.getAttribute('srcdoc')).toContain("default-src 'none'");
    expect(frame.getAttribute('srcdoc')).toContain('<p>merhaba</p>');
  });

  it('runs only what its own frame asks, and answers with the module’s refusal', async () => {
    const calls = mockFetch(opened);
    renderAt('/calls?gorunum=teslim.liste');
    const inside = (await frameOf('Teslim günleri')).contentWindow!;
    const heard: unknown[] = [];
    inside.postMessage = ((m: unknown) => { heard.push(m); }) as typeof inside.postMessage;
    const say = (source: Window, data: unknown) => act(async () => { window.dispatchEvent(new MessageEvent('message', { source, data })); });
    await say(window, { id: 1, fn: 'ekle', input: {} });
    expect(calls.some((c) => c.method === 'POST')).toBe(false);
    await say(inside, { id: 2, fn: 'ekle', input: { ad: 'a' } });
    await waitFor(() => expect(heard).toEqual([{ id: 2, error: 'gun: gerekli' }]));
    expect(calls.find((c) => c.method === 'POST')?.body).toEqual({ input: { ad: 'a' } });
  });

  it('is closed once its code goes to another address', async () => {
    mockFetch(opened);
    renderAt('/calls?gorunum=teslim.liste');
    const frame = await frameOf('Teslim günleri');
    fireEvent.load(frame);
    fireEvent.load(frame);
    expect(await screen.findByText(/The screen was closed/)).toBeInTheDocument();
    expect(screen.queryByTitle('Teslim günleri', { selector: 'iframe' } as never)).toBeNull();
  });

  it('is what a module of its own opens on, reached from the menu', async () => {
    const user = userEvent.setup();
    mockFetch({ ...answers, 'GET /api/code': { ...own, modules: [deposits] }, 'GET /api/workspace/modules': withOwn('kapora', 'Deposit'), 'GET /api/code/modules/kapora/screens/ozet': { title: 'Kapora özeti', html: '<p>özet</p>' } });
    renderAt('/budget');
    const sidebar = within(await screen.findByTestId('sidebar'));
    await user.click(await sidebar.findByRole('button', { name: /^All/ }));
    await user.click(sidebar.getByRole('link', { name: /^Deposit/ }));
    expect(await frameOf('Kapora özeti')).toBeInTheDocument();
  });
});

describe('what the modules call for', () => {
  it('is on the page they join and counted at its menu entry', async () => {
    mockFetch({ ...answers, 'GET /api/code': { ...own, alerts: [alert, { ...alert, key: 'b', title: 'B işi gecikti', open: '/inbox/b' }, { ...alert, key: 'c', title: 'C işi', open: '//evil.example' }] } });
    renderAt('/calls');
    expect(await screen.findByRole('link', { name: /B işi gecikti/ })).toHaveAttribute('href', '/inbox/b');
    for (const name of [/A işi yarın/, /C işi/]) expect(screen.getByRole('link', { name })).toHaveAttribute('href', '/calls?gorunum=teslim.liste');
    expect(within(screen.getByTestId('sidebar')).getByRole('img', { name: '3 alerts' })).toBeInTheDocument();
    // Where it leads, it is only read.
    await userEvent.setup().click(screen.getByRole('link', { name: /A işi yarın/ }));
    await waitFor(() => expect(screen.queryByRole('link', { name: /A işi yarın/ })).toBeNull());
    expect(screen.getByText(/A işi yarın/)).toBeInTheDocument();
  });

  it('gives the records of a module from the store, also of one that is gone', async () => {
    const [here, gone] = ['11111111-1111-4111-8111-111111111111', '22222222-2222-4222-8222-222222222222'];
    const page = (rows: unknown[], next: number | null) => ({ tables: [{ name: 'defter_not', rows: 2 }], rows, next });
    mockFetch({ ...answers,
      'GET /api/code/state': { ...state, records: [{ offer_id: here, title: 'Notebook', deleted_at: null }, { offer_id: gone, title: 'Old notes', deleted_at: AT }] },
      [`GET /api/code/records/${gone}`]: page([], null),
      [`GET /api/code/records/${gone}?table=defter_not&after=0&limit=1000`]: page([{ no: 1 }], 1),
      [`GET /api/code/records/${gone}?table=defter_not&after=1&limit=1000`]: page([{ no: 2 }], null),
    });
    let saved: Blob | undefined;
    Object.assign(URL, { createObjectURL: (b: Blob) => { saved = b; return 'blob:x'; }, revokeObjectURL: () => undefined });
    const user = userEvent.setup();
    renderAt('/own-modules');
    expect(await screen.findByText('Notebook')).toBeInTheDocument();
    expect(screen.getByText(/^Not in use\. Deleted on /)).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'Download: Old notes' }));
    await waitFor(() => expect(saved).toBeDefined());
    const text = await new Promise<string>((done) => { const r = new FileReader(); r.onload = () => done(String(r.result)); r.readAsText(saved!); });
    expect(JSON.parse(text)).toEqual({ defter_not: [{ no: 1 }, { no: 2 }] });
  });
});
