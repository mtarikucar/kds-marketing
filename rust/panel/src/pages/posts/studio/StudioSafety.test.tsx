import { describe, expect, it, vi } from 'vitest';
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import en from '@/i18n/en.json';
import type { StudioGraph, StudioNodeOut } from '@/api/postsStudio';
import { me } from '@/test/fixtures';
import { delayed, mockFetch, renderAt, withStatus, type FetchCall, type FetchRoutes } from '@/test/render';
import { setViewport } from '@/test/postsPage';
import {
  AREA,
  composedGuidedGraph,
  deliveredGraph,
  EDIT,
  graphOf,
  IDEA_STEPS,
  legacyGuidedGraph,
  MEDIA,
  nodeOut,
  nodePath,
  ownCutGraph,
  photoEdit,
  photoGraph,
  studioAnswers,
  studioNode,
  videoEdit,
  videoNodes,
} from '@/test/postsStudio';
import { Poster } from './ClipList';
import { History } from './History';
import { KEEP_MARGIN_MS, steadyMedia } from './signed';

// What the review of the studio found, each as the person meets it: previews that never start over,
// a node's own file checked before a byte goes, refusals that never lose what was typed or show a
// refused change, a delivered production's posts said before they are taken back, the header's
// choices sent again when only the area moved on, and the canvas, focus and history a phone and a
// keyboard need.

vi.setConfig({ testTimeout: 20_000 });

const S = en.postsStudio;
const COMMANDS = `/api/content/edits/${EDIT}/commands`;
const STUDIO = `/api/content/areas/${AREA}/studio`;
const sentAll = (calls: FetchCall[], method: string, path: string) => calls.filter((c) => c.method === method && c.path === path);
const sent = (calls: FetchCall[], method: string, path: string) => sentAll(calls, method, path).at(-1);

const base: FetchRoutes = {
  [`POST ${COMMANDS}`]: { edit: { edit_id: EDIT, revision: 15, base_number: 3 }, applied: 1, stale_aspects: [] },
  [`PUT ${STUDIO}`]: { revision: 10, dropped: { requests: [], nodes: [] } },
  'POST /api/studio/files/stream': { id: 'f-1' },
  'POST /api/content/files': { row: null, day: null },
};

function open(path: string, graph: StudioGraph = graphOf(), nodes: Record<string, StudioNodeOut> = {}, extra: FetchRoutes = {}, viewport: 'desk' | 'phone' = 'desk') {
  setViewport(viewport);
  // `extra`'s answers as given, getters too (an answer that changes call by call).
  const routes = studioAnswers(graph, nodes, base);
  Object.defineProperties(routes, Object.getOwnPropertyDescriptors(extra));
  const calls = mockFetch(routes);
  return { calls, ...renderAt(path) };
}
const panel = () => screen.findByRole('complementary', { name: S.panel.label }, { timeout: 5000 });
async function ready() {
  const p = await panel();
  await within(p).findByRole('heading', { name: S.history.title }, { timeout: 5000 });
  return p;
}
/** An answer that changes with each call: the n-th call (from 1) gets `answers[n - 1]`, then the last. */
function inTurn(routes: FetchRoutes, key: string, answers: unknown[]) {
  let n = 0;
  Object.defineProperty(routes, key, { enumerable: true, configurable: true, get: () => answers[Math.min((n += 1), answers.length) - 1] });
  return routes;
}

