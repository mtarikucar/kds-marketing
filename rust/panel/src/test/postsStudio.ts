import type {
  Aspect,
  EditItem,
  EditView,
  HistoryItem,
  MediaRef,
  ModelsOut,
  NodeKey,
  StudioGraph,
  StudioNode,
  StudioNodeOut,
} from '@/api/postsStudio';
import type { FetchRoutes } from './render';
import { ahead, ago, INSTAGRAM, postRow, postsAnswers, postsOut, TIKTOK } from './postsPage';

// The studio's reads in the shapes of design 2026-11-29 §3.1, §4 and §11 (`src/api/postsStudio.ts`),
// for the same invented business as the page's fixtures (Alfa Atölye, a ceramics workshop): one
// video production, one photo carousel, one whose kind is not decided yet, one made before the
// studio. No real people, customers, accounts or files.

export const AREA = 'area-s1';
export const EDIT = 'edit-s1';
const HOUR = 3600_000;

/** A node with sensible defaults from its id: the agent's, done, nothing to do. */
export function studioNode(id: string, patch: Partial<StudioNode> = {}): StudioNode {
  const key = id.split(':')[0] as NodeKey;
  const aspect = (['versions', 'publish'].includes(key) && /^(9x16|16x9|1x1|4x5)$/.test(id.split(':')[1] ?? '') ? id.split(':')[1] : null) as Aspect | null;
  return {
    id,
    key,
    aspect,
    column: 0,
    lane: 0,
    status: 'done_agent',
    why: null,
    by: [{ kind: 'agent', name: 'İçerik ajanı' }],
    locked: false,
    approved: null,
    line: null,
    counts: null,
    cost: [],
    actions: {},
    row_id: null,
    ...patch,
  };
}

const ask = { ask: { package_revision: 2 } };
const commands = { commands: { edit_id: EDIT, expected_revision: 14 } };

/** The video production (§2.1): every stage, two formats, three models, one of each status. */
export function videoNodes(): StudioNode[] {
  return [
    studioNode('source', { column: 0, status: 'done_person', by: [{ kind: 'person', name: 'Ada Sahip' }], locked: true, counts: { items: null, candidates: null, duration_ms: null, sources: 3 }, actions: { ...ask, upload: { project_id: AREA, node_id: 'source' } } }),
    studioNode('idea', { column: 1, line: 'Kupanın fırından çıktığı an', actions: { ...ask, approve: { fingerprint: 'fp-idea' }, edit_text: { steps: [5, 6] } } }),
    studioNode('script', { column: 2, status: 'done_person', by: [{ kind: 'agent', name: 'İçerik ajanı' }, { kind: 'person', name: 'Ada Sahip' }], locked: true, actions: { ...ask, edit_text: { steps: [7, 8] } } }),
    studioNode('material', { column: 3, cost: [{ amount_minor: 1360, currency: 'TRY', estimated: false }], actions: { ...ask, approve: { fingerprint: 'fp-material' }, upload: { project_id: AREA, node_id: 'material' } } }),
    studioNode('edit', { column: 4, status: 'person_turn', why: { code: 'edit_conflict', facts: {}, until: null }, cost: [{ amount_minor: 410, currency: 'TRY', estimated: false }], actions: { ...ask, ...commands, approve: { fingerprint: 'fp-edit' } } }),
    studioNode('voice', { column: 5, status: 'agent_working', why: null, actions: { ...ask, ...commands } }),
    studioNode('cover', { column: 6, status: 'waiting', why: { code: 'previous', facts: { node: 'voice' }, until: null }, by: [], actions: { ...ask, ...commands, upload: { project_id: AREA, node_id: 'cover' } } }),
    studioNode('versions:9x16', { column: 7, lane: -1, status: 'waiting', why: { code: 'agent_settle', facts: {}, until: ahead(HOUR) }, by: [], actions: { ...ask, upload: { project_id: AREA, node_id: 'versions:9x16' } } }),
    studioNode('versions:16x9', { column: 7, lane: 1, status: 'stale', why: { code: 'render_stale', facts: {}, until: null }, actions: { ...ask } }),
    studioNode('publish:9x16', { column: 8, lane: -1, status: 'waiting', why: { code: 'previous', facts: { node: 'versions:9x16' }, until: null }, by: [], accounts: [
      { capability_id: 'cap-ig', kind: 'instagram', name: 'alfa.atolye', requires_human_approval: true },
      { capability_id: 'cap-tt', kind: 'tiktok', name: 'alfaatolye', requires_human_approval: false },
    ] }),
    studioNode('publish:16x9', { column: 8, lane: 1, status: 'blocked', why: { code: 'no_account_for_aspect', facts: { aspect: '16x9' }, until: null }, by: [], accounts: [] }),
    studioNode('model:material:video_gen', { column: 3, lane: 2, status: 'done_agent', line: 'Kil-1', actions: { model: { expected_revision: 9 } } }),
    studioNode('model:edit:text', { column: 4, lane: 2, status: 'waiting', by: [], line: 'Yazar-2', actions: { model: { expected_revision: 9 } } }),
    studioNode('model:voice:voice', { column: 5, lane: 2, status: 'agent_working', line: 'Ses-3', actions: { model: { expected_revision: 9 } } }),
  ];
}

