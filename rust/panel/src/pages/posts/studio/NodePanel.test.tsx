import { describe, expect, it, vi } from 'vitest';
import { fireEvent, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import en from '@/i18n/en.json';
import type { StudioGraph, StudioNodeOut } from '@/api/postsStudio';
import { delayed, mockFetch, renderAt, type FetchCall, type FetchRoutes } from '@/test/render';
import { setViewport } from '@/test/postsPage';
import {
  AREA,
  EDIT,
  graphOf,
  IDEA_STEPS,
  legacyGraph,
  MODELS,
  nodeOut,
  photoEdit,
  photoGraph,
  SCRIPT_STEPS,
  studioAnswers,
  videoEdit,
  videoNodes,
} from '@/test/postsStudio';

// Each test mounts the whole page (its lazy studio chunk too): a busy machine needs more than five seconds.
vi.setConfig({ testTimeout: 20_000 });

// The node panel (design 2026-11-29 §11.4, §14.5): each node kind's sections; "Ne değişsin?" with
// the node and the consequence line; the own-file upload by node; approval with the fingerprint;
// the proposal and lost-change boxes; the post panel on a delivered post; the model panel; what a
// node waits for with its one action; and a viewer the server gives no action.

const S = en.postsStudio;
const COMMANDS = `/api/content/edits/${EDIT}/commands`;
const sentAll = (calls: FetchCall[], method: string, path: string) => calls.filter((c) => c.method === method && c.path === path);
const sent = (calls: FetchCall[], method: string, path: string) => sentAll(calls, method, path).at(-1);

const answers: FetchRoutes = {
  [`POST ${COMMANDS}`]: { edit: { edit_id: EDIT, revision: 15, base_number: 3 }, applied: 1, stale_aspects: ['9x16'] },
  [`POST /api/content/areas/${AREA}/redo`]: {},
  [`PUT /api/content/areas/${AREA}/studio`]: { revision: 10 },
  'POST /api/studio/files/stream': { id: 'f-1' },
  'POST /api/content/files': { row: null, day: null },
};

function open(nodeId: string, graph: StudioGraph = graphOf(), nodes: Record<string, StudioNodeOut> = {}, extra: FetchRoutes = {}) {
  setViewport('desk');
  const calls = mockFetch(studioAnswers(graph, nodes, { ...answers, ...extra }));
  const view = renderAt(`/content?studio=${AREA}&node=${encodeURIComponent(nodeId)}`);
  return { calls, ...view };
}
const panel = () => screen.findByRole('complementary', { name: S.panel.label }, { timeout: 5000 });
/** The panel once the node's own read has drawn its history. */
async function ready() {
  const p = await panel();
  await within(p).findByRole('heading', { name: S.history.title }, { timeout: 5000 });
  return p;
}

describe('each node kind', () => {
  it('edit: the preview, the clip list, a lost change and the agent’s proposal; approve names the fingerprint', async () => {
    const user = userEvent.setup();
    const { calls } = open('edit', graphOf(), {}, { [`POST /api/content/areas/${AREA}/studio/nodes/edit/approve`]: {} });
    const p = await ready();
    expect(within(p).getByRole('region', { name: S.preview.label })).toBeInTheDocument();
    const clips = within(p).getByRole('region', { name: S.clip.list });
    expect(within(clips).getAllByRole('listitem')).toHaveLength(4);
    expect(within(p).getByText(S.conflict.lead).closest('p')).toHaveTextContent(`${S.conflict.lead} · Çarkın yakın çekimi`);
    expect(within(p).getByText(`${S.proposal.lead} 2. klibi 2 saniye kısalt.`)).toBeInTheDocument();

    await user.click(within(p).getByRole('button', { name: S.proposal.apply }));
    await waitFor(() => expect(sent(calls, 'POST', COMMANDS)?.body).toMatchObject({ expected_revision: 14, commands: [{ op: 'proposal_accept', proposal: 'p15.0' }] }));
    await user.click(within(p).getByRole('button', { name: S.conflict.keep }));
    await waitFor(() => expect(sent(calls, 'POST', COMMANDS)?.body).toMatchObject({ commands: [{ op: 'conflict_keep', override: 'o9.0' }] }));
    await user.click(within(p).getByRole('button', { name: S.approve }));
    await waitFor(() => expect(sent(calls, 'POST', `/api/content/areas/${AREA}/studio/nodes/edit/approve`)?.body).toEqual({ fingerprint: 'fp-edit' }));
  });

  it('voice: the captions and the narration, each saved when left, with the text it replaces', async () => {
    const user = userEvent.setup();
    const { calls } = open('voice');
    const p = await ready();
    const cue = within(p).getByRole('textbox', { name: 'Caption 1' });
    await user.clear(cue);
    await user.type(cue, 'Yılbaşı için elde boyandı');
    fireEvent.blur(cue);
    await waitFor(() => expect(sent(calls, 'POST', COMMANDS)?.body).toMatchObject({
      commands: [{ op: 'caption_edit', target: { kind: 'cue', id: 'q1' }, text: 'Yılbaşı için elde boyandı', expect: 'Yılbaşı için elde boyanır' }],
    }));
    const voice = within(p).getByRole('textbox', { name: S.captions.voice });
    await user.type(voice, ' Sipariş açık.');
    fireEvent.blur(voice);
    await waitFor(() => expect(sent(calls, 'POST', COMMANDS)?.body).toMatchObject({ commands: [{ op: 'caption_edit', target: { kind: 'voice' }, expect: 'Bu yılbaşı kupaları atölyemizde tek tek boyanıyor.' }] }));
    expect(within(p).getByText('Music · Sakin piyano')).toBeInTheDocument();
  });

  it('script: the steps in place; a locked step keeps the agent’s other report as a proposal', async () => {
    const user = userEvent.setup();
    const script = videoNodes().find((n) => n.id === 'script')!;
    const { calls } = open('script', graphOf(), { script: nodeOut(script, { steps: SCRIPT_STEPS }) }, {
      [`PUT /api/content/areas/${AREA}/steps/7`]: {},
      [`PUT /api/content/areas/${AREA}/steps/8`]: {},
    });
    const p = await ready();
    const opening = p.querySelector<HTMLElement>('[data-step="7"]')!;
    expect(within(opening).getByText(S.step.edited)).toBeInTheDocument();
    expect(within(opening).getByText(/Çark döner/)).toBeInTheDocument();
    await user.click(within(opening).getByRole('button', { name: S.proposal.apply }));
    await waitFor(() => expect(sent(calls, 'PUT', `/api/content/areas/${AREA}/steps/7`)?.body).toEqual({ expected_at: SCRIPT_STEPS[0].at, proposal: 'accept' }));

    const body = p.querySelector<HTMLElement>('[data-step="8"]')!;
    await user.click(within(body).getByRole('button', { name: `${S.step.s8}: ${S.step.edit}` }));
    const text = within(body).getByRole('textbox', { name: S.step.text });
    await user.clear(text);
    await user.type(text, 'Boyama, fırın, raf.');
    await user.click(within(body).getByRole('button', { name: S.step.save }));
    await waitFor(() => expect(sent(calls, 'PUT', `/api/content/areas/${AREA}/steps/8`)?.body).toEqual({ expected_at: SCRIPT_STEPS[1].at, text: 'Boyama, fırın, raf.' }));
  });

  it('idea: its steps read, editable only where the server says', async () => {
    const idea = videoNodes().find((n) => n.id === 'idea')!;
    open('idea', graphOf(), { idea: nodeOut(idea, { steps: IDEA_STEPS }) });
    const p = await ready();
    expect(within(p).getByText('Elde boyanan kupa, sıcak bir hediye')).toBeInTheDocument();
    expect(within(p).getByRole('button', { name: `${S.step.s6}: ${S.step.edit}` })).toBeInTheDocument();
  });

  it('image: the candidates with their makers, the person’s pick, the crops by format and the own photo for the item', async () => {
    const user = userEvent.setup();
    const graph = photoGraph();
    const image = graph.nodes.find((n) => n.id === 'image')!;
    const { calls } = open('image', graph, { image: nodeOut(image, { edit: photoEdit() }) });
    const p = await ready();
    const candidates = within(p).getByRole('group', { name: S.candidates.label });
    expect(within(candidates).getAllByRole('button')).toHaveLength(4);
    expect(within(candidates).getByRole('button', { name: 'Agent' })).toHaveAttribute('aria-pressed', 'true');
    expect(within(candidates).getByText(S.candidates.youPicked)).toBeInTheDocument();
    expect(within(candidates).getByText('Agent · Görsel-5')).toBeInTheDocument();
    expect(within(candidates).getByText(S.candidates.ai)).toBeInTheDocument();
    await user.click(within(candidates).getByRole('button', { name: S.candidates.person }));
    await waitFor(() => expect(sent(calls, 'POST', COMMANDS)?.body).toMatchObject({ commands: [{ op: 'replace', item: 'k1', candidate: 'a4', expect: { candidate: 'a2' } }] }));

    const formats = within(p).getByRole('region', { name: S.formats });
    expect(within(formats).getByRole('button', { name: /Vertical 4:5 · You framed/ })).toBeInTheDocument();
    expect(within(formats).getByRole('button', { name: /Square 1:1 · Agent framed/ })).toHaveAttribute('aria-pressed', 'true');
    expect(within(formats).getByTestId('crop-rect')).toHaveAttribute('data-crop', '0,0,1000,1000');

    // The agent's proposal on the locked 4:5 crop.
    expect(within(p).getByText(`${S.proposal.lead} Dikey biçimde kupayı sola al.`)).toBeInTheDocument();

    await user.upload(within(p).getByTestId('node-upload'), new File(['jpeg'], 'kupa.jpg', { type: 'image/jpeg' }));
    await waitFor(() => expect(sent(calls, 'POST', '/api/content/files')?.body).toMatchObject({
      target: { kind: 'node', project_id: AREA, node_id: 'image', item: 'k1' },
      file_ids: ['f-1'],
    }));
    expect(within(p).getByRole('button', { name: S.upload.photo })).toBeInTheDocument();
  });

  it('source: the files with who added them; Dosya ekle streams the file (MOV too) and adds it to the node', async () => {
    const user = userEvent.setup();
    const { calls } = open('source');
    const p = await ready();
    expect(within(p).getAllByText(S.panel.youAdded)).toHaveLength(2);
    await user.upload(within(p).getByTestId('node-upload'), new File(['mov'], 'atolye.mov', { type: 'video/quicktime' }));
    await waitFor(() => expect(sent(calls, 'POST', '/api/content/files')?.body).toMatchObject({ target: { kind: 'node', project_id: AREA, node_id: 'source' }, file_ids: ['f-1'] }));
    const stream = sent(calls, 'POST', '/api/studio/files/stream')!;
    expect(stream.headers.get('Content-Type')).toBe('video/quicktime');
    expect(stream.headers.get('X-Jeeta-Filename')).toBe('atolye.mov');
    expect(stream.headers.get('X-Jeeta-Request-Key')).toBeTruthy();
    expect(stream.headers.get('X-Requested-With')).toBe('jeeta-panel');
  });

  it('versions: the format’s fresh render as Son hâli, and Kendi kurgumu yükle', async () => {
    const node = videoNodes().find((n) => n.id === 'versions:9x16')!;
    open('versions:9x16', graphOf(), { 'versions:9x16': nodeOut(node, { edit: videoEdit({ renders: { '9x16': { material_id: 'r916', edit_revision: 14, fresh: true, by: 'agent' } } }) }) });
    const p = await ready();
    expect(within(p).getByTestId('preview-kind')).toHaveTextContent(S.preview.final);
    expect(within(p).getByTestId('preview-render')).toHaveAttribute('src', '/files/r916?sig=r1');
    expect(within(p).getByRole('button', { name: S.upload.edit })).toBeInTheDocument();
  });

  it('a format not delivered yet: the accounts it can go to and whose posts come for approval', async () => {
    open('publish:9x16');
    const p = await panel();
    expect(await within(p).findByText('alfa.atolye')).toBeInTheDocument();
    expect(within(p).getByText('alfaatolye')).toBeInTheDocument();
    expect(within(p).getAllByText(S.panel.approval)).toHaveLength(1);
    expect(within(p).queryByText(S.ask.label)).not.toBeInTheDocument();
  });

  it('a model: what was used, its price, Bu içerik için and the default, with the way to Modeller', async () => {
    const user = userEvent.setup();
    const node = videoNodes().find((n) => n.id === 'model:material:video_gen')!;
    const { calls, router } = open('model:material:video_gen', graphOf(), {
      'model:material:video_gen': nodeOut(node, {
        model: { job_kind: 'video_gen', stage: 'material', used: { key: 'kil-1', label: 'Kil-1', provider: 'Örnek Video', deviation: false }, choice: { model_id: 'md1', key: 'kil-1', label: 'Kil-1', by: 'workspace', unavailable: false }, production: null },
      }),
    });
    const p = await panel();
    expect(await within(p).findByText('Used: Kil-1 · Örnek Video')).toBeInTheDocument();
    expect(within(p).getByText('TRY 0.40 / second')).toBeInTheDocument();
    const own = within(p).getByRole('combobox', { name: S.models.forThis });
    expect(within(own).getAllByRole('option').map((o) => o.textContent)).toEqual([S.models.useDefault, 'Kil-1 · Örnek Video · TRY\u00a00.40 / second']);
    await user.selectOptions(own, 'md1');
    await waitFor(() => expect(sent(calls, 'PUT', `/api/content/areas/${AREA}/studio`)?.body).toEqual({ expected_revision: 9, models: { video_gen: 'md1' } }));
    expect(within(p).getByText(/Default: Kil-1/)).toBeInTheDocument();
    expect(within(p).getByText(S.models.agentSide)).toBeInTheDocument();
    await user.click(within(p).getByRole('button', { name: S.models.toSettings }));
    await waitFor(() => expect(router.state.location.search).toContain('settings=1&section=models'));
    expect(MODELS.declared).toHaveLength(4);
  });
});

describe('lost changes and uploads', () => {
  it('a trim a re-plan broke can only be dropped (cause range: not keepable)', async () => {
    const user = userEvent.setup();
    const edit = videoNodes().find((n) => n.id === 'edit')!;
    const { calls } = open('edit', graphOf(), {
      edit: nodeOut(edit, { edit: videoEdit({ conflicts: [{ id: 'o12.0', target: { kind: 'item', id: 'c2' }, field: 'out_ms', snapshot: { label: 'Fırça kupanın kenarında' }, at: new Date().toISOString(), cause: 'range' }] }) }),
    });
    const p = await ready();
    const box = p.querySelector<HTMLElement>('[data-conflict="o12.0"]')!;
    expect(box).toHaveTextContent(S.conflict.range);
    expect(within(box).queryByRole('button', { name: S.conflict.keep })).not.toBeInTheDocument();
    await user.click(within(box).getByRole('button', { name: S.conflict.drop }));
    await waitFor(() => expect(sent(calls, 'POST', COMMANDS)?.body).toMatchObject({ commands: [{ op: 'conflict_drop', override: 'o12.0' }] }));
  });

  it('shows how far an upload has come, and Vazgeç gives its staged bytes up', async () => {
    const user = userEvent.setup();
    const { calls } = open('source', graphOf(), {}, { 'POST /api/studio/files/stream': delayed(1500, { id: 'f-1' }), 'DELETE /api/studio/files/stream': { discarded: true } });
    const p = await ready();
    await user.upload(within(p).getByTestId('node-upload'), new File(['mp4'], 'atolye.mp4', { type: 'video/mp4' }));
    const progress = await within(p).findByTestId('node-upload-progress');
    expect(within(progress).getByRole('progressbar')).toHaveAttribute('aria-valuenow', '0');
    expect(progress).toHaveTextContent(S.upload.progress.replace('{{n}}', '0'));
    await user.click(within(progress).getByRole('button', { name: S.upload.cancel }));
    await waitFor(() => expect(sent(calls, 'DELETE', '/api/studio/files/stream')?.headers.get('X-Jeeta-Request-Key')).toBe(sent(calls, 'POST', '/api/studio/files/stream')?.headers.get('X-Jeeta-Request-Key')));
  });

  it('offers no upload where the server gives none (the node target is not on the server yet)', async () => {
    const nodes = videoNodes().map((n) => ({ ...n, actions: { ...n.actions, upload: null } }));
    open('source', graphOf({ nodes }));
    const p = await ready();
    expect(within(p).queryByRole('button', { name: S.upload.file })).not.toBeInTheDocument();
  });
});

describe('Ne değişsin?', () => {
  it('sends the note with its node; the request shows under it with what the page waits for', async () => {
    const user = userEvent.setup();
    const { calls } = open('cover');
    const p = await ready();
    await user.type(within(p).getByRole('textbox', { name: S.ask.label }), 'Kapakta kupa görünsün');
    await user.click(within(p).getByRole('button', { name: S.ask.send }));
    await waitFor(() => expect(sent(calls, 'POST', `/api/content/areas/${AREA}/redo`)?.body).toEqual({ package_revision: 2, note: 'Kapakta kupa görünsün', node: 'cover' }));
    const status = await within(p).findByText(`${S.ask.sent} · Starts once Voice and captions is done.`);
    expect(status).toBeInTheDocument();
  });

  it('says on a delivered production what a request takes back, above the input', async () => {
    open('idea', legacyGraph());
    const p = await ready();
    expect(within(p).getByText(/This content has 1 more post \(TikTok · .+\); it is prepared again too\./)).toBeInTheDocument();
    expect(within(p).getByText(en.postsPage.redo.published)).toBeInTheDocument();
  });
});

describe('the deliveries kept', () => {
  it('shows an earlier one beside the current one, and asks the agent for it back', async () => {
    const user = userEvent.setup();
    const node = graphOf().nodes.find((n) => n.id === 'versions:9x16')!;
    const delivery = (revision: number, text: string) => ({ revision, delivered_at: `2026-12-2${revision}T09:00:00Z`, text, material_ids: ['m1'] });
    const { calls } = open(node.id, graphOf(), { [node.id]: nodeOut(node, { deliveries: [delivery(3, 'Current text'), delivery(2, 'İkinci metin'), delivery(1, 'İlk metin')] }) });
    const both = within(await within(await panel()).findByRole('region', { name: 'Versions' }, { timeout: 5000 }));
    expect(both.getByRole('region', { name: 'Current' })).toHaveTextContent('Current text');
    expect(both.getByRole('region', { name: 'Version 2' })).toHaveTextContent('İkinci metin');
    await user.click(both.getByRole('button', { name: 'Version 1' }));
    expect(both.getByRole('region', { name: 'Version 1' })).toHaveTextContent('İlk metin');
    await user.click(both.getByRole('button', { name: 'Go back to this' }));
    await waitFor(() => expect(sent(calls, 'POST', `/api/content/areas/${AREA}/redo`)?.body).toMatchObject({ package_revision: 3, note: expect.stringContaining('Go back to version 1') }));
  });
});

describe('what a node waits for, and its one action', () => {
  it('a blocked format names the account it lacks, with Hesap bağla', async () => {
    const user = userEvent.setup();
    const { router } = open('publish:16x9');
    const p = await panel();
    expect(within(p).getByTestId('node-why')).toHaveTextContent('No connected account posts Horizontal 16:9.');
    await user.click(within(p).getByRole('button', { name: en.postsPage.actions.connect }));
    await waitFor(() => expect(router.state.location.search).toContain('accounts=1'));
  });

  it('a waiting node says until when; a stale one why', async () => {
    const waiting = open('versions:9x16');
    expect(within(await panel()).getByTestId('node-why').textContent).toMatch(/^The agent is called at .+\.$/);
    waiting.unmount();
    open('versions:16x9');
    expect(within(await panel()).getByTestId('node-why')).toHaveTextContent(S.why.render_stale);
  });

  it('a step waiting for the person in guided mode puts Bu adımı onayla first', async () => {
    const graph = photoGraph();
    open('image', graph, { image: nodeOut(graph.nodes.find((n) => n.id === 'image')!, { edit: photoEdit() }) });
    const p = await ready();
    expect(within(p).getByTestId('node-why')).toHaveTextContent(S.why.step_approval);
    expect(within(p).getByRole('button', { name: S.approve }).className).toContain('bg-primary');
  });
});

describe('permissions (§11.8)', () => {
  it('a content member without content.manage sees the node and no input', async () => {
    const bare = graphOf({ actions: { set: false }, nodes: videoNodes().map((n) => ({ ...n, actions: {} })) });
    open('edit', bare);
    const p = await ready();
    const clips = within(p).getByRole('region', { name: S.clip.list });
    expect(within(clips).queryByRole('button', { name: /Remove/ })).not.toBeInTheDocument();
    expect(within(p).queryByRole('textbox', { name: S.ask.label })).not.toBeInTheDocument();
    expect(within(p).queryByRole('button', { name: S.approve })).not.toBeInTheDocument();
    expect(within(p).queryByRole('button', { name: S.proposal.apply })).not.toBeInTheDocument();
  });

  it('a viewer without materials.work gets no previews: the format’s icon stands in', async () => {
    const nodes = graphOf().nodes;
    const blind = Object.fromEntries(nodes.map((n) => [n.id, nodeOut(n, { media: Object.fromEntries(Object.entries(nodeOut(n).media).map(([k, v]) => [k, { ...v, url: null }])) })]));
    open('source', graphOf({ previews: false }), blind);
    const p = await ready();
    expect(p.querySelector('video, img')).toBeNull();
  });
});