describe('previews signed again at every read', () => {
  it('keep the address first drawn, so a playing cut never starts over and no poster loads again', async () => {
    const user = userEvent.setup();
    const { calls, client } = open(`/content?studio=${AREA}&node=edit`);
    const p = await ready();
    await user.click(within(p).getByRole('button', { name: S.aspect['16x9'] }));
    const render = within(p).getByTestId('preview-render');
    expect(render).toHaveAttribute('src', '/files/r169?sig=r1');
    const poster = p.querySelector<HTMLVideoElement>('[data-item="c1"] video')!;
    const posterSrc = poster.getAttribute('src');
    const reads = () => sentAll(calls, 'GET', nodePath('edit')).length;
    const before = reads();
    await act(async () => { await client.invalidateQueries(); });
    await waitFor(() => expect(reads()).toBeGreaterThan(before));
    // The server signed everything again (sig=r2); the page still draws what it drew.
    expect(within(p).getByTestId('preview-render')).toHaveAttribute('src', '/files/r169?sig=r1');
    expect(p.querySelector('[data-item="c1"] video')).toHaveAttribute('src', posterSrc!);
  });

  it('take the newest address once the kept one is about to lapse, and none for a file that cannot be signed', () => {
    const now = Date.parse('2026-11-29T10:00:00Z');
    const read = (sig: string, until: number, url: string | null = `/files/m1?sig=${sig}`): StudioNodeOut =>
      nodeOut(studioNode('edit'), { media: { m1: { ...MEDIA.m1, url } }, preview_expires_at: new Date(until).toISOString() });
    expect(steadyMedia(read('a', now + 60 * 60_000), now).media.m1.url).toBe('/files/m1?sig=a');
    const kept = steadyMedia(read('b', now + 90 * 60_000), now + 10 * 60_000);
    expect(kept.media.m1.url).toBe('/files/m1?sig=a');
    // The node is read again before the kept address lapses.
    expect(kept.preview_expires_at).toBe(new Date(now + 60 * 60_000).toISOString());
    expect(steadyMedia(read('c', now + 120 * 60_000), now + 60 * 60_000 - KEEP_MARGIN_MS + 1).media.m1.url).toBe('/files/m1?sig=c');
    expect(steadyMedia(read('d', now + 120 * 60_000, null), now + 61 * 60_000).media.m1.url).toBeNull();
  });

  it('a photo branch’s still that does not load shows the empty still, never a broken image', async () => {
    const graph = photoGraph();
    const branch = graph.nodes.find((n) => n.id === 'versions:1x1')!;
    open(`/content?studio=${AREA}&node=versions%3A1x1`, graph, { 'versions:1x1': nodeOut(branch, { edit: photoEdit() }) });
    const p = await ready();
    const before = p.querySelectorAll('img').length;
    fireEvent.error(p.querySelector('img')!);
    expect(p.querySelectorAll('img').length).toBe(before - 1);
  });

  it('a poster that failed to load tries the newer address', () => {
    const { rerender, container } = render(<Poster media={{ ...MEDIA.m4, url: '/files/m4?sig=old' }} />);
    fireEvent.error(container.querySelector('img')!);
    expect(container.querySelector('img')).toBeNull();
    rerender(<Poster media={{ ...MEDIA.m4, url: '/files/m4?sig=new' }} />);
    expect(container.querySelector('img')).toHaveAttribute('src', '/files/m4?sig=new');
  });
});