export function graphOf(patch: Partial<StudioGraph> = {}): StudioGraph {
  return {
    project_id: AREA,
    title: 'Yılbaşı kupası atölyesi',
    revision: 9,
    kind: 'video',
    mode: 'auto',
    aspects: ['9x16', '16x9'],
    legacy: false,
    delivered: false,
    archived: false,
    nodes: videoNodes(),
    total: [{ amount_minor: 1950, currency: 'TRY', estimated: false }],
    consequence: null,
    actions: { set: true },
    previews: true,
    ...patch,
  };
}

/** A photo carousel (§2.2): the image node waits for the person's approval (guided). */
export function photoGraph(patch: Partial<StudioGraph> = {}): StudioGraph {
  return graphOf({
    title: 'Mavi sır kupa seti',
    kind: 'photo',
    mode: 'guided',
    aspects: ['1x1', '4x5'],
    nodes: [
      studioNode('source', { column: 0 }),
      studioNode('idea', { column: 1 }),
      studioNode('material', { column: 2 }),
      studioNode('image', { column: 3, status: 'person_turn', why: { code: 'step_approval', facts: {}, until: null }, actions: { ...ask, ...commands, approve: { fingerprint: 'fp-image' }, upload: { project_id: AREA, node_id: 'image' } } }),
      studioNode('text', { column: 4, status: 'waiting', why: { code: 'awaits_person_elsewhere', facts: { node: 'image' }, until: null }, by: [], actions: { ...ask, edit_text: { steps: [12] } } }),
      studioNode('versions:1x1', { column: 5, lane: -1, status: 'waiting', why: { code: 'previous', facts: { node: 'text' }, until: null }, by: [] }),
      studioNode('versions:4x5', { column: 5, lane: 1, status: 'waiting', why: { code: 'previous', facts: { node: 'text' }, until: null }, by: [] }),
      studioNode('publish:1x1', { column: 6, lane: -1, status: 'waiting', by: [], accounts: [{ capability_id: 'cap-ig', kind: 'instagram', name: 'alfa.atolye', requires_human_approval: true }] }),
      studioNode('publish:4x5', { column: 6, lane: 1, status: 'waiting', by: [], accounts: [{ capability_id: 'cap-ig', kind: 'instagram', name: 'alfa.atolye', requires_human_approval: true }] }),
      studioNode('model:image:image_edit', { column: 3, lane: 2, line: 'Rötuş-1', actions: { model: { expected_revision: 9 } } }),
    ],
    ...patch,
  });
}

