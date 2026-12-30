import { describe, expect, it } from 'vitest';
import { fireEvent, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import en from '@/i18n/en.json';
import type { PostRow, PostsOut } from '@/api/postsPage';
import type { MeOut, Permission } from '@/api/types';
import { me } from '@/test/fixtures';
import { emptyKnowledge } from '@/test/knowledge';
import { mockFetch, renderAt, withStatus, type FetchCall, type FetchRoutes } from '@/test/render';
import { withIdeas } from '@/test/modules';
import {
  ahead,
  ago,
  detailOf,
  INSTAGRAM,
  postRow,
  postsAnswers,
  postsOut,
  setViewport,
  TIKTOK,
  wait,
  wakes,
} from '@/test/postsPage';

// Paylaşımlar (design 2026-11-19 §2, §8.3): rows of every kind and status, the chips, the panel,
// every wait's sentence and action, the dialogs, the brake, the composer, the special days, every
// state of §2.10 and the permission variants — all over mocked answers of the §3 read.

const P = en.postsPage;
const panel = () => screen.findByRole('complementary', { name: P.panel.label });
/** The panel's block of the version `id`, once the panel shows it. */
const block = async (id: string) => waitFor(async () => {
  const el = (await panel()).querySelector<HTMLElement>(`[data-version="${id}"]`);
  if (!el) throw new Error(`no block ${id}`);
  return el;
});
const sent = (calls: FetchCall[], method: string, path: string) => calls.find((c) => c.method === method && c.path === path);
const withPermissions = (permissions: Permission[], role = 'owner'): MeOut => ({
  ...me,
  memberships: [{ ...me.memberships[0], role_key: role, permissions }],
});


/** The page at `path` on a desk, with `data` as the read and `extra` answers. */
function open(path = '/posts', data: PostsOut = postsOut(), extra: FetchRoutes = {}) {
  setViewport('desk');
  // "Ne paylaşalım?" and the special days are Fikir ve kampanya's (owner request 2026-12-11).
  const ideas = path.startsWith('/ideas') || path.includes('section=days') ? { 'GET /api/workspace/modules': withIdeas, 'GET /api/flow/modules/ideas/records': { module_id: 'ideas', view: 'produced', records: [] } } : {};
  const calls = mockFetch(postsAnswers(data, { ...ideas, ...extra }));
  const view = renderAt(path);
  return { calls, ...view };
}

describe('the chips', () => {
  it('falls back to Tümü when the chosen stage has nothing left', async () => {
    const { router } = open('/content?f=gorsel', postsOut({ counts: { all: 3, you: 1, stages: { onay: 3 } } }));
    await waitFor(() => expect(router.state.location.search).toBe(''));
    expect(router.state.historyAction).toBe('REPLACE');
  });

});

describe('the panel', () => {
  it('shows the picture, title, channel and time, status, the text, the details and the AI note; no tabs, no steps', async () => {
    open('/social?slot=s-tiktok');
    const p = await panel();
    expect(await within(p).findByRole('heading', { name: 'Çarkta bir kupanın doğuşu' })).toBeInTheDocument();
    // Its own block among the content's posts: platform, account, status, the wait's sentence.
    const own = p.querySelector<HTMLElement>('[data-version="slot:s-tiktok"]')!;
    expect(own).toHaveAttribute('aria-current', 'true');
    expect(within(own).getByText(P.waits.posting_screen.status)).toBeInTheDocument();
    // It says what is asked (his approval on TikTok's screen) and when it then goes out by itself.
    expect(within(own).getByTestId('wait-sentence')).toHaveTextContent(/^Approve this post on TikTok's screen\. Once approved, it posts by itself: .+ \d\d:\d\d\.$/);
    expect(await within(p).findByText(/Atölyemizde elde şekillendirildi/)).toBeInTheDocument();
    expect(within(own).getByText('TikTok')).toBeInTheDocument();
    expect(within(own).getByText('alfaatolye')).toBeInTheDocument();
    expect(within(p).getByText('Video · 8 s · General')).toBeInTheDocument();
    expect(within(p).getByText(P.panel.ai)).toBeInTheDocument();
    expect(screen.queryByRole('tab')).not.toBeInTheDocument();
    expect(within(p).queryByText(P.stages.hazirlik)).not.toBeInTheDocument();
  });

  it('labels the owner’s request before delivery and gives the sub-state', async () => {
    open('/content?content=area-3');
    const p = await panel();
    expect(await within(p).findByText(P.panel.request)).toBeInTheDocument();
    expect(within(p).getByText('An agent is working on it · Text')).toBeInTheDocument();
  });

  it('lists the other posts of the content and selects one', async () => {
    const user = userEvent.setup();
    const { router } = open('/social?slot=s-approve');
    const p = await panel();
    const versions = await within(p).findByRole('list', { name: P.panel.versions });
    const blocks = within(versions).getAllByRole('listitem');
    expect(blocks.map((b) => b.getAttribute('data-version'))).toEqual(['slot:s-approve', 'slot:s-tiktok', 'slot:s-live']);
    const heads = blocks.slice(1).map((b) => within(b).getAllByRole('button')[0]);
    expect(heads.map((b) => b.getAttribute('aria-label'))).toEqual([expect.stringMatching(/^TikTok · /), expect.stringMatching(/^Instagram · /)]);
    await user.click(heads[0]);
    await waitFor(() => expect(router.state.location.search).toBe('?slot=s-tiktok'));
  });

  it('shows a published post’s time and link', async () => {
    open('/social?slot=s-live');
    const p = await panel();
    expect(await within(p).findByText(/^Published · /)).toBeInTheDocument();
    expect(within(p).getByRole('link', { name: P.panel.openPost })).toHaveAttribute('href', 'https://instagram.example/p/1');
  });

  it('says when the row is gone, and closes it', async () => {
    const user = userEvent.setup();
    const { router } = open('/social?slot=gone', postsOut(), { 'GET /api/content/posts/slot%3Agone': withStatus(404, { code: 'NOT_FOUND', message: 'no', details: {} }) });
    const p = await panel();
    expect(await within(p).findByText(P.panel.gone)).toBeInTheDocument();
    await user.click(within(p).getByRole('button', { name: P.panel.close }));
    await waitFor(() => expect(router.state.location.search).toBe(''));
  });

  it('says a named row it could not read, never a made-up one, and reads it again', async () => {
    const user = userEvent.setup();
    const path = '/api/content/posts/slot%3Abroken';
    const { calls } = open('/social?slot=broken', postsOut(), { [`GET ${path}`]: withStatus(500, { code: 'INTERNAL', message: 'down', details: {} }) });
    const p = await panel();
    expect(await within(p).findByText(P.panel.loadError)).toBeInTheDocument();
    expect(within(p).queryByText(P.status.published)).not.toBeInTheDocument();
    expect(within(p).queryByRole('heading')).not.toBeInTheDocument();
    const before = calls.filter((c) => c.path === path).length;
    await user.click(within(p).getByRole('button', { name: en.common.retry }));
    await waitFor(() => expect(calls.filter((c) => c.path === path).length).toBeGreaterThan(before));
  });

  it('says a listed row whose text could not be read', async () => {
    open('/social?slot=s-live', postsOut(), { 'GET /api/content/posts/slot%3As-live': withStatus(500, { code: 'INTERNAL', message: 'down', details: {} }) });
    const p = await panel();
    expect(await within(p).findByRole('heading', { name: 'Mavi sır serisi' })).toBeInTheDocument();
    expect(await within(p).findByText(P.panel.loadError)).toBeInTheDocument();
    expect(within(p).getByRole('button', { name: en.common.retry })).toBeInTheDocument();
  });

  it('says a row no list holds any more is gone', async () => {
    const archived = postRow('content:area-old', { title: 'Eski piece', kind: 'content', area_id: 'area-old', status: 'preparing' });
    open('/content?content=area-old', postsOut(), { 'GET /api/content/posts/content%3Aarea-old': detailOf(archived, { listed: false }) });
    expect(await within(await panel()).findByText(P.panel.gone)).toBeInTheDocument();
  });
});

/** A row with the wait `code` and the actions that wait offers. */
function waiting(code: Parameters<typeof wait>[0], facts: Parameters<typeof wait>[1], actions: PostRow['actions'], patch: Partial<PostRow> = {}) {
  return postRow('slot:w1', { title: 'Bekleyen satır', status: 'waiting_you', waits: [wait(code, facts)], actions, ...patch });
}

describe('every wait, its sentence and its action', () => {
  const W = P.waits;
  it.each([
    ['approval', waiting('approval', {}, { approve: { slot_id: 'w1', expected_revision: 7 } }), W.approval.sentence, P.actions.approve, ['POST', '/api/studio/approvals', { target: { slot: 'w1' }, expected_revision: 7 }]],
    ['tiktok_draft', waiting('tiktok_draft', {}, { acknowledge: { slot_id: 'w1', expected_revision: 3 } }, { status: 'tiktok_draft', channel: TIKTOK }), W.tiktok_draft.sentence, P.actions.done, ['POST', '/api/content/posts/w1/dismiss', { expected_revision: 3 }]],
    ['account_paused', waiting('account_paused', { account: 'alfa.atolye' }, { resume_account: { capability_id: 'cap-ig', expected_revision: 9 } }), 'Posting is stopped on alfa.atolye.', P.actions.resume, ['POST', '/api/social/accounts/cap-ig/pause', { paused: false, expected_revision: 9 }]],
    ['files_permission', waiting('files_permission', { found: ['face', 'child'] }, { permit_files: [{ material_id: 'm7', expected_revision: 2 }] }), 'Your file shows a face, child; allow it to be posted.', P.actions.permit, ['PUT', '/api/studio/materials/m7/permission', undefined]],
    ['files_quality', waiting('files_quality', { finding: 'needs_crop', material_ids: ['m8'] }, { permit_files: [{ material_id: 'm8', expected_revision: 5 }] }), 'The agent found this file unfit to post: it needs cropping.', P.actions.useAnyway, ['PATCH', '/api/studio/materials/m8/tags', undefined]],
    ['need_photo dismissed', waiting('need_photo', { request: 'Raftaki kupaları çek' }, { dismiss: { kind: 'need', shoot_request_id: 'n9' } }, { kind: 'need' }), 'Raftaki kupaları çek', P.actions.notNeeded, ['POST', '/api/studio/shoot-requests/n9/resolve', { status: 'dismissed' }]],
    ['capture dismissed', waiting('capture', { request: 'Kupanın altını göster' }, { dismiss: { kind: 'capture', project_id: 'area-1', request_id: 'r1', expected_revision: 6 } }, { kind: 'content' }), 'The agent asks for a photo or video for this: “Kupanın altını göster”', P.actions.notNeeded, ['PATCH', '/api/studio/projects/area-1/requests/r1', { expected_revision: 6, status: 'dismissed' }]],
    ['delivery_held accepted', waiting('delivery_held', { finding: 'names_other_olay' }, { redo: { project_id: 'area-1', package_revision: 1 }, accept_held: { project_id: 'area-1', expected_revision: 4 } }, { kind: 'content' }), /^The agent prepared it three times but it did not pass the check: /, P.actions.acceptHeld, ['POST', '/api/content/areas/area-1/delivery/accept', { expected_revision: 4 }]],
  ] as const)('%s', async (_, row, sentence, action, [method, path, body]) => {
    const user = userEvent.setup();
    const { calls } = open('/social?slot=w1', postsOut({ rows: [row] }), {
      [`${method} ${path}`]: {},
      'GET /api/studio/materials/m7': { material: { id: 'm7', revision: 2, share: null } },
    });
    const p = await panel();
    expect(await within(p).findByTestId('wait-sentence')).toHaveTextContent(sentence);
    await user.click(within(p).getByRole('button', { name: action }));
    await waitFor(() => expect(sent(calls, method, path)).toBeDefined());
    if (body) expect(sent(calls, method, path)!.body).toEqual(body);
  });

  it('gives permission and quality at each file’s own revision', async () => {
    const user = userEvent.setup();
    const row = waiting('files_permission', { found: [] }, { permit_files: [{ material_id: 'm1', expected_revision: 2 }, { material_id: 'm2', expected_revision: 8 }] }, { kind: 'content' });
    const { calls } = open('/social?slot=w1', postsOut({ rows: [row] }), { 'PUT /api/studio/materials/m1/permission': {}, 'PUT /api/studio/materials/m2/permission': {} });
    const p = await panel();
    expect(await within(p).findByTestId('wait-sentence')).toHaveTextContent(P.waits.files_permission.unchecked);
    await user.click(within(p).getByRole('button', { name: P.actions.permit }));
    await waitFor(() => expect(calls.filter((c) => c.method === 'PUT').map((c) => [c.path, c.body])).toEqual([
      ['/api/studio/materials/m1/permission', { expected_revision: 2, permission: 'shareable' }],
      ['/api/studio/materials/m2/permission', { expected_revision: 8, permission: 'shareable' }],
    ]));
  });

  it('permits only the files of the wait shown, not those of its quality wait', async () => {
    const user = userEvent.setup();
    const row = postRow('content:area-7', {
      kind: 'content', area_id: 'area-7', status: 'waiting_you',
      waits: [wait('files_permission', { found: ['face'], material_ids: ['m1'] }), wait('files_quality', { finding: 'unusable', material_ids: ['m2'] })],
      actions: { permit_files: [{ material_id: 'm1', expected_revision: 2 }, { material_id: 'm2', expected_revision: 8 }] },
    });
    const { calls } = open('/content?content=area-7', postsOut({ rows: [row] }), { 'PUT /api/studio/materials/m1/permission': {} });
    await user.click(await within(await panel()).findByRole('button', { name: P.actions.permit }));
    await waitFor(() => expect(calls.filter((c) => c.method === 'PUT').map((c) => c.path)).toEqual(['/api/studio/materials/m1/permission']));
  });

  it('goes on without the file at the content’s revision the read gave', async () => {
    const user = userEvent.setup();
    const row = waiting('files_permission', { found: ['logo'], material_ids: ['m3'] }, {
      permit_files: [{ material_id: 'm3', expected_revision: 1 }],
      cancel: { kind: 'content', project_id: 'area-9', expected_revision: 12 },
    }, { kind: 'content', area_id: 'area-9' });
    const { calls } = open('/social?slot=w1', postsOut({ rows: [row] }), { 'POST /api/studio/projects/area-9/materials': {} });
    await user.click(await within(await panel()).findByRole('button', { name: P.actions.withoutFile }));
    await waitFor(() => expect(sent(calls, 'POST', '/api/studio/projects/area-9/materials')?.body).toEqual({ expected_revision: 12, add: [], remove: ['m3'] }));
    expect(sent(calls, 'GET', '/api/studio/projects/area-9')).toBeUndefined();
  });

  it('goes on without the file at the content’s revision read now', async () => {
    const user = userEvent.setup();
    const row = waiting('files_permission', { found: ['logo'] }, { permit_files: [{ material_id: 'm3', expected_revision: 1 }] }, { kind: 'content', area_id: 'area-9' });
    const { calls } = open('/social?slot=w1', postsOut({ rows: [row] }), {
      'GET /api/studio/projects/area-9': { project: { id: 'area-9', revision: 11 }, materials: [], productions: [], publications: [] },
      'POST /api/studio/projects/area-9/materials': {},
    });
    await user.click(await within(await panel()).findByRole('button', { name: P.actions.withoutFile }));
    await waitFor(() => expect(sent(calls, 'POST', '/api/studio/projects/area-9/materials')?.body).toEqual({ expected_revision: 11, add: [], remove: ['m3'] }));
  });

  it.each([
    ['no_account', P.waits.no_account.sentence],
    ['no_account_for_platform', 'Your TikTok account is not connected.'],
  ] as const)('%s opens Hesaplar', async (code, sentence) => {
    const user = userEvent.setup();
    const row = waiting(code, { kind: 'tiktok' }, { connect: true, redo: { project_id: 'area-1', package_revision: 1 } });
    const { router } = open('/social?slot=w1', postsOut({ rows: [row] }));
    const p = await panel();
    expect(await within(p).findByTestId('wait-sentence')).toHaveTextContent(sentence);
    await user.click(within(p).getByRole('button', { name: P.actions.connect }));
    await waitFor(() => expect(router.state.location.search).toBe('?slot=w1&accounts=1'));
    expect(await screen.findByRole('dialog', { name: P.accounts.title })).toBeInTheDocument();
  });

  it.each([
    ['account_unavailable', waiting('account_unavailable', { account: 'alfa.atolye' }, { reconnect: 'cap-ig' }), 'The alfa.atolye connection does not work right now.', P.actions.reconnect, '/connect?capability=cap-ig'],
    ['knowledge_empty', waiting('knowledge_empty', {}, {}), P.waits.knowledge_empty.sentence, P.actions.toKnowledge, '/knowledge'],
    ['no_agent', waiting('no_agent', {}, {}), P.waits.no_agent.sentence, P.actions.connectAgent, '/agents'],
  ] as const)('%s links to where it is fixed', async (_, row, sentence, label, href) => {
    open('/social?slot=w1', postsOut({ rows: [row] }));
    const p = await panel();
    expect(await within(p).findByTestId('wait-sentence')).toHaveTextContent(sentence);
    expect(within(p).getByRole('link', { name: label })).toHaveAttribute('href', href);
  });

  it.each([
    ['media', waiting('media', { kind: 'tiktok' }, { redo: { project_id: 'area-1', package_revision: 3 } }), 'TikTok does not take this file in this format (TikTok takes only video, for example).'],
    ['material_removed', waiting('material_removed', {}, { redo: { project_id: 'area-1', package_revision: 3 } }), P.waits.material_removed.sentence],
    ['check_hold', waiting('check_hold', { finding: 'date_outside_olay' }, { redo: { project_id: 'area-1', package_revision: 3 } }), /^A check stopped it at posting time: /],
  ] as const)('%s asks for changes', async (_, row, sentence) => {
    const user = userEvent.setup();
    const { calls } = open('/social?slot=w1', postsOut({ rows: [row] }), { 'POST /api/content/areas/area-1/redo': {} });
    const p = await panel();
    expect(await within(p).findByTestId('wait-sentence')).toHaveTextContent(sentence);
    await user.click(within(p).getByRole('button', { name: P.actions.redo }));
    const dialog = await screen.findByRole('dialog', { name: P.redo.title });
    await user.type(within(dialog).getByPlaceholderText(P.redo.placeholder), 'Daha kısa olsun');
    await user.click(within(dialog).getByRole('button', { name: P.redo.send }));
    await waitFor(() => expect(sent(calls, 'POST', '/api/content/areas/area-1/redo')?.body).toEqual({ package_revision: 3, note: 'Daha kısa olsun' }));
    expect(await screen.findByText(P.panel.sentToAgent)).toBeInTheDocument();
  });

  it('releases a caption hold with the digest the slot shows', async () => {
    const user = userEvent.setup();
    const row = waiting('check_hold', { finding: 'archive_year_missing' }, { release_check: { slot_id: 'w1', expected_revision: 4 }, redo: { project_id: 'area-1', package_revision: 3 } });
    const { calls } = open('/social?slot=w1', postsOut({ rows: [row] }), {
      'GET /api/studio/slots/w1': { slot: { id: 'w1', revision: 4 }, material_check: { revision: 1, findings: [], digest: 'd'.repeat(64), released: false, hard: [], holds: true } },
      'POST /api/studio/slots/w1/material-check/release': {},
    });
    await user.click(await within(await panel()).findByRole('button', { name: P.actions.release }));
    await user.click(await screen.findByRole('button', { name: en.materials.hold.releaseConfirm }));
    await waitFor(() => expect(sent(calls, 'POST', '/api/studio/slots/w1/material-check/release')?.body).toEqual({ expected_revision: 4, digest: 'd'.repeat(64) }));
  });

  it('a TikTok post approved on its screen is planned: no TikTok wait, no button', async () => {
    const approved = postRow('slot:s-tiktok', {
      title: 'Çarkta bir kupanın doğuşu',
      channel: TIKTOK,
      status: 'scheduled',
      waits: [],
      actions: { cancel: { kind: 'post', slot_id: 's-tiktok', expected_revision: 3 } },
    });
    open('/social?slot=s-tiktok', postsOut({ rows: [approved] }));
    const p = await panel();
    expect(await within(p).findByText(P.status.scheduled)).toBeInTheDocument();
    expect(within(p).queryByTestId('wait-sentence')).not.toBeInTheDocument();
    expect(within(p).queryByRole('button', { name: P.actions.tiktok })).not.toBeInTheDocument();
  });

  it('opens the TikTok screen over the page', async () => {
    const user = userEvent.setup();
    const { router } = open('/social?slot=s-tiktok', postsOut(), { 'GET /api/studio/pending': { slots: [], approvals: [], budget_moves: [], blockers: [], paid_alerts: [] } });
    await user.click(await within(await panel()).findByRole('button', { name: P.actions.tiktok }));
    await waitFor(() => expect(router.state.location.search).toBe('?slot=s-tiktok&tiktok=s-tiktok'));
    expect(await screen.findByRole('dialog')).toBeInTheDocument();
  });

  it('adds a photo to a need and to a capture', async () => {
    const user = userEvent.setup();
    const need = waiting('need_photo', { request: 'Fırının içinden bir video çek' }, { add_files: { kind: 'need', shoot_request_id: 'n-1' } }, { kind: 'need' });
    const { calls } = open('/social?slot=w1', postsOut({ rows: [need] }), { 'POST /api/studio/files/stream': { id: 'file-1' }, 'POST /api/content/files': {} });
    await within(await panel()).findByRole('button', { name: P.actions.addPhoto });
    const input = screen.getByTestId(`pick-${P.actions.addPhoto}`);
    await user.upload(input, new File(['x'], 'firin.jpg', { type: 'image/jpeg' }));
    await waitFor(() => expect(sent(calls, 'POST', '/api/content/files')?.body).toEqual({ request_key: expect.any(String), target: { kind: 'need', shoot_request_id: 'n-1' }, file_ids: ['file-1'] }));
  });

  it('picks a time for a version no agent schedules', async () => {
    const user = userEvent.setup();
    const row = postRow('version:v9', { title: 'Zamanı waiting', status: 'waiting_you', waits: [wait('pick_time')], actions: { pick_time: { project_id: 'area-1', version_id: 'v9', accounts: ['cap-ig'] } } });
    const { calls } = open('/social?version=v9', postsOut({ rows: [row] }), {
      'GET /api/social/accounts': [{ capability_id: 'cap-ig', name: 'alfa.atolye', kind: 'instagram', status: 'verified', paused: false, requires_human_approval: false, latest: null, next: null }],
      'POST /api/social/versions/schedule': {},
    });
    await user.click(await within(await panel()).findByRole('button', { name: P.actions.pickTime }));
    const field = await screen.findByLabelText(en.socialAccounts.scheduleAt);
    fireEvent.change(field, { target: { value: '2030-01-02T10:00' } });
    await user.click(screen.getByRole('button', { name: en.socialAccounts.schedule }));
    await waitFor(() => expect(sent(calls, 'POST', '/api/social/versions/schedule')?.body).toMatchObject({ project_id: 'area-1', version_id: 'v9', capability_id: 'cap-ig' }));
  });
});

describe('a time the account does not take', () => {
  it('is said before it is sent, with the next one that is a press away', async () => {
    const row = postRow('version:v9', { title: 'Zamanı waiting', status: 'waiting_you', waits: [wait('pick_time')], actions: { pick_time: { project_id: 'area-1', version_id: 'v9', accounts: ['cap-ig'] } } });
    const next = new Date('2030-01-03T10:00').toISOString();
    const check: Record<string, unknown> = { open: false, reason: 'cap_per_day', next_at: next };
    const { calls } = open('/social?version=v9', postsOut({ rows: [row] }), {
      'GET /api/social/accounts': [{ capability_id: 'cap-ig', name: 'alfa.atolye', kind: 'instagram', status: 'verified', paused: false, requires_human_approval: false, latest: null, next: null }],
      'GET /api/social/time-check': check,
      'POST /api/social/versions/schedule': {},
    });
    await userEvent.click(await within(await panel()).findByRole('button', { name: P.actions.pickTime }));
    const field = await screen.findByLabelText(en.socialAccounts.scheduleAt);
    fireEvent.change(field, { target: { value: '2030-01-02T10:00' } });
    const why = (await screen.findByText(en.socialAccounts.refusal.cap_per_day)).closest('[role="status"]') as HTMLElement;
    const schedule = screen.getByRole('button', { name: en.socialAccounts.schedule });
    expect(schedule).toBeDisabled();
    check.open = true;
    await userEvent.click(within(why).getByRole('button'));
    expect(field).toHaveValue('2030-01-03T10:00');
    await waitFor(() => expect(schedule).toBeEnabled());
    await userEvent.click(schedule);
    await waitFor(() => expect(sent(calls, 'POST', '/api/social/versions/schedule')?.body).toMatchObject({ publish_at: next }));
  });
});

describe('moving a planned post', () => {
  const at = new Date(Date.now() + 2 * 86_400_000);
  at.setHours(19, 0, 0, 0);
  const next = new Date(at);
  next.setDate(next.getDate() + 1);
  const row = postRow('slot:m1', { title: 'Taşınacak', status: 'scheduled', publish_at: at.toISOString(), actions: { pick_time: { project_id: 'area-1', version_id: 'v1', accounts: ['cap-ig'], move_from: 'm1' } } });

  it('takes it to the day it is dropped on, at the same hour', async () => {
    const { calls } = open('/social', postsOut({ rows: [row] }), { 'POST /api/social/versions/schedule': {} });
    const entry = (await screen.findByText('Taşınacak')).closest('button')!;
    const days = [...document.querySelectorAll('[data-tour="posts-list"] > li')];
    const data = new Map<string, string>();
    const dataTransfer = { setData: (k: string, v: string) => data.set(k, v), getData: (k: string) => data.get(k) ?? '', get types() { return [...data.keys()]; } };
    fireEvent.dragStart(entry, { dataTransfer });
    const target = days[days.findIndex((d) => d.contains(entry)) + 1];
    fireEvent.dragOver(target, { dataTransfer });
    fireEvent.drop(target, { dataTransfer });
    await waitFor(() => expect(sent(calls, 'POST', '/api/social/versions/schedule')?.body).toMatchObject({ version_id: 'v1', capability_id: 'cap-ig', publish_at: next.toISOString(), move_from: 'm1' }));
    expect(await screen.findByText(P.actions.moved)).toBeInTheDocument();
  });

  it('offers another time in its panel', async () => {
    open('/social?slot=m1', postsOut({ rows: [row] }));
    expect(await within(await panel()).findByRole('button', { name: P.actions.move })).toBeInTheDocument();
  });
});

describe('a post that did not go out', () => {
  it.each([
    ['auth', { reconnect: 'cap-ig' }, "Instagram did not take this post: the connection's permission ran out.", 'link', P.actions.reconnect],
    ['validation', {}, 'Instagram did not take this post: the platform did not accept the content.', 'button', P.actions.redo],
    ['rate_limited', {}, 'Instagram did not take this post: the platform did not take it for now.', 'button', P.actions.retry],
    ['missed_grace', {}, 'Instagram did not take this post: its time passed.', 'button', P.actions.retry],
  ] as const)('acts by its reason (%s) and can be let go', async (reason, more, sentence, role, label) => {
    const row = postRow('slot:f1', { title: 'Gitmeyen', status: 'failed', waits: [wait('failed', { reason, kind: 'instagram' })], actions: { redo: { project_id: 'area-1', package_revision: 2 }, acknowledge: { slot_id: 'f1', expected_revision: 6 }, ...more } });
    const user = userEvent.setup();
    const { calls } = open('/social?slot=f1', postsOut({ rows: [row] }), { 'POST /api/content/posts/f1/dismiss': {} });
    const p = await panel();
    expect(await within(p).findByTestId('wait-sentence')).toHaveTextContent(sentence);
    expect(within(p).getByRole(role, { name: label })).toBeInTheDocument();
    await user.click(within(p).getByRole('button', { name: P.actions.dismiss }));
    await waitFor(() => expect(sent(calls, 'POST', '/api/content/posts/f1/dismiss')?.body).toEqual({ expected_revision: 6 }));
  });

  it('leaves an account that still cannot post to a manager, offering no retry', async () => {
    const row = postRow('slot:f4', { title: 'Gitmeyen', status: 'failed', waits: [wait('failed', { reason: 'permission', kind: 'instagram' })], actions: { redo: { project_id: 'area-1', package_revision: 2 }, acknowledge: { slot_id: 'f4', expected_revision: 1 } } });
    open('/social?slot=f4', postsOut({ rows: [row] }));
    const p = await panel();
    expect(await within(p).findByText(P.panel.managerReconnect)).toBeInTheDocument();
    expect(within(p).queryByRole('button', { name: P.actions.retry })).not.toBeInTheDocument();
    expect(within(p).queryByRole('button', { name: P.actions.redo })).not.toBeInTheDocument();
    expect(within(p).getByRole('button', { name: P.actions.dismiss })).toBeInTheDocument();
  });

  it('says TikTok has not audited the app, offers no reconnect and prepares it again', async () => {
    const row = postRow('slot:f5', { title: 'Gitmeyen', status: 'failed', waits: [wait('failed', { reason: 'app_not_audited', kind: 'tiktok', recovered: false, drafts: true })], actions: { redo: { project_id: 'area-1', package_revision: 2 }, acknowledge: { slot_id: 'f5', expected_revision: 1 } } });
    open('/social?slot=f5', postsOut({ rows: [row] }));
    const p = await panel();
    expect(await within(p).findByTestId('wait-sentence')).toHaveTextContent(
      "TikTok did not take this post: TikTok has not audited Jeeta's app yet, so it cannot post directly to a public account; have it prepared again and try sending it to TikTok as a draft.",
    );
    expect(within(p).queryByText(/bağlantı yenilendi/)).not.toBeInTheDocument();
    expect(within(p).queryByRole('link', { name: P.actions.reconnect })).not.toBeInTheDocument();
    expect(within(p).queryByText(P.panel.managerReconnect)).not.toBeInTheDocument();
    expect(within(p).getByRole('button', { name: P.actions.retry })).toBeInTheDocument();
  });

  it('asks to reconnect TikTok first when the connection has no draft grant', async () => {
    const row = postRow('slot:f6', { title: 'Gitmeyen', status: 'failed', waits: [wait('failed', { reason: 'app_not_audited', kind: 'tiktok', recovered: false, drafts: false })], actions: { redo: { project_id: 'area-1', package_revision: 2 }, reconnect: 'cap-tt' } });
    open('/social?slot=f6', postsOut({ rows: [row] }));
    const p = await panel();
    expect(await within(p).findByTestId('wait-sentence')).toHaveTextContent(
      "TikTok did not take this post: TikTok has not audited Jeeta's app yet, so it cannot post directly to a public account; reconnect TikTok so drafts are allowed, then have it prepared again and try sending it as a draft.",
    );
    expect(within(p).getByRole('link', { name: P.actions.reconnect })).toHaveAttribute('href', '/connect?capability=cap-tt');
  });

  it('says a renewed connection and offers to prepare it again', async () => {
    const row = postRow('slot:f2', { title: 'Gitmeyen', status: 'failed', waits: [wait('failed', { reason: 'auth', kind: 'instagram', recovered: true })], actions: { redo: { project_id: 'area-1', package_revision: 2 } } });
    open('/social?slot=f2', postsOut({ rows: [row] }));
    const p = await panel();
    expect(await within(p).findByTestId('wait-sentence')).toHaveTextContent('Instagram did not take this post: the connection was renewed, you can have it prepared again.');
    expect(within(p).getByRole('button', { name: P.actions.retry })).toBeInTheDocument();
  });

  it('prefills “Tekrar hazırlat” and says which other posts are taken back', async () => {
    const user = userEvent.setup();
    const row = postRow('slot:f3', {
      title: 'Gitmeyen', status: 'failed', waits: [wait('failed', { reason: 'rate_limited', kind: 'instagram' })],
      actions: { redo: { project_id: 'area-1', package_revision: 2 } },
      siblings: [{ row_id: 'slot:x', channel: TIKTOK, publish_at: ahead(30 * 3600_000), status: 'scheduled' }, { row_id: 'slot:y', channel: INSTAGRAM, publish_at: ago(3600_000), status: 'published' }],
    });
    const { calls } = open('/social?slot=f3', postsOut({ rows: [row] }), { 'POST /api/content/areas/area-1/redo': {} });
    await user.click(await within(await panel()).findByRole('button', { name: P.actions.retry }));
    const dialog = await screen.findByRole('dialog', { name: P.redo.title });
    expect(within(dialog).getByPlaceholderText(P.redo.placeholder)).toHaveValue(P.redo.retryText);
    expect(within(dialog).getByText(/^This content has 1 more post \(TikTok · .+\); it is prepared again too\.$/)).toBeInTheDocument();
    expect(within(dialog).getByText(P.redo.published)).toBeInTheDocument();
    await user.click(within(dialog).getByRole('button', { name: P.redo.send }));
    await waitFor(() => expect(sent(calls, 'POST', '/api/content/areas/area-1/redo')?.body).toEqual({ package_revision: 2, note: P.redo.retryText }));
  });
});

describe('İptal', () => {
  it('cancels a post with the default reason', async () => {
    const user = userEvent.setup();
    const { calls } = open('/social?slot=s-approve', postsOut(), { 'POST /api/studio/slots/s-approve/cancel': {} });
    // The content's other posts have their own İptal in their own blocks.
    const own = await block('slot:s-approve');
    await user.click(await within(own).findByRole('button', { name: P.actions.cancel }));
    const dialog = await screen.findByRole('dialog', { name: P.cancel.title });
    expect(within(dialog).getByText(/post will not go out\. Other posts of the same content stay\.$/)).toBeInTheDocument();
    await user.click(within(dialog).getByRole('button', { name: P.cancel.confirm }));
    await waitFor(() => expect(sent(calls, 'POST', '/api/studio/slots/s-approve/cancel')?.body).toEqual({ expected_revision: 4, reason: P.cancel.defaultReason }));
  });

  it('cancels a version with the owner’s reason', async () => {
    const user = userEvent.setup();
    const { calls } = open('/social?version=v-sched', postsOut(), { 'POST /api/content/areas/area-4/versions/v-sched/cancel': {} });
    await user.click(await within(await panel()).findByRole('button', { name: P.actions.cancel }));
    const dialog = await screen.findByRole('dialog', { name: P.cancel.title });
    expect(within(dialog).getByText(P.cancel.version)).toBeInTheDocument();
    await user.type(within(dialog).getByLabelText(P.cancel.reason), 'Stokta yok');
    await user.click(within(dialog).getByRole('button', { name: P.cancel.confirm }));
    await waitFor(() => expect(sent(calls, 'POST', '/api/content/areas/area-4/versions/v-sched/cancel')?.body).toEqual({ package_revision: 1, reason: 'Stokta yok' }));
    expect(await within(await panel()).findByText(P.panel.gone)).toBeInTheDocument();
  });

  it('archives a content and takes it back with Geri al', async () => {
    const user = userEvent.setup();
    const { calls } = open('/content?content=area-3', postsOut(), { 'PATCH /api/studio/projects/area-3': { id: 'area-3', revision: 6 } });
    await user.click(await within(await panel()).findByRole('button', { name: P.actions.cancel }));
    const dialog = await screen.findByRole('dialog', { name: P.cancel.title });
    expect(within(dialog).getByText(P.cancel.content)).toBeInTheDocument();
    await user.click(within(dialog).getByRole('button', { name: P.cancel.confirm }));
    await waitFor(() => expect(sent(calls, 'PATCH', '/api/studio/projects/area-3')?.body).toEqual({ expected_revision: 5, archived: true }));
    const p = await panel();
    expect(await within(p).findByText(P.panel.gone)).toBeInTheDocument();
    await user.click(await screen.findByRole('button', { name: P.panel.undo }));
    await waitFor(() => expect(calls.filter((c) => c.method === 'PATCH').at(-1)?.body).toEqual({ expected_revision: 6, archived: false }));
    expect(await within(p).findByRole('heading', { name: 'Yılbaşı için kurumsal hediye kupası' })).toBeInTheDocument();
    expect(within(p).queryByText(P.panel.gone)).not.toBeInTheDocument();
  });

  it('says a failed Geri al in the owner’s words', async () => {
    const user = userEvent.setup();
    let n = 0;
    setViewport('desk');
    const answers = postsAnswers(postsOut());
    Object.defineProperty(answers, 'PATCH /api/studio/projects/area-3', {
      enumerable: true,
      get: () => { n += 1; return n === 1 ? { id: 'area-3', revision: 6 } : withStatus(409, { code: 'CONFLICT', message: 'stale', details: {} }); },
    });
    mockFetch(answers);
    renderAt('/content?content=area-3');
    await user.click(await within(await panel()).findByRole('button', { name: P.actions.cancel }));
    await user.click(within(await screen.findByRole('dialog', { name: P.cancel.title })).getByRole('button', { name: P.cancel.confirm }));
    await user.click(await screen.findByRole('button', { name: P.panel.undo }));
    expect(await screen.findByText(P.panel.changed)).toBeInTheDocument();
  });
});

describe('the brake', () => {
  it('tells who cannot resume that a manager does', async () => {
    open('/posts', postsOut({ brake: { revision: 12, can_resume: false } }));
    const line = await screen.findByRole('alert');
    expect(line).toHaveTextContent(P.brake.other);
    expect(within(line).queryByRole('button')).not.toBeInTheDocument();
  });
});

describe('the composer', () => {
  it('says a stop whose time is not known without an empty time', async () => {
    const stops = (['agent_sleeps', 'agent_late'] as const).map((code) => ({ code, at: null }));
    open('/ideas', postsOut({ composer: { ...postsOut().composer, stops } }));
    const region = await screen.findByRole('region', { name: P.composer.region });
    expect(await within(region).findByText(P.composer.stops.agent_sleeps_unknown)).toBeInTheDocument();
    expect(within(region).getByText(P.composer.stops.agent_late_unknown)).toBeInTheDocument();
    expect(within(region).queryByText(/\(\)/)).not.toBeInTheDocument();
  });

  it('says every stop, advice only on focus, and a named platform that is not connected', async () => {
    const user = userEvent.setup();
    const stops = (['knowledge_empty', 'no_account', 'no_content_agent', 'agent_sleeps', 'agent_late'] as const).map((code) => ({ code, at: ahead(3600_000) }));
    open('/ideas', postsOut({ composer: { ...postsOut().composer, stops } }));
    const region = await screen.findByRole('region', { name: P.composer.region });
    // The stops are the read's: said once it has answered.
    expect(await within(region).findByText(P.composer.stops.knowledge_empty)).toBeInTheDocument();
    expect(within(region).getByText(P.composer.stops.no_account)).toBeInTheDocument();
    expect(within(region).getByText(P.composer.stops.no_content_agent)).toBeInTheDocument();
    expect(within(region).getByText(/^The agent has no wake address; it starts on its next run \(.+\)\.$/)).toBeInTheDocument();
    expect(within(region).getByText(/^The agent was expected at .+\.$/)).toBeInTheDocument();
    expect(within(region).queryByText(/It comes to you for approval/)).not.toBeInTheDocument();
    const input = within(region).getByLabelText(P.composer.label);
    await user.click(input);
    expect(within(region).getByText('It comes to you for approval · You approve every TikTok post yourself')).toBeInTheDocument();
    await user.type(input, 'Yeni kupalar, sadece LinkedIn ve instada');
    expect(within(region).getByText('Your LinkedIn account is not connected; this request cannot go there.')).toBeInTheDocument();
    expect(within(region).queryByText(/^Your Instagram account/)).not.toBeInTheDocument();
    // Sending stays possible whatever the stops say (D20).
    expect(within(region).getByRole('button', { name: P.composer.send })).toBeEnabled();
  });

  it('says a failed upload and tries again', async () => {
    const user = userEvent.setup();
    const { calls } = open('/ideas', postsOut(), { 'POST /api/studio/files/stream': withStatus(500, { code: 'INTERNAL', message: 'x', details: {} }) });
    const region = await screen.findByRole('region', { name: P.composer.region });
    await user.upload(screen.getByTestId('composer-file-input'), new File(['a'], 'kupa.jpg', { type: 'image/jpeg' }));
    await user.type(within(region).getByLabelText(P.composer.label), 'Bir kupa');
    await user.click(within(region).getByRole('button', { name: P.composer.send }));
    expect(await within(region).findByText(new RegExp(P.composer.failed))).toBeInTheDocument();
    expect(sent(calls, 'POST', '/api/content/post-requests')).toBeUndefined();
    expect(within(region).getByRole('button', { name: P.composer.retry })).toBeInTheDocument();
  });

});

describe('special days', () => {
  const day = (state: 'none' | 'analysing' | 'needs_permission' | 'unchecked' | 'quality', found: ('face' | 'name')[] = []) => ({
    key: 'ogretmenler_gunu', year: 2026, name: 'Öğretmenler Günü', window_start: '2026-11-10', window_end: '2026-11-24', prepares_from: '2026-11-03',
    phase: 'preparing' as const, shoot_request_id: null, can_add: true, can_skip: true, files: { state, material_ids: ['m5'], permit: [{ material_id: 'm5', expected_revision: 3 }], found },
  });

  it.each([
    ['none', day('none'), /^You have no photo for Öğretmenler Günü \(24 Nov\)$/, [P.days.add, P.days.skip]],
    ['analysing', day('analysing'), /^Öğretmenler Günü: your photo is being checked\.$/, []],
    ['needs_permission', day('needs_permission', ['face', 'name']), /^Öğretmenler Günü: your photo shows a face, name; allow it to be posted\.$/, [P.actions.permit, P.days.another]],
    ['unchecked', day('unchecked'), /^Öğretmenler Günü: confirm your photo may be posted\.$/, [P.actions.permit, P.days.another]],
    ['quality', day('quality'), /^Öğretmenler Günü: the agent found this photo unfit to post\.$/, [P.actions.useAnyway, P.days.another]],
  ] as const)('says the %s line with its actions', async (_, line, text, actions) => {
    open('/ideas', postsOut({ days: [line] }));
    const region = await screen.findByRole('region', { name: P.days.region });
    expect(within(region).getByText(text)).toBeInTheDocument();
    expect(within(region).queryAllByRole('button').map((b) => b.textContent)).toEqual([...actions]);
  });

  it('dates a season by its day, the end of its window', async () => {
    const yilbasi = { ...day('none'), key: 'yilbasi', name: 'Yılbaşı', window_start: '2026-12-01', window_end: '2026-12-31', prepares_from: '2026-11-10' };
    open('/ideas', postsOut({ days: [yilbasi] }));
    const region = await screen.findByRole('region', { name: P.days.region });
    expect(within(region).getByText(/^You have no photo for Yılbaşı \(31 Dec\)$/)).toBeInTheDocument();
  });

  it('adds a photo to the day and skips it for the year with an undo', async () => {
    const user = userEvent.setup();
    const { calls } = open('/ideas', postsOut({ days: [day('none')], days_more: 2 }), {
      'POST /api/studio/files/stream': { id: 'file-d' },
      'POST /api/content/files': {},
      'POST /api/content/special-days/ogretmenler_gunu/2026/skip': { key: 'ogretmenler_gunu', year: 2026, name: 'Öğretmenler Günü', kind: 'special_day', window_start: '2026-11-24', window_end: '2026-11-24', lead_days: null, enabled: false },
      'PUT /api/studio/calendar/ogretmenler_gunu/2026': {},
    });
    const region = await screen.findByRole('region', { name: P.days.region });
    expect(within(region).getByRole('button', { name: '2 more special days' })).toBeInTheDocument();
    await user.upload(screen.getByTestId(`pick-${P.days.add}`), new File(['x'], 'ogretmen.jpg', { type: 'image/jpeg' }));
    await waitFor(() => expect(sent(calls, 'POST', '/api/content/files')?.body).toEqual({ request_key: expect.any(String), target: { kind: 'special_day', key: 'ogretmenler_gunu', year: 2026 }, file_ids: ['file-d'] }));
    await user.click(within(region).getByRole('button', { name: P.days.skip }));
    await waitFor(() => expect(sent(calls, 'POST', '/api/content/special-days/ogretmenler_gunu/2026/skip')).toBeDefined());
    expect(await screen.findByText('Nothing will be posted for Öğretmenler Günü this year.')).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: P.days.undo }));
    await waitFor(() => expect(sent(calls, 'PUT', '/api/studio/calendar/ogretmenler_gunu/2026')?.body).toMatchObject({ enabled: true, name: 'Öğretmenler Günü' }));
    expect(sent(calls, 'GET', '/api/studio/calendar')).toBeUndefined();
  });

  it('permits the day’s photos at the revisions the read gave', async () => {
    const user = userEvent.setup();
    const { calls } = open('/ideas', postsOut({ days: [day('needs_permission', ['face'])] }), { 'PUT /api/studio/materials/m5/permission': {} });
    const region = await screen.findByRole('region', { name: P.days.region });
    await user.click(within(region).getByRole('button', { name: P.actions.permit }));
    await waitFor(() => expect(sent(calls, 'PUT', '/api/studio/materials/m5/permission')?.body).toEqual({ expected_revision: 3, permission: 'shareable' }));
    expect(sent(calls, 'GET', '/api/studio/materials/m5')).toBeUndefined();
  });

  it('says a failed undo of a skipped day', async () => {
    const user = userEvent.setup();
    open('/ideas', postsOut({ days: [day('none')] }), {
      'POST /api/content/special-days/ogretmenler_gunu/2026/skip': { key: 'ogretmenler_gunu', year: 2026, name: 'Öğretmenler Günü', kind: 'special_day', window_start: '2026-11-24', window_end: '2026-11-24', lead_days: null, enabled: false },
      'PUT /api/studio/calendar/ogretmenler_gunu/2026': withStatus(500, { code: 'INTERNAL', message: 'down', details: {} }),
    });
    const region = await screen.findByRole('region', { name: P.days.region });
    await user.click(within(region).getByRole('button', { name: P.days.skip }));
    await user.click(await screen.findByRole('button', { name: P.days.undo }));
    expect(await screen.findByText(en.errors.INTERNAL)).toBeInTheDocument();
  });

  it('opens a named day in its own year, marked', async () => {
    const { calls } = open('/posts?settings=1&section=days&day=ogretmenler_gunu:2027', postsOut(), {
      'GET /api/studio/calendar': { year: 2027, entries: [{ key: 'ogretmenler_gunu', year: 2027, name: 'Öğretmenler Günü', kind: 'special_day', window_start: '2027-11-24', window_end: '2027-11-24', lead_days: null, enabled: true }], rows: [], policy: { lead_days: 21, reuse_days: 14, recap_days: 30, ai_standalone: false } },
    });
    const dialog = await screen.findByRole('dialog', { name: P.settings.title });
    expect(await within(dialog).findByRole('combobox', { name: en.materials.calendar.year })).toHaveValue('2027');
    expect(calls.some((c) => c.path === '/api/studio/calendar' && c.search === '?year=2027')).toBe(true);
    expect(await within(dialog).findByTestId('calendar-ogretmenler_gunu')).toHaveAttribute('aria-current', 'true');
  });

  it('opens Ayarlar at the special days for the rest', async () => {
    const user = userEvent.setup();
    const { router } = open('/ideas', postsOut({ days: [day('none')], days_more: 4 }));
    await user.click(await screen.findByRole('button', { name: '4 more special days' }));
    await waitFor(() => expect(router.state.location.search).toBe('?settings=1&section=days'));
  });
});