describe('a node’s own file, checked before a byte goes', () => {
  it('each picture of a photo branch has its own upload, which names it', async () => {
    const user = userEvent.setup();
    const graph = photoGraph();
    const branch = graph.nodes.find((n) => n.id === 'versions:1x1')!;
    const { calls } = open(`/content?studio=${AREA}&node=versions%3A1x1`, graph, { 'versions:1x1': nodeOut(branch, { edit: photoEdit() }) });
    const p = await ready();
    expect(within(p).queryByRole('button', { name: S.upload.photo })).not.toBeInTheDocument();
    await user.click(within(p).getByRole('button', { name: S.upload.forItem.replace('{{n}}', '2') }));
    await user.upload(within(p).getByTestId('node-upload'), new File(['jpeg'], 'tabak.jpg', { type: 'image/jpeg' }));
    await waitFor(() => expect(sent(calls, 'POST', '/api/content/files')?.body).toMatchObject({
      target: { kind: 'node', project_id: AREA, node_id: 'versions:1x1', item: 'k2' },
    }));
  });

  it('refuses in the person’s words what the node would refuse, sending nothing', async () => {
    const graph = photoGraph();
    const image = graph.nodes.find((n) => n.id === 'image')!;
    const { calls } = open(`/content?studio=${AREA}&node=image`, graph, { image: nodeOut(image, { edit: photoEdit() }) });
    const p = await ready();
    const input = within(p).getByTestId('node-upload');
    expect(input).not.toHaveAttribute('multiple');
    fireEvent.change(input, { target: { files: [new File(['a'], 'a.jpg', { type: 'image/jpeg' }), new File(['b'], 'b.jpg', { type: 'image/jpeg' })] } });
    expect(await screen.findByText(S.refusals.one_file)).toBeInTheDocument();
    fireEvent.change(input, { target: { files: [new File(['m'], 'kupa.mp4', { type: 'video/mp4' })] } });
    expect(await screen.findByText(S.refusals.not_for_node)).toBeInTheDocument();
    expect(sentAll(calls, 'POST', '/api/studio/files/stream')).toHaveLength(0);
  });

  it('takes a phone’s QuickTime video only as the raw footage', async () => {
    const { calls } = open(`/content?studio=${AREA}&node=material`);
    const p = await ready();
    expect(within(p).getByTestId('node-upload').getAttribute('accept')).not.toContain('quicktime');
    fireEvent.change(within(p).getByTestId('node-upload'), { target: { files: [new File(['mov'], 'IMG_0042.MOV', { type: 'video/quicktime' })] } });
    expect(await screen.findByText(S.refusals.source_only)).toBeInTheDocument();
    expect(sentAll(calls, 'POST', '/api/studio/files/stream')).toHaveLength(0);
  });

  it('a cancelled upload says nothing went wrong, and gives its bytes up', async () => {
    const user = userEvent.setup();
    const { calls } = open(`/content?studio=${AREA}&node=source`, graphOf(), {}, { 'POST /api/studio/files/stream': delayed(2000, { id: 'f-1' }), 'DELETE /api/studio/files/stream': { discarded: true } });
    const p = await ready();
    await user.upload(within(p).getByTestId('node-upload'), new File(['mp4'], 'atolye.mp4', { type: 'video/mp4' }));
    await user.click(within(await within(p).findByTestId('node-upload-progress')).getByRole('button', { name: S.upload.cancel }));
    await waitFor(() => expect(sent(calls, 'DELETE', '/api/studio/files/stream')).toBeDefined());
    await new Promise((r) => setTimeout(r, 50));
    expect(screen.queryByText(en.postsPage.upload.cancelled)).not.toBeInTheDocument();
    expect(screen.queryByText(S.refusals.field)).not.toBeInTheDocument();
  });
});