/** A production whose kind is not decided yet (D45): `source → idea → ?`. */
export function undecidedGraph(): StudioGraph {
  return graphOf({
    title: 'Öğretmenler günü için bir paylaşım',
    kind: 'undecided',
    aspects: [],
    total: [],
    nodes: [
      studioNode('source', { column: 0, status: 'skipped' }),
      studioNode('idea', { column: 1, status: 'agent_working', actions: { ...ask } }),
      studioNode('undecided', { column: 2, status: 'waiting', why: { code: 'kind_undecided', facts: {}, until: null }, by: [] }),
    ],
  });
}

/** A production made before the studio (§2.3): data-backed nodes, a format branch, a delivered post. */
export const LEGACY_ROW = 'slot:s-legacy';
export function legacyGraph(): StudioGraph {
  return graphOf({
    title: 'Çarkta bir kupanın doğuşu',
    legacy: true,
    delivered: true,
    aspects: [],
    total: [],
    nodes: [
      studioNode('source', { column: 0 }),
      studioNode('idea', { column: 1, actions: { ...ask } }),
      studioNode('script', { column: 2, actions: { ...ask } }),
      studioNode('material', { column: 3, actions: { ...ask } }),
      studioNode('edit', { column: 4, line: 'Dört klip, 0:24', actions: { ...ask } }),
      studioNode('versions:reel', { column: 5, actions: { ...ask } }),
      studioNode(`publish:${LEGACY_ROW}`, { column: 6, status: 'done_agent', row_id: LEGACY_ROW }),
    ],
    consequence: { unsent: [{ row_id: 'slot:s-next', channel: TIKTOK, publish_at: ahead(24 * HOUR), status: 'scheduled' }], published: 1 },
  });
}

// --- The node reads -------------------------------------------------------------------------

export const MEDIA: Record<string, MediaRef> = {
  m1: { material_id: 'm1', mime: 'video/mp4', title: 'Masa başında boyama', url: '/files/m1?sig=a', width: 1920, height: 1080, duration_ms: 12_000, ai_generated: false, by: 'person' },
  m2: { material_id: 'm2', mime: 'video/mp4', title: 'Fırının kapağı açılıyor', url: '/files/m2?sig=a', width: 1920, height: 1080, duration_ms: 9_000, ai_generated: false, by: 'person' },
  m3: { material_id: 'm3', mime: 'video/mp4', title: 'Açılış sahnesi', url: '/files/m3?sig=a', width: 1080, height: 1920, duration_ms: 4_000, ai_generated: true, by: 'agent' },
  m4: { material_id: 'm4', mime: 'image/jpeg', title: 'Raftaki kupalar', url: '/files/m4?sig=a', width: 1600, height: 1200, duration_ms: null, ai_generated: false, by: 'person' },
  r916: { material_id: 'r916', mime: 'video/mp4', title: null, url: '/files/r916?sig=a', width: 1080, height: 1920, duration_ms: 15_000, ai_generated: false, by: 'agent' },
  p1: { material_id: 'p1', mime: 'image/jpeg', title: 'Kupa, ham', url: '/files/p1?sig=a', width: 1600, height: 1600, duration_ms: null, ai_generated: false, by: 'person' },
  p2: { material_id: 'p2', mime: 'image/jpeg', title: 'Kupa, ışığı düzeltilmiş', url: '/files/p2?sig=a', width: 1600, height: 1600, duration_ms: null, ai_generated: false, by: 'agent' },
  p3: { material_id: 'p3', mime: 'image/png', title: 'Kupa, arka planı yeni', url: '/files/p3?sig=a', width: 1600, height: 1600, duration_ms: null, ai_generated: true, by: 'agent' },
  p4: { material_id: 'p4', mime: 'image/jpeg', title: 'Tabak, ham', url: '/files/p4?sig=a', width: 1600, height: 1200, duration_ms: null, ai_generated: false, by: 'person' },
};

export function item(id: string, patch: Partial<EditItem> = {}): EditItem {
  return { id, material_id: 'm1', in_ms: 0, out_ms: 4000, label: id, frames: {}, candidates: [], pick: null, removed: false, locked: [], ...patch };
}