describe('states', () => {
  it('says it could not load, and loads again', async () => {
    const user = userEvent.setup();
    setViewport('desk');
    const calls = mockFetch({ ...postsAnswers(), 'GET /api/content/posts': withStatus(500, { code: 'INTERNAL', message: 'down', details: {} }) });
    renderAt('/posts');
    expect(await screen.findByText(P.loadError)).toBeInTheDocument();
    const before = calls.filter((c) => c.path === '/api/content/posts').length;
    await user.click(screen.getByRole('button', { name: en.common.retry }));
    await waitFor(() => expect(calls.filter((c) => c.path === '/api/content/posts').length).toBeGreaterThan(before));
  });

  it.each([
    ['empty', postsOut({ rows: [], counts: { all: 0, you: 0, stages: {} } }), P.empty.plain],
    ['empty knowledge base', postsOut({ rows: [], knowledge_empty: true, counts: { all: 0, you: 0, stages: {} } }), P.empty.plain],
  ] as const)('says the page is %s', async (_, data, text) => {
    open('/social', data, { 'GET /api/knowledge': emptyKnowledge });
    expect(await screen.findByText(text)).toBeInTheDocument();
  });

  it('opens the panel over the table on a tablet', async () => {
    setViewport('tablet');
    mockFetch(postsAnswers());
    renderAt('/social?slot=s-live');
    const sheet = await screen.findByRole('dialog', { name: P.panel.label });
    expect(await within(sheet).findByRole('heading', { name: 'Mavi sır serisi' })).toBeInTheDocument();
    expect(within(sheet).getByRole('button', { name: en.kit.close })).toBeInTheDocument();
  });
});