describe('what the person did is never lost or shown wrong', () => {
  it('a refused change goes, the queued one stays shown, and no refused change comes back', async () => {
    const user = userEvent.setup();
    const extra = inTurn({}, `POST ${COMMANDS}`, [
      delayed(300, withStatus(409, { code: 'CONFLICT', message: 'x', details: { reason: 'field_locked' } })),
      withStatus(422, { code: 'VALIDATION', message: 'x', details: { field: 'items', reason: 'clip_out_of_range', index: 0 } }),
    ]);
    // The reads after the refusals come late: what shows meanwhile is the panel's own doing.
    const edit = videoNodes().find((n) => n.id === 'edit')!;
    inTurn(extra, `GET ${nodePath('edit')}`, [nodeOut(edit), delayed(3000, nodeOut(edit))]);
    open(`/content?studio=${AREA}&node=edit`, graphOf(), {}, extra);
    const p = await ready();
    const removed = (id: string) => !!within(p.querySelector<HTMLElement>(`[data-item="${id}"]`)!).queryByText(S.clip.removed);
    await user.click(within(p).getByRole('button', { name: `Clip 1: ${S.clip.remove}` }));
    await user.click(within(p).getByRole('button', { name: `Clip 2: ${S.clip.remove}` }));
    expect(removed('c1') && removed('c2')).toBe(true);
    // The first refused while the second waits: the first goes back, the second stays.
    await waitFor(() => expect(removed('c1')).toBe(false), { timeout: 2000 });
    // The second refused too: neither shows, before any read came back.
    await waitFor(() => expect(removed('c2')).toBe(false), { timeout: 2000 });
    expect(removed('c1')).toBe(false);
  });

  it('typed captions stay through a refusal, and what was typed is saved when the panel closes', async () => {
    const user = userEvent.setup();
    const { calls, router } = open(`/content?studio=${AREA}&node=voice`, graphOf(), {}, {
      [`POST ${COMMANDS}`]: withStatus(409, { code: 'CONFLICT', message: 'x', details: { reason: 'field_locked' } }),
    });
    const p = await ready();
    const cue = within(p).getByRole('textbox', { name: S.captions.cue.replace('{{n}}', '1') });
    await user.clear(cue);
    await user.type(cue, 'Elde boyandı, fırında pişti');
    await user.tab();
    await waitFor(() => expect(sent(calls, 'POST', COMMANDS)?.body).toMatchObject({ commands: [{ op: 'caption_edit', target: { kind: 'cue', id: 'q1' }, text: 'Elde boyandı, fırında pişti' }] }));
    expect(await screen.findByText(S.refusals.field_locked)).toBeInTheDocument();
    expect(within(p).getByRole('textbox', { name: S.captions.cue.replace('{{n}}', '1') })).toHaveValue('Elde boyandı, fırında pişti');
    // Typed into the second and closed without leaving it: saved on the way out.
    const second = within(p).getByRole('textbox', { name: S.captions.cue.replace('{{n}}', '2') });
    await user.type(second, ' bugün');
    const count = sentAll(calls, 'POST', COMMANDS).length;
    act(() => { void router.navigate(`/content?studio=${AREA}`); });
    await waitFor(() => expect(sentAll(calls, 'POST', COMMANDS).length).toBe(count + 1));
    expect(sent(calls, 'POST', COMMANDS)?.body).toMatchObject({ commands: [{ op: 'caption_edit', target: { kind: 'cue', id: 'q2' } }] });
  });

  it('a step saved over a newer report shows it first, then saves over what was shown', async () => {
    const user = userEvent.setup();
    const idea = videoNodes().find((n) => n.id === 'idea')!;
    const newer = IDEA_STEPS.map((s) => (s.step === 6 ? { ...s, at: '2026-11-29T09:00:00Z', output: 'Sıcak bir hediye, elde boyanmış' } : s));
    const extra = inTurn({}, `GET ${nodePath('idea')}`, [nodeOut(idea, { steps: IDEA_STEPS }), nodeOut(idea, { steps: newer })]);
    inTurn(extra, `PUT /api/content/areas/${AREA}/steps/6`, [
      withStatus(409, { code: 'CONFLICT', message: 'x', details: { reason: 'step_changed', step: 6, at: '2026-11-29T09:00:00Z' } }),
      { revision: 11, step: newer[5], redo: false },
    ]);
    const { calls } = open(`/content?studio=${AREA}&node=idea`, graphOf(), {}, extra);
    const p = await ready();
    const step = p.querySelector<HTMLElement>('[data-step="6"]')!;
    await user.click(within(step).getByRole('button', { name: /Edit/ }));
    const output = within(step).getByRole('textbox');
    await user.clear(output);
    await user.type(output, 'Elden çıkan bir hediye');
    await user.click(within(step).getByRole('button', { name: S.step.save }));
    await waitFor(() => expect(sent(calls, 'PUT', `/api/content/areas/${AREA}/steps/6`)?.body).toMatchObject({ expected_at: IDEA_STEPS[5].at, output: 'Elden çıkan bir hediye' }));
    // The newer report shows above what the person typed, which stays.
    const changed = await within(step).findByTestId('step-changed', {}, { timeout: 5000 });
    expect(changed).toHaveTextContent('Sıcak bir hediye, elde boyanmış');
    expect(within(step).getByRole('textbox')).toHaveValue('Elden çıkan bir hediye');
    await user.click(within(step).getByRole('button', { name: S.step.save }));
    await waitFor(() => expect(sent(calls, 'PUT', `/api/content/areas/${AREA}/steps/6`)?.body).toMatchObject({ expected_at: '2026-11-29T09:00:00Z' }));
  });

  it('history is newest first by time, whatever the offset it is written in', () => {
    mockFetch({ 'GET /api/auth/me': me });
    render(
      <QueryClientProvider client={new QueryClient()}>
        <History cost={[]} total={[]} items={[
          { at: '2026-11-29T10:00:00+03:00', who: { kind: 'agent', name: 'İçerik ajanı', you: false }, code: 'run', facts: { summary: 'önce', status: 'done', tool: 'x', deviation: false, count: 1 }, model: null, cost: null },
          { at: '2026-11-29T08:00:00Z', who: { kind: 'agent', name: 'İçerik ajanı', you: false }, code: 'run', facts: { summary: 'sonra', status: 'done', tool: 'x', deviation: false, count: 1 }, model: null, cost: null },
        ] as never} />
      </QueryClientProvider>,
    );
    const text = document.body.textContent ?? '';
    expect(text.indexOf('sonra')).toBeLessThan(text.indexOf('önce'));
  });
});