/** The video's edit document: four clips (the second trimmed by the person, the fourth removed), captions, a voice text. */
export function videoEdit(patch: Partial<EditView> = {}): EditView {
  return {
    edit_id: EDIT,
    revision: 14,
    base_number: 3,
    aspects: ['9x16', '16x9'],
    items: [
      item('c1', { material_id: 'm3', in_ms: 0, out_ms: 4000, label: 'Açılış: boyama masası', frames: { '9x16': { x: 0, y: 0, w: 1000, h: 1000 } } }),
      item('c2', { material_id: 'm1', in_ms: 2000, out_ms: 9000, label: 'Fırça kupanın kenarında', locked: ['in_ms', 'out_ms'], frames: { '9x16': { x: 342, y: 0, w: 316, h: 1000 } } }),
      item('c3', { material_id: 'm2', in_ms: 1000, out_ms: 5000, label: 'Fırının kapağı açılıyor', locked: ['after'] }),
      item('c4', { material_id: 'm1', in_ms: 9000, out_ms: 11000, label: 'Kapanış: tarih ve yer', removed: true, locked: ['removed'] }),
    ],
    captions: [
      { id: 'q1', start_ms: 0, end_ms: 2500, text: 'Yılbaşı için elde boyanır', locked: false },
      { id: 'q2', start_ms: 4000, end_ms: 8000, text: 'Her kupa bir kez fırınlanır', locked: true },
    ],
    overlays: [{ id: 'o1', start_ms: 11000, end_ms: 15000, text: 'Kadıköy · Cumartesi', place: 'top', aspects: ['16x9'], locked: false }],
    voice: { text: 'Bu yılbaşı kupaları atölyemizde tek tek boyanıyor.', locked: false },
    music: { label: 'Sakin piyano', start_ms: 0, end_ms: null, source: 'library' },
    cover: { item: 'c3', at_ms: 1500, locked: false },
    duration_ms: 15_000,
    proposals: [{ id: 'pr1', target: { item: 'c2' }, field: 'out_ms', value: 7000, reason: '2. klibi 2 saniye kısalt.', at: ago(HOUR) }],
    conflicts: [{ id: 'ov9', target: { item: 'c9' }, field: 'in_ms', snapshot: { label: 'Çarkın yakın çekimi' }, at: ago(2 * HOUR) }],
    renders: { '9x16': { material_id: 'r916', edit_revision: 12, fresh: false, by: 'agent' } },
    ...patch,
  };
}

/** The carousel's document: two items, the first with four candidates and the person's pick. */
export function photoEdit(patch: Partial<EditView> = {}): EditView {
  return videoEdit({
    aspects: ['1x1', '4x5'],
    items: [
      item('k1', {
        material_id: null, in_ms: 0, out_ms: 0, label: 'Kupa',
        candidates: [
          { id: 'a1', material_id: 'p1', kind: 'original', model: null },
          { id: 'a2', material_id: 'p2', kind: 'corrected', model: null },
          { id: 'a3', material_id: 'p3', kind: 'generated', model: 'Görsel-5' },
          { id: 'a4', material_id: 'p4', kind: 'person', model: null },
        ],
        pick: 'a2',
        locked: ['pick', 'frame.4x5'],
        frames: { '1x1': { x: 0, y: 0, w: 1000, h: 1000 }, '4x5': { x: 100, y: 0, w: 800, h: 1000 } },
      }),
      item('k2', { material_id: null, in_ms: 0, out_ms: 0, label: 'Tabak', candidates: [{ id: 'b1', material_id: 'p4', kind: 'original', model: null }], pick: 'b1' }),
    ],
    captions: [],
    overlays: [],
    voice: null,
    music: null,
    cover: null,
    duration_ms: 0,
    proposals: [{ id: 'pr2', target: { item: 'k1' }, field: 'frame.4x5', value: { x: 0, y: 0, w: 800, h: 1000 }, reason: 'Dikey biçimde kupayı sola al.', at: ago(HOUR) }],
    conflicts: [],
    renders: {},
    ...patch,
  });
}