describe('who sees what', () => {
  it('gives no button row where the read gives no action', async () => {
    const row = postRow('slot:r1', { title: 'Okunan', status: 'waiting_you', waits: [wait('approval')], actions: {} });
    open('/social?slot=r1', postsOut({ rows: [row] }), { 'GET /api/auth/me': withPermissions(['content.work'], 'rep') });
    const p = await panel();
    expect(await within(p).findByTestId('wait-sentence')).toBeInTheDocument();
    expect(within(p).queryByRole('button', { name: P.actions.approve })).not.toBeInTheDocument();
    expect(within(p).queryByRole('group')).not.toBeInTheDocument();
  });

  it('answers a member with none of the five permissions that they may not see it', async () => {
    const calls = mockFetch(postsAnswers(postsOut(), { 'GET /api/auth/me': withPermissions(['workspace.read'], 'rep') }));
    renderAt('/posts');
    expect(await screen.findByRole('alert')).toHaveTextContent(P.forbidden);
    expect(calls.some((c) => c.path === '/api/content/posts')).toBe(false);
  });

  it('runs a late agent now from the queued content’s panel', async () => {
    const row = postRow('content:q1', { title: 'Queued waiting', kind: 'content', status: 'preparing', sub_state: { kind: 'queued', wakes_now: false, next_at: ago(3600_000), late: true }, progress: { index: 0, state: 'current' } });
    open('/content?content=q1', postsOut({ rows: [row] }), {
      'GET /api/agents/wakes': wakes({ content: { state: 'schedule', next_expected_at: ago(3600_000), interval_minutes: 60, has_address: true, failed_at: null, run_now: { api_key_id: 'k1', after: null } } }),
    });
    const p = await panel();
    expect(await within(p).findByText(/^Queued · the agent was expected at .+ and is late$/)).toBeInTheDocument();
    expect(await within(p).findByRole('button', { name: en.wake.line.runNow })).toBeInTheDocument();
  });
});