describe('a node’s reason', () => {
  it('a file still being analysed holds its node, said on the node and in its panel, with nothing to do', async () => {
    open(`/content?studio=${AREA}&node=versions%3A9x16`, ownCutGraph());
    const p = await ready();
    const canvas = screen.getByTestId('studio-canvas');
    const node = within(canvas).getByRole('button', { name: `${S.aspect['9x16']}: ${S.status.files_analysing}` });
    // Not ringed red as a fault: it is the agent's work.
    expect(node.className).not.toContain('border-danger');
    const why = within(p).getByTestId('node-why');
    expect(why).toHaveTextContent(S.why.files_analysing);
    // The analysis is the agent's: no button beside the reason.
    expect(within(why.parentElement!).queryByRole('button')).not.toBeInTheDocument();
  });

  it('a person’s own cut is the viewer’s: “Sen”', async () => {
    open(`/content?studio=${AREA}`, ownCutGraph());
    const canvas = await screen.findByTestId('studio-canvas', {}, { timeout: 5000 });
    expect(await within(canvas).findByRole('button', { name: `${S.aspect['16x9']}: ${S.status.done_person}` })).toBeInTheDocument();
  });

  it('a reason this panel does not know still says something plain, never its code', async () => {
    const nodes = videoNodes().map((n) => (n.id === 'material' ? { ...n, status: 'blocked' as const, why: { code: 'some_new_reason', facts: {}, until: null } } : n));
    open(`/content?studio=${AREA}&node=material`, graphOf({ nodes }));
    const p = await ready();
    expect(within(p).getByTestId('node-why')).toHaveTextContent(S.why.unknown.blocked);
    expect(p.textContent).not.toContain('some_new_reason');
    expect(within(screen.getByTestId('studio-canvas')).getByRole('button', { name: `Material: ${S.status.blocked}` })).toBeInTheDocument();
  });
});

describe('the cover node', () => {
  it('keeps the cover picked from the playing frame when a fresh cut exists', async () => {
    const cover = videoNodes().find((n) => n.id === 'cover')!;
    const fresh = videoEdit({ renders: { '9x16': { material_id: 'r916', edit_revision: 14, fresh: true, by: 'agent' } } });
    open(`/content?studio=${AREA}&node=cover`, graphOf(), { cover: nodeOut(cover, { edit: fresh }) });
    const p = await ready();
    expect(within(p).queryByTestId('preview-render')).not.toBeInTheDocument();
    expect(within(p).getByRole('button', { name: S.preview.cover })).toBeInTheDocument();
  });
});