const PERSON = { kind: 'person' as const, name: 'Ada Sahip' };
const AGENT = { kind: 'agent' as const, name: 'İçerik ajanı' };

/** One history line of every code (§8.2), the agent's and the person's. */
export function everyHistory(): HistoryItem[] {
  const at = (h: number) => ago(h * HOUR);
  return [
    { at: at(1), who: PERSON, code: 'edit', facts: { op: 'trim', index: 2 }, model: null, cost: null },
    { at: at(2), who: AGENT, code: 'plan', facts: { base_number: 3, duration_ms: 27_000 }, model: 'Yazar-2', cost: { amount_minor: 410, currency: 'TRY', estimated: false } },
    { at: at(3), who: AGENT, code: 'run', facts: { summary: 'Çekimleri inceledi: 9 klip, 6 dk', status: 'done', tool: 'ffmpeg' }, model: null, cost: { amount_minor: 180, currency: 'TRY', estimated: true } },
    { at: at(4), who: AGENT, code: 'run', facts: { status: 'failed', deviation: true }, model: 'Kil-1', cost: null },
    { at: at(5), who: PERSON, code: 'step_edit', facts: { step: 7 }, model: null, cost: null },
    { at: at(6), who: AGENT, code: 'step_report', facts: { step: 6, output: 'Elde boyanan kupa, sıcak bir hediye' }, model: null, cost: null },
    { at: at(7), who: PERSON, code: 'request', facts: { request: 'note', note: 'Girişi kısalt', answered: true }, model: null, cost: null },
    { at: at(8), who: PERSON, code: 'request', facts: { request: 'edited', note: 'The person changed this content by hand.' }, model: null, cost: null },
    { at: at(9), who: PERSON, code: 'approval', facts: {}, model: null, cost: null },
    { at: at(10), who: PERSON, code: 'file', facts: { count: 3 }, model: null, cost: null },
    { at: at(11), who: AGENT, code: 'proposal', facts: { reason: '3. klibi başa al.', state: 'dismissed' }, model: null, cost: null },
    { at: at(12), who: PERSON, code: 'conflict', facts: { label: 'Çarkın yakın çekimi', state: 'kept' }, model: null, cost: null },
    { at: at(13), who: { kind: 'person', name: 'Bora Usta' }, code: 'edit', facts: { op: 'frame_set', aspect: '16x9' }, model: null, cost: null },
    { at: at(14), who: AGENT, code: 'edit', facts: { op: 'propose' }, model: null, cost: null },
    { at: at(15), who: { kind: 'system', name: 'Jeeta' }, code: 'approval', facts: {}, model: null, cost: null },
  ];
}

/** `content.studio_node` of `node` with the video's document, its files and a short history. */
export function nodeOut(node: StudioNode, patch: Partial<StudioNodeOut> = {}): StudioNodeOut {
  const documentNode = ['edit', 'voice', 'cover', 'versions'].includes(node.key);
  return {
    node,
    steps: [],
    edit: documentNode ? videoEdit() : null,
    media: MEDIA,
    files: node.key === 'source' ? ['m1', 'm2'] : node.key === 'material' ? ['m1', 'm2', 'm3'] : [],
    choices: ['m1', 'm2', 'm3', 'm4'],
    history: [
      { at: ago(HOUR), who: PERSON, code: 'edit', facts: { op: 'trim', index: 2 }, model: null, cost: null },
      { at: ago(2 * HOUR), who: AGENT, code: 'plan', facts: { base_number: 3, duration_ms: 15_000 }, model: 'Yazar-2', cost: { amount_minor: 410, currency: 'TRY', estimated: false } },
    ],
    total: [{ amount_minor: 1950, currency: 'TRY', estimated: false }],
    requests: [],
    model: null,
    preview_expires_at: ahead(HOUR),
    ...patch,
  };
}