describe('the agent line', () => {
  it('speaks for the agent whose work waits and is not at work', async () => {
    const queued = postRow('content:q2', { title: 'Next piece', kind: 'content', status: 'preparing', sub_state: { kind: 'queued', wakes_now: false, next_at: null, late: false }, progress: { index: 0, state: 'current' } });
    open('/posts', postsOut({ rows: [queued] }), {
      'GET /api/agents/wakes': wakes({ content: { state: 'calling', api_key_id: 'k1', due_at: new Date(Date.now() + 40_000).toISOString(), waiting_for: 'settle' } }),
    });
    expect(await screen.findByText(/^The agent will be called in (39|40) s$/)).toBeInTheDocument();
    expect(screen.getAllByTestId('agent-wake-line')).toHaveLength(1);
  });

  it('says when an agent last ran while nothing waits', async () => {
    open('/posts', postsOut({ rows: [postRow('slot:done', { status: 'published', published_at: ago(3600_000) })] }), {
      'GET /api/agents/wakes': wakes({}, [{ api_key_id: 'k1', address: null, pending: null, last: null, last_seen_at: ago(2 * 3600_000), interval_minutes: 60, interval_learned: false, next_expected_at: null, run_now: null }]),
    });
    expect(await screen.findByTestId('agent-ran')).toHaveTextContent(/^The agent ran 2 hours ago\.$/);
  });
});