describe('a delivered production', () => {
  it('says what a change takes back above the steps and the upload', async () => {
    open(`/content?studio=${AREA}&node=material`, deliveredGraph());
    const p = await ready();
    const line = within(p).getByTestId('node-consequence');
    const upload = within(p).getByRole('button', { name: S.upload.file });
    expect(line.compareDocumentPosition(upload) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
  });

  it('asks a second tap on a format when posts would be taken back', async () => {
    const user = userEvent.setup();
    const { calls } = open(`/content?studio=${AREA}`, deliveredGraph());
    await user.click(await screen.findByRole('button', { name: S.aspects.change }, { timeout: 5000 }));
    const formats = await screen.findByRole('group', { name: S.aspects.label });
    await user.click(within(formats).getByRole('button', { name: S.aspect['1x1'] }));
    expect(sent(calls, 'PUT', STUDIO)).toBeUndefined();
    await user.click(screen.getByRole('button', { name: S.aspects.confirm }));
    await waitFor(() => expect(sent(calls, 'PUT', STUDIO)?.body).toMatchObject({ aspects: ['9x16', '16x9', '1x1'] }));
  });
});

describe('the header’s choices', () => {
  it('offer no kind once there is an edit document', async () => {
    const user = userEvent.setup();
    open(`/content?studio=${AREA}`);
    await user.click(await screen.findByRole('button', { name: S.aspects.change }, { timeout: 5000 }));
    await screen.findByRole('group', { name: S.aspects.label });
    expect(screen.queryByRole('group', { name: S.kind.label })).not.toBeInTheDocument();
  });

  it('a setting changed meanwhile: read again and shown as it stands, the person deciding again, never sent again for them', async () => {
    const user = userEvent.setup();
    const extra = inTurn({}, `PUT ${STUDIO}`, [withStatus(409, { code: 'CONFLICT', message: 'x', details: { reason: 'studio_changed', revision: 10, settings: ['mode'] } })]);
    inTurn(extra, `GET ${STUDIO}`, [graphOf(), graphOf({ revision: 10, mode: 'guided' })]);
    const { calls } = open(`/content?studio=${AREA}`, graphOf(), {}, extra);
    await user.click(await screen.findByRole('button', { name: S.mode.guided }, { timeout: 5000 }));
    expect(await screen.findByText(S.refusals.studio_changed)).toBeInTheDocument();
    // The mode as it stands now, read again; nothing sent a second time.
    await waitFor(() => expect(screen.getByRole('button', { name: S.mode.guided })).toHaveAttribute('aria-pressed', 'true'));
    expect(sentAll(calls, 'PUT', STUDIO)).toHaveLength(1);
  });

  it('names a colleague’s own work, and says “you” only for the viewer', async () => {
    const nodes = videoNodes().map((n) => (n.id === 'script' ? { ...n, by: [{ kind: 'person' as const, name: 'Bora Usta', you: false }] } : n));
    open(`/content?studio=${AREA}`, graphOf({ nodes }));
    const canvas = await screen.findByTestId('studio-canvas', {}, { timeout: 5000 });
    expect(await within(canvas).findByRole('button', { name: `Script: ${S.status.done_other.replace('{{name}}', 'Bora Usta')}` })).toBeInTheDocument();
    expect(within(canvas).getByRole('button', { name: `Raw footage: ${S.status.done_person}` })).toBeInTheDocument();
  });

  it('say what a format taken away dropped with it', async () => {
    const user = userEvent.setup();
    open(`/content?studio=${AREA}`, graphOf(), {}, {
      [`PUT ${STUDIO}`]: { revision: 10, dropped: { requests: [{ id: 'q-1', node: 'versions:16x9', note: 'Yazıyı büyüt' }], nodes: ['versions:16x9', 'publish:16x9'] } },
    });
    await user.click(await screen.findByRole('button', { name: S.aspects.change }, { timeout: 5000 }));
    await user.click(within(await screen.findByRole('group', { name: S.aspects.label })).getByRole('button', { name: S.aspect['16x9'] }));
    expect(await screen.findByText('Dropped with it: your request “Yazıyı büyüt” and the approval at Horizontal 16:9.')).toBeInTheDocument();
  });
});

describe('guided mode on a production with no studio document', () => {
  it('a legacy production’s step waits for the person’s approval on the canvas and in its panel', async () => {
    const { calls } = open(`/content?studio=${AREA}&node=script`, legacyGuidedGraph());
    const p = await ready();
    expect(within(screen.getByTestId('studio-canvas')).getByRole('button', { name: `Script: ${en.postsStudio.status.person_turn}` })).toBeInTheDocument();
    const approve = within(p).getByRole('button', { name: S.approve });
    fireEvent.click(approve);
    await waitFor(() => expect(sent(calls, 'POST', `/api/content/areas/${AREA}/studio/nodes/script/approve`) ?? sent(calls, 'PUT', `/api/content/areas/${AREA}/studio/nodes/script/approve`)).toBeDefined());
  });

  it('a composed production’s text waits the same way', async () => {
    open(`/content?studio=area-c1&node=text`, composedGuidedGraph());
    const p = await ready();
    expect(within(p).getByRole('button', { name: S.approve })).toBeInTheDocument();
  });
});

describe('access, focus and the phone', () => {
  it('a viewer the server refuses is told so, not asked to retry', async () => {
    open(`/content?studio=${AREA}`, graphOf(), {}, { [`GET ${STUDIO}`]: withStatus(403, { code: 'FORBIDDEN', message: 'x', details: {} }) });
    expect(await screen.findByText(S.noAccess, {}, { timeout: 5000 })).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: en.common.retry })).not.toBeInTheDocument();
  });

  it('shows no why action the viewer cannot take', async () => {
    const nodes = videoNodes().map((n) => (n.id === 'material' ? { ...n, status: 'blocked' as const, why: { code: 'files_permission' as const, facts: { material_ids: ['m1'] }, until: null } } : n));
    const viewer = { ...me, memberships: [{ ...me.memberships[0], permissions: ['content.work', 'content.manage'] }] };
    open(`/content?studio=${AREA}&node=material`, graphOf({ nodes }), {}, { 'GET /api/auth/me': viewer });
    const p = await ready();
    expect(within(p).getByTestId('node-why')).toBeInTheDocument();
    expect(within(p).queryByRole('button', { name: S.panel.openFile })).not.toBeInTheDocument();
  });

  it('an opened node takes the focus to its panel', async () => {
    open(`/content?studio=${AREA}&node=edit`);
    const p = await panel();
    await waitFor(() => expect(document.activeElement).toBe(within(p).getByRole('heading', { level: 2 })));
  });

  it('a clip moved by the keyboard keeps the focus on its handle', async () => {
    open(`/content?studio=${AREA}&node=edit`);
    const p = await ready();
    const handle = within(p).getByRole('button', { name: `Clip 1: ${S.clip.drag}` });
    handle.focus();
    fireEvent.keyDown(handle, { key: 'ArrowDown' });
    await waitFor(() => expect(document.activeElement?.getAttribute('data-handle')).toBe('c1'));
  });

  it('closing the phone’s sheet replaces the address, so back does not open it again', async () => {
    const user = userEvent.setup();
    const { router } = open(`/content?studio=${AREA}&node=edit`, graphOf(), {}, {}, 'phone');
    await user.click(await screen.findByRole('button', { name: S.panel.back }, { timeout: 5000 }));
    await waitFor(() => expect(router.state.location.search).toBe(`?studio=${AREA}`));
    expect(router.state.historyAction).toBe('REPLACE');
  });

  it('a phone keeps a wide line readable, scrolling sideways inside the canvas', async () => {
    const aspects = ['9x16', '4x5', '1x1', '16x9'] as const;
    const lanes = [-3, -1, 1, 3];
    const nodes = [
      ...videoNodes().filter((n) => n.key !== 'versions' && n.key !== 'publish'),
      ...aspects.map((a, i) => studioNode(`versions:${a}`, { column: 7, lane: lanes[i] })),
    ];
    vi.spyOn(window, 'innerWidth', 'get').mockReturnValue(390);
    open(`/content?studio=${AREA}`, graphOf({ nodes, aspects: [...aspects] }), {}, {}, 'phone');
    const canvas = await screen.findByTestId('studio-canvas', {}, { timeout: 5000 });
    expect(screen.getByTestId('studio-canvas-scroll').className).toContain('overflow-x-auto');
    expect(parseFloat(canvas.style.width)).toBeGreaterThan(390);
    await waitFor(() => expect(canvas.querySelector<HTMLElement>('.react-flow__viewport')?.style.transform).toContain('scale(0.6)'));
  });
});