/** The steps of the idea and script nodes (§7.3). */
export const IDEA_STEPS: StudioNodeOut['steps'] = [
  { step: 5, at: ago(5 * HOUR), note: 'Fikir', output: 'Kupanın fırından çıktığı an', text: null, edited: null, proposal: null },
  { step: 6, at: ago(4 * HOUR), note: 'Ana mesaj', output: 'Elde boyanan kupa, sıcak bir hediye', text: null, edited: null, proposal: null },
];
export const SCRIPT_STEPS: StudioNodeOut['steps'] = [
  { step: 7, at: ago(3 * HOUR), note: 'Açılış', output: 'Fırının kapağı açılır', text: 'Fırının kapağı açılır, buhar yükselir.', edited: { by_name: 'Ada Sahip', at: ago(2 * HOUR) }, proposal: { output: 'Çark döner', text: null, at: ago(HOUR) } },
  { step: 8, at: ago(3 * HOUR), note: 'Senaryo', output: 'Dört sahne', text: 'Boyama, fırça, fırın, raf.', edited: null, proposal: null },
];

export const MODELS: ModelsOut = {
  kinds: ['text', 'transcription', 'video_gen', 'image_gen', 'image_edit', 'voice', 'music'],
  declared: [
    { id: 'md1', key: 'kil-1', label: 'Kil-1', provider: 'Örnek Video', kinds: ['video_gen'], price: { amount_minor: 40, currency: 'TRY', unit: 'second' }, note: '', status: 'live', unavailable: false, declared_at: ago(48 * HOUR), updated_at: ago(48 * HOUR) },
    { id: 'md2', key: 'yazar-2', label: 'Yazar-2', provider: 'Örnek Metin', kinds: ['text'], price: null, note: '', status: 'live', unavailable: false, declared_at: ago(48 * HOUR), updated_at: ago(48 * HOUR) },
    { id: 'md3', key: 'ses-3', label: 'Ses-3', provider: 'Örnek Ses', kinds: ['voice'], price: { amount_minor: 5, currency: 'TRY', unit: '1k_chars' }, note: '', status: 'live', unavailable: false, declared_at: ago(48 * HOUR), updated_at: ago(48 * HOUR) },
    { id: 'md4', key: 'eski-1', label: 'Eski-1', provider: 'Örnek Video', kinds: ['video_gen'], price: null, note: '', status: 'retired', unavailable: false, declared_at: ago(96 * HOUR), updated_at: ago(72 * HOUR) },
  ],
  defaults: { video_gen: 'md1', text: null },
  revision: 4,
};

/** A node's route, as the panel's client escapes it. */
export const nodePath = (nodeId: string, area = AREA) => `/api/content/areas/${area}/studio/nodes/${encodeURIComponent(nodeId)}`;

/** The table's rows the studio reads (the legacy post, the content's own row). */
export const studioRows = [
  postRow(LEGACY_ROW, { area_id: AREA, title: 'Çarkta bir kupanın doğuşu', channel: INSTAGRAM, status: 'published', published_at: ago(48 * HOUR), publish_at: ago(48 * HOUR), progress: { index: 7, state: 'done' }, actions: { studio: { project_id: AREA } } }),
];

/**
 * The page's answers with the studio's: `graph` as the area's, a read for each of `nodes` (by id),
 * and the declared models.
 */
export function studioAnswers(graph: StudioGraph = graphOf(), nodes: Record<string, StudioNodeOut> = {}, extra: FetchRoutes = {}): FetchRoutes {
  const routes: FetchRoutes = {};
  // A production made before the studio has no edit document (§2.3).
  for (const node of graph.nodes) routes[`GET ${nodePath(node.id, graph.project_id)}`] = nodes[node.id] ?? nodeOut(node, graph.legacy ? { edit: null } : {});
  return postsAnswers(postsOut({ rows: studioRows }), {
    [`GET /api/content/areas/${graph.project_id}/studio`]: graph,
    'GET /api/content/models': MODELS,
    ...routes,
    ...extra,
  });
}
