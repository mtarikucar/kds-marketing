import type {
  Aspect,
  EditItem,
  EditView,
  HistoryItem,
  MediaRef,
  ModelsOut,
  NodeActions,
  NodeKey,
  StudioGraph,
  StudioNode,
  StudioNodeOut,
} from '@/api/postsStudio';
import type { FetchRoutes } from './render';
import { ahead, ago, INSTAGRAM, postRow, postsAnswers, postsOut, TIKTOK } from './postsPage';

// The studio's reads shaped exactly as the server answers them (`jt_app::usecases::content::
// studio::graph`, design 2026-11-29 §10.7): every node action present (`null` when not offered),
// `accounts` only on a publish node before delivery, targets `{kind, id}`, the branches' lanes
// spread around 0, a stage's models on its lane + 2 and on. For the same invented business as the
// page's fixtures (Alfa Atölye, a ceramics workshop): no real people, customers, accounts or files.

export const AREA = 'area-s1';
export const EDIT = 'edit-s1';
const AGENT_CONNECTION = '0190a000-0000-7000-8000-0000000000a1';
const HOUR = 3600_000;

/** `NodeActions::default()` as the server serialises it: every field present, `null`. */
export const NO_ACTIONS: Required<NodeActions> = { ask: null, upload: null, approve: null, edit_text: null, commands: null, model: null };

/** A node with sensible defaults from its id: the agent's, done, nothing to do. */
export function studioNode(id: string, patch: Partial<StudioNode> = {}): StudioNode {
  const key = id.split(':')[0] as NodeKey;
  const aspect = (['versions', 'publish'].includes(key) && /^(9x16|16x9|1x1|4x5)$/.test(id.split(':')[1] ?? '') ? id.split(':')[1] : null) as Aspect | null;
  const { actions, ...rest } = patch;
  return {
    id,
    key,
    aspect,
    column: 0,
    lane: 0,
    status: 'done_agent',
    why: null,
    by: [{ kind: 'agent', name: 'İçerik ajanı', you: false }],
    locked: false,
    approved: null,
    line: null,
    counts: null,
    cost: [],
    actions: { ...NO_ACTIONS, ...actions },
    row_id: null,
    ...rest,
  };
}

const ask = { ask: { package_revision: 2 } };
const commands = { commands: { edit_id: EDIT, expected_revision: 14 } };
/** The node target of `content.files_add` (`graph::UploadRef`, §7.4): `source` and `material` always, `image`, `cover` and the branches once there is a document. */
const upload = (node: string) => ({ upload: { project_id: AREA, node_id: node } });

/** The video production (§2.1): every stage, two formats, a stage's two models, one of each status. */
export function videoNodes(): StudioNode[] {
  return [
    studioNode('source', { column: 0, status: 'done_person', by: [{ kind: 'person', name: 'Ada Sahip', you: true }], locked: true, counts: { items: null, candidates: null, duration_ms: null, sources: 3 }, actions: { ...ask, ...upload('source') } }),
    studioNode('idea', { column: 1, line: 'Kupanın fırından çıktığı an', actions: { ...ask, approve: { fingerprint: 'fp-idea' }, edit_text: { steps: [1, 2, 3, 4, 5, 6] } } }),
    studioNode('script', { column: 2, status: 'done_person', by: [{ kind: 'agent', name: 'İçerik ajanı', you: false }, { kind: 'person', name: 'Ada Sahip', you: true }], locked: true, actions: { ...ask, edit_text: { steps: [7, 8] } } }),
    studioNode('material', { column: 3, cost: [{ amount_minor: 1360, currency: 'TRY', estimated: false }], actions: { ...ask, approve: { fingerprint: 'fp-material' }, ...upload('material') } }),
    studioNode('edit', { column: 4, status: 'person_turn', why: { code: 'edit_conflict', facts: { edit_id: EDIT, count: 1 }, until: null }, cost: [{ amount_minor: 410, currency: 'TRY', estimated: false }], counts: { items: 3, candidates: null, duration_ms: 15_000, sources: null }, actions: { ...ask, ...commands, approve: { fingerprint: 'fp-edit' } } }),
    studioNode('voice', { column: 5, status: 'agent_working', actions: { ...ask, ...commands } }),
    studioNode('cover', { column: 6, status: 'waiting', why: { code: 'previous', facts: { node: 'voice' }, until: null }, by: [], actions: { ...ask, ...commands, ...upload('cover') } }),
    studioNode('versions:9x16', { column: 7, lane: -1, status: 'waiting', why: { code: 'agent_settle', facts: {}, until: ahead(HOUR) }, by: [], actions: { ...ask, ...upload('versions:9x16') } }),
    studioNode('versions:16x9', { column: 7, lane: 1, status: 'stale', why: { code: 'render_stale', facts: { aspect: '16x9' }, until: null }, actions: { ...ask, ...upload('versions:16x9') } }),
    studioNode('publish:9x16', { column: 8, lane: -1, status: 'waiting', why: { code: 'previous', facts: { node: 'versions:9x16' }, until: null }, by: [], accounts: [
      { capability_id: 'cap-ig', kind: 'instagram', name: 'alfa.atolye', requires_human_approval: true },
      { capability_id: 'cap-tt', kind: 'tiktok', name: 'alfaatolye', requires_human_approval: false },
    ], actions: { ...ask } }),
    studioNode('publish:16x9', { column: 8, lane: 1, status: 'blocked', why: { code: 'no_account_for_aspect', facts: { aspect: '16x9' }, until: null }, by: [], accounts: [], actions: { ...ask } }),
    studioNode('model:material:video_gen', { column: 3, lane: 2, status: 'done_agent', line: 'Kil-1', actions: { ...ask, model: { expected_revision: 9 } } }),
    studioNode('model:edit:text', { column: 4, lane: 2, status: 'waiting', by: [], line: 'Yazar-2', actions: { ...ask, model: { expected_revision: 9 } } }),
    studioNode('model:voice:voice', { column: 5, lane: 2, status: 'agent_working', line: 'Ses-3', actions: { ...ask, model: { expected_revision: 9 } } }),
    studioNode('model:voice:music', { column: 5, lane: 3, status: 'waiting', by: [], line: 'Ezgi-1', actions: { ...ask, model: { expected_revision: 9 } } }),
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

/** The graph as a member without `content.manage` reads it: no action anywhere. */
export function readOnly(graph: StudioGraph): StudioGraph {
  return { ...graph, actions: { set: false }, nodes: graph.nodes.map((n) => ({ ...n, actions: { ...NO_ACTIONS } })) };
}

/** A node the person approved (`graph::ApprovalOut`): it offers no approval again. */
const APPROVED = { by_name: 'Ada Sahip', at: ago(3 * HOUR) };

/** A photo carousel in `Ben yöneteyim` (§2.2, §7.5): the image node waits for the person's approval. */
export function photoGraph(patch: Partial<StudioGraph> = {}): StudioGraph {
  return graphOf({
    title: 'Mavi sır kupa seti',
    kind: 'photo',
    mode: 'guided',
    aspects: ['1x1', '4x5'],
    nodes: [
      studioNode('source', { column: 0, actions: { ...ask, ...upload('source') } }),
      studioNode('idea', { column: 1, approved: APPROVED, actions: { ...ask, edit_text: { steps: [1, 2, 3, 4, 5, 6] } } }),
      studioNode('material', { column: 2, approved: APPROVED, actions: { ...ask, ...upload('material') } }),
      studioNode('image', { column: 3, status: 'person_turn', why: { code: 'step_approval', facts: { node: 'image' }, until: null }, actions: { ...ask, ...commands, approve: { fingerprint: 'fp-image' }, ...upload('image') } }),
      studioNode('text', { column: 4, status: 'waiting', why: { code: 'awaits_person_elsewhere', facts: { node: 'image' }, until: null }, by: [], actions: { ...ask, edit_text: { steps: [7, 8, 12] } } }),
      studioNode('versions:1x1', { column: 5, lane: -1, status: 'waiting', why: { code: 'previous', facts: { node: 'text' }, until: null }, by: [], actions: { ...ask, ...upload('versions:1x1') } }),
      studioNode('versions:4x5', { column: 5, lane: 1, status: 'waiting', why: { code: 'previous', facts: { node: 'text' }, until: null }, by: [], actions: { ...ask, ...upload('versions:4x5') } }),
      studioNode('publish:1x1', { column: 6, lane: -1, status: 'waiting', why: { code: 'previous', facts: { node: 'versions:1x1' }, until: null }, by: [], accounts: [{ capability_id: 'cap-ig', kind: 'instagram', name: 'alfa.atolye', requires_human_approval: true }], actions: { ...ask } }),
      studioNode('publish:4x5', { column: 6, lane: 1, status: 'waiting', why: { code: 'previous', facts: { node: 'versions:4x5' }, until: null }, by: [], accounts: [{ capability_id: 'cap-ig', kind: 'instagram', name: 'alfa.atolye', requires_human_approval: true }], actions: { ...ask } }),
      studioNode('model:image:image_gen', { column: 3, lane: 2, status: 'waiting', by: [], line: 'Görsel-5', actions: { ...ask, model: { expected_revision: 9 } } }),
      studioNode('model:image:image_edit', { column: 3, lane: 3, line: 'Rötuş-1', actions: { ...ask, model: { expected_revision: 9 } } }),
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
      studioNode('source', { column: 0, status: 'skipped', by: [], actions: { ...ask, ...upload('source') } }),
      studioNode('idea', { column: 1, status: 'agent_working', by: [], actions: { ...ask, edit_text: { steps: [1, 2, 3, 4, 5, 6] } } }),
      studioNode('undecided', { column: 2, status: 'waiting', why: { code: 'kind_undecided', facts: {}, until: null }, by: [] }),
    ],
  });
}

/**
 * A production made before the studio (§2.3): data-backed nodes, no format branch, its delivered
 * posts one lane each after its last stage; a complete node of the agent's not approved yet offers
 * approval (never `source`).
 */
export const LEGACY_ROW = 'slot:s-legacy';
export const LEGACY_TT = 'slot:s-legacy-tt';
const approve = (node: string) => ({ approve: { fingerprint: `fp-${node}` } });
export function legacyGraph(): StudioGraph {
  return graphOf({
    title: 'Çarkta bir kupanın doğuşu',
    legacy: true,
    delivered: true,
    aspects: [],
    total: [],
    nodes: [
      studioNode('source', { column: 0, actions: { ...ask, ...upload('source') } }),
      studioNode('idea', { column: 1, actions: { ...ask, ...approve('idea'), edit_text: { steps: [1, 2, 3, 4, 5, 6] } } }),
      studioNode('script', { column: 2, actions: { ...ask, ...approve('script'), edit_text: { steps: [7, 8] } } }),
      studioNode('material', { column: 3, actions: { ...ask, ...approve('material'), ...upload('material') } }),
      studioNode('edit', { column: 4, line: 'Dört klip, 0:24', actions: { ...ask, ...approve('edit') } }),
      studioNode(`publish:${LEGACY_ROW}`, { column: 5, lane: -1, status: 'done_agent', why: null, row_id: LEGACY_ROW, actions: { ...ask } }),
      studioNode(`publish:${LEGACY_TT}`, { column: 5, lane: 1, status: 'done_agent', why: null, row_id: LEGACY_TT, actions: { ...ask } }),
    ],
    consequence: { unsent: [{ row_id: 'slot:s-next', channel: TIKTOK, publish_at: ahead(24 * HOUR), status: 'scheduled' }], published: 1 },
  });
}

/**
 * A production made before the studio, held in `Ben yöneteyim` (§7.5: guided mode holds legacy
 * productions too): the script waits for the person's approval, the next nodes wait after it (the
 * agent's next one with no reason while no agent is due).
 */
export function legacyGuidedGraph(): StudioGraph {
  return graphOf({
    title: 'Çarkta bir kupanın doğuşu',
    legacy: true,
    mode: 'guided',
    aspects: [],
    total: [],
    nodes: [
      studioNode('source', { column: 0, status: 'skipped', by: [], actions: { ...ask, ...upload('source') } }),
      studioNode('idea', { column: 1, status: 'done_person', locked: true, by: [{ kind: 'person', name: 'Ada Sahip', you: true }], actions: { ...ask, edit_text: { steps: [1, 2, 3, 4, 5, 6] } } }),
      studioNode('script', { column: 2, status: 'person_turn', why: { code: 'step_approval', facts: { node: 'script' }, until: null }, actions: { ...ask, ...approve('script'), edit_text: { steps: [7, 8] } } }),
      studioNode('material', { column: 3, status: 'waiting', why: null, by: [], actions: { ...ask, ...upload('material') } }),
      studioNode('edit', { column: 4, status: 'waiting', why: { code: 'previous', facts: { node: 'material' }, until: null }, by: [], actions: { ...ask } }),
    ],
  });
}

/**
 * A production composed without a document (§2.3, §10.7: a studio record, kind photo, made with
 * the template compositor): every node done after delivery, the branch and the picture showing
 * the package's composed materials, no edit command anywhere; its complete nodes offer approval.
 */
export const COMPOSED = 'area-c1';
export const COMPOSED_ROW = 'slot:s-composed';
export function composedGraph(): StudioGraph {
  return graphOf({
    project_id: COMPOSED,
    title: 'Hafta sonu atölye duyurusu',
    kind: 'photo',
    aspects: ['1x1'],
    delivered: true,
    total: [],
    nodes: [
      studioNode('source', { column: 0, status: 'skipped', by: [], actions: { ...ask, ...upload('source') } }),
      studioNode('idea', { column: 1, actions: { ...ask, ...approve('idea'), edit_text: { steps: [1, 2, 3, 4, 5, 6] } } }),
      studioNode('material', { column: 2, actions: { ...ask, ...approve('material'), ...upload('material') } }),
      studioNode('image', { column: 3, counts: { items: 1, candidates: null, duration_ms: null, sources: null }, actions: { ...ask, ...approve('image') } }),
      studioNode('text', { column: 4, line: 'Cumartesi 14:00, çamur ve çay', actions: { ...ask, ...approve('text'), edit_text: { steps: [7, 8, 12] } } }),
      studioNode('versions:1x1', { column: 5, actions: { ...ask, ...approve('versions:1x1') } }),
      studioNode(`publish:${COMPOSED_ROW}`, { column: 6, aspect: '1x1', status: 'waiting', row_id: COMPOSED_ROW, actions: { ...ask } }),
    ],
    consequence: { unsent: [{ row_id: COMPOSED_ROW, channel: INSTAGRAM, publish_at: ahead(30 * HOUR), status: 'scheduled' }], published: 0 },
  });
}

/**
 * The composed photo held in `Ben yöneteyim` before delivery (§7.5): the text waits for the
 * person's approval; the branch waits after it.
 */
export function composedGuidedGraph(): StudioGraph {
  const g = composedGraph();
  return {
    ...g,
    mode: 'guided',
    delivered: false,
    consequence: null,
    nodes: g.nodes
      .filter((n) => n.key !== 'publish')
      .map((n) => {
        if (n.id === 'text') return { ...n, status: 'person_turn' as const, why: { code: 'step_approval' as const, facts: { node: 'text' }, until: null } };
        if (n.id === 'versions:1x1') return { ...n, status: 'waiting' as const, why: null, by: [], actions: { ...n.actions, approve: null } };
        return n;
      })
      .concat(studioNode('publish:1x1', { column: 6, status: 'waiting', why: { code: 'previous', facts: { node: 'versions:1x1' }, until: null }, by: [], accounts: [{ capability_id: 'cap-ig', kind: 'instagram', name: 'alfa.atolye', requires_human_approval: true }], actions: { ...ask } })),
  };
}

/**
 * The person's own files at the branches (§7.4): the 9:16 cut still being analysed holds its node
 * (`files_analysing`, the agent's work), the 16:9 cut the viewer's own, credited to them.
 */
export function ownCutGraph(): StudioGraph {
  return graphOf({
    nodes: videoNodes().map((n) => {
      if (n.id === 'versions:9x16') return { ...n, status: 'blocked' as const, why: { code: 'files_analysing', facts: { material_ids: ['m9'] }, until: null }, by: [{ kind: 'person' as const, name: 'Ada Sahip', you: true }], actions: { ...n.actions, approve: null } };
      if (n.id === 'versions:16x9') return { ...n, status: 'done_person' as const, why: null, locked: true, by: [{ kind: 'person' as const, name: 'Ada Sahip', you: true }] };
      return n;
    }),
  });
}

/** The video delivered: its posts are the rows of Paylaşımlar, one scheduled, one waiting for approval. */
export function deliveredGraph(): StudioGraph {
  const nodes = videoNodes()
    .filter((n) => n.key !== 'publish')
    .map((n) => (n.key === 'model' ? n : { ...n, status: n.status === 'person_turn' || n.status === 'waiting' || n.status === 'stale' || n.status === 'agent_working' ? 'done_agent' as const : n.status, why: null }));
  return graphOf({
    delivered: true,
    nodes: [
      ...nodes,
      studioNode('publish:slot:s-reel', { column: 8, lane: -1, aspect: '9x16', status: 'waiting', row_id: 'slot:s-reel', actions: { ...ask } }),
      studioNode('publish:slot:s-page', { column: 8, lane: 1, aspect: '16x9', status: 'person_turn', why: { code: 'approval', facts: { account: 'alfa.atolye', kind: 'instagram' }, until: null }, row_id: 'slot:s-page', actions: { ...ask } }),
    ],
    consequence: { unsent: [
      { row_id: 'slot:s-reel', channel: INSTAGRAM, publish_at: ahead(20 * HOUR), status: 'scheduled' },
      { row_id: 'slot:s-page', channel: INSTAGRAM, publish_at: ahead(44 * HOUR), status: 'waiting_you' },
    ], published: 0 },
  });
}

/** An archived production: the server still reads it, with no action. */
export function archivedGraph(): StudioGraph {
  return readOnly(graphOf({ archived: true }));
}

// --- The node reads -------------------------------------------------------------------------

export const MEDIA: Record<string, MediaRef> = {
  m1: { material_id: 'm1', mime: 'video/mp4', title: 'Masa başında boyama', url: '/files/m1?sig=a', width: 1920, height: 1080, duration_ms: 12_000, ai_generated: false, by: 'person' },
  m2: { material_id: 'm2', mime: 'video/mp4', title: 'Fırının kapağı açılıyor', url: '/files/m2?sig=a', width: 1920, height: 1080, duration_ms: 9_000, ai_generated: false, by: 'person' },
  m3: { material_id: 'm3', mime: 'video/mp4', title: 'Açılış sahnesi', url: '/files/m3?sig=a', width: 1080, height: 1920, duration_ms: 4_000, ai_generated: true, by: 'agent' },
  m4: { material_id: 'm4', mime: 'image/jpeg', title: 'Raftaki kupalar', url: '/files/m4?sig=a', width: 1600, height: 1200, duration_ms: null, ai_generated: false, by: 'person' },
  r916: { material_id: 'r916', mime: 'video/mp4', title: null, url: '/files/r916?sig=a', width: 1080, height: 1920, duration_ms: 15_000, ai_generated: false, by: 'agent' },
  r169: { material_id: 'r169', mime: 'video/mp4', title: null, url: '/files/r169?sig=a', width: 1920, height: 1080, duration_ms: 15_000, ai_generated: false, by: 'agent' },
  p1: { material_id: 'p1', mime: 'image/jpeg', title: 'Kupa, ham', url: '/files/p1?sig=a', width: 1600, height: 1600, duration_ms: null, ai_generated: false, by: 'person' },
  p2: { material_id: 'p2', mime: 'image/jpeg', title: 'Kupa, ışığı düzeltilmiş', url: '/files/p2?sig=a', width: 1600, height: 1600, duration_ms: null, ai_generated: false, by: 'agent' },
  p3: { material_id: 'p3', mime: 'image/png', title: 'Kupa, arka planı yeni', url: '/files/p3?sig=a', width: 1600, height: 1600, duration_ms: null, ai_generated: true, by: 'agent' },
  p4: { material_id: 'p4', mime: 'image/jpeg', title: 'Tabak, ham', url: '/files/p4?sig=a', width: 1600, height: 1200, duration_ms: null, ai_generated: false, by: 'person' },
  k1: { material_id: 'k1', mime: 'image/png', title: 'Atölye duyurusu', url: '/files/k1?sig=a', width: 1080, height: 1080, duration_ms: null, ai_generated: false, by: 'system' },
};

export function item(id: string, patch: Partial<EditItem> = {}): EditItem {
  return { id, material_id: 'm1', in_ms: 0, out_ms: 4000, label: id, frames: {}, candidates: [], pick: null, removed: false, missing: false, locked: [], ...patch };
}

/**
 * The video's edit document: four clips (the second trimmed by the person, the third moved, the
 * fourth removed), captions, a voice text, a lost change, a proposal, a stale 9:16 render and a
 * fresh 16:9 one.
 */
export function videoEdit(patch: Partial<EditView> = {}): EditView {
  return {
    edit_id: EDIT,
    revision: 14,
    base_number: 3,
    aspects: ['9x16', '16x9'],
    items: [
      item('c1', { material_id: 'm3', in_ms: 0, out_ms: 4000, label: 'Açılış: boyama masası', frames: { '9x16': { x: 0, y: 0, w: 1000, h: 1000 } } }),
      item('c2', { material_id: 'm1', in_ms: 2000, out_ms: 9000, label: 'Fırça kupanın kenarında', locked: ['in_ms', 'out_ms'], frames: { '9x16': { x: 342, y: 0, w: 316, h: 1000 } } }),
      item('c4', { material_id: 'm1', in_ms: 9000, out_ms: 11000, label: 'Kapanış: tarih ve yer', removed: true, locked: ['removed'] }),
      item('c3', { material_id: 'm2', in_ms: 1000, out_ms: 5000, label: 'Fırının kapağı açılıyor', locked: ['after'] }),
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
    proposals: [{ id: 'p15.0', target: { kind: 'item', id: 'c2' }, field: 'out_ms', value: 7000, reason: '2. klibi 2 saniye kısalt.', by: AGENT_CONNECTION, at: ago(HOUR) }],
    conflicts: [{ id: 'o9.0', target: { kind: 'item', id: 'c9' }, field: 'in_ms', snapshot: { label: 'Çarkın yakın çekimi' }, at: ago(2 * HOUR), cause: 'item' }],
    renders: {
      '9x16': { material_id: 'r916', edit_revision: 12, fresh: false, by: 'agent' },
      '16x9': { material_id: 'r169', edit_revision: 14, fresh: true, by: 'agent' },
    },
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
      item('k2', { material_id: null, in_ms: 0, out_ms: 0, label: 'Tabak', candidates: [{ id: 'agent', material_id: 'p4', kind: 'original', model: null }], pick: 'agent' }),
    ],
    captions: [],
    overlays: [],
    voice: null,
    music: null,
    cover: null,
    duration_ms: 0,
    proposals: [{ id: 'p20.0', target: { kind: 'item', id: 'k1' }, field: 'frame.4x5', value: { x: 0, y: 0, w: 800, h: 1000 }, reason: 'Dikey biçimde kupayı sola al.', by: AGENT_CONNECTION, at: ago(HOUR) }],
    conflicts: [],
    renders: {},
    ...patch,
  });
}

const PERSON = { kind: 'person' as const, name: 'Ada Sahip', you: true };
const AGENT = { kind: 'agent' as const, name: 'İçerik ajanı', you: false };

/** One history line of every code (§8.2), with the facts `graph::history` writes. */
export function everyHistory(): HistoryItem[] {
  const at = (h: number) => ago(h * HOUR);
  return [
    { at: at(1), who: PERSON, code: 'edit', facts: { op: 'trim', index: 2, aspect: null, kind: 'video' }, model: null, cost: null },
    { at: at(2), who: AGENT, code: 'plan', facts: { base_number: 3, duration_ms: 27_000 }, model: null, cost: null },
    { at: at(3), who: AGENT, code: 'run', facts: { summary: 'Çekimleri inceledi: 9 klip, 6 dk', status: 'done', tool: 'ffmpeg', deviation: false, count: 0 }, model: 'Yazar-2', cost: { amount_minor: 180, currency: 'TRY', estimated: true } },
    { at: at(4), who: AGENT, code: 'run', facts: { summary: null, status: 'failed', tool: 'kil', deviation: true, count: 0 }, model: 'Kil-1', cost: null },
    { at: at(5), who: PERSON, code: 'step_edit', facts: { step: 7 }, model: null, cost: null },
    { at: at(6), who: AGENT, code: 'step_report', facts: { step: 6, note: 'Main message', output: 'Elde boyanan kupa, sıcak bir hediye' }, model: null, cost: null },
    { at: at(6.5), who: AGENT, code: 'proposal', facts: { step: 7, output: 'Çark döner', state: 'open' }, model: null, cost: null },
    { at: at(7), who: PERSON, code: 'request', facts: { request: 'note', note: 'Girişi kısalt', answered: true }, model: null, cost: null },
    { at: at(8), who: PERSON, code: 'request', facts: { request: 'edited', note: 'The person changed this content by hand from edit on; redo what follows and keep what they changed.', answered: false }, model: null, cost: null },
    { at: at(9), who: PERSON, code: 'approval', facts: { current: true }, model: null, cost: null },
    { at: at(10), who: PERSON, code: 'file', facts: { count: 1 }, model: null, cost: null },
    { at: at(10.5), who: PERSON, code: 'file', facts: { summary: null, status: 'done', tool: 'upload', deviation: false, count: 2 }, model: null, cost: null },
    { at: at(11), who: AGENT, code: 'proposal', facts: { reason: '3. klibi başa al.', state: 'open' }, model: null, cost: null },
    { at: at(12), who: PERSON, code: 'conflict', facts: { label: 'Çarkın yakın çekimi', state: 'open' }, model: null, cost: null },
    { at: at(13), who: { kind: 'person', name: 'Bora Usta', you: false }, code: 'edit', facts: { op: 'frame_set', index: 1, aspect: '16x9', kind: 'video' }, model: null, cost: null },
    { at: at(14), who: AGENT, code: 'edit', facts: { op: 'propose', index: 2, aspect: null, kind: 'video' }, model: null, cost: null },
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
    files: node.key === 'source' ? ['m1', 'm2'] : node.key === 'material' ? ['m3', 'm4'] : node.key === 'edit' ? ['m3', 'm1', 'm2'] : [],
    choices: ['m1', 'm2', 'm3'],
    history: [
      { at: ago(HOUR), who: PERSON, code: 'edit', facts: { op: 'trim', index: 2, aspect: null, kind: 'video' }, model: null, cost: null },
      { at: ago(2 * HOUR), who: AGENT, code: 'plan', facts: { base_number: 3, duration_ms: 15_000 }, model: null, cost: null },
    ],
    total: [{ amount_minor: 1950, currency: 'TRY', estimated: false }],
    requests: [],
    model: null,
    preview_expires_at: ahead(HOUR),
    ...patch,
  };
}

/** The steps of the idea and script nodes (§7.3): every step of the span, reported or not. */
export const IDEA_STEPS: StudioNodeOut['steps'] = [
  ...[1, 2, 3, 4].map((step) => ({ step, at: null, note: '', output: null, text: null, edited: null, proposal: null })),
  { step: 5, at: ago(5 * HOUR), note: 'Idea', output: 'Kupanın fırından çıktığı an', text: null, edited: null, proposal: null },
  { step: 6, at: ago(4 * HOUR), note: 'Main message', output: 'Elde boyanan kupa, sıcak bir hediye', text: null, edited: null, proposal: null },
];
export const SCRIPT_STEPS: StudioNodeOut['steps'] = [
  { step: 7, at: ago(3 * HOUR), note: 'Opening', output: 'Fırının kapağı açılır', text: 'Fırının kapağı açılır, buhar yükselir.', edited: { by_name: 'Ada Sahip', at: ago(2 * HOUR) }, proposal: { output: 'Çark döner', text: null, at: ago(HOUR) } },
  { step: 8, at: ago(3 * HOUR), note: 'Script', output: 'Dört sahne', text: 'Boyama, fırça, fırın, raf.', edited: null, proposal: null },
];

/** `content.models_list`: `defaults` names only the kinds that have one. */
export const MODELS: ModelsOut = {
  kinds: ['text', 'transcription', 'video_gen', 'image_gen', 'image_edit', 'voice', 'music'],
  declared: [
    { id: 'md1', key: 'kil-1', label: 'Kil-1', provider: 'Örnek Video', kinds: ['video_gen'], price: { amount_minor: 40, currency: 'TRY', unit: 'second' }, note: '', status: 'live', unavailable: false, declared_at: ago(48 * HOUR), updated_at: ago(48 * HOUR) },
    { id: 'md2', key: 'yazar-2', label: 'Yazar-2', provider: 'Örnek Metin', kinds: ['text'], price: null, note: '', status: 'live', unavailable: false, declared_at: ago(48 * HOUR), updated_at: ago(48 * HOUR) },
    { id: 'md3', key: 'ses-3', label: 'Ses-3', provider: 'Örnek Ses', kinds: ['voice'], price: { amount_minor: 5, currency: 'TRY', unit: '1k_chars' }, note: '', status: 'live', unavailable: false, declared_at: ago(48 * HOUR), updated_at: ago(48 * HOUR) },
    { id: 'md4', key: 'eski-1', label: 'Eski-1', provider: 'Örnek Video', kinds: ['video_gen'], price: null, note: '', status: 'retired', unavailable: false, declared_at: ago(96 * HOUR), updated_at: ago(72 * HOUR) },
  ],
  defaults: { video_gen: 'md1' },
  revision: 4,
};

/** A node's route, as the panel's client escapes it. */
export const nodePath = (nodeId: string, area = AREA) => `/api/content/areas/${area}/studio/nodes/${encodeURIComponent(nodeId)}`;

/** The table's rows the studio reads (the delivered posts, every one with its way into the studio). */
export const studioRows = [
  postRow(LEGACY_TT, { area_id: AREA, title: 'Çarkta bir kupanın doğuşu', channel: TIKTOK, status: 'published', published_at: ago(47 * HOUR), publish_at: ago(47 * HOUR), progress: { index: 7, state: 'done' }, actions: { studio: { project_id: AREA } } }),
  postRow(LEGACY_ROW, { area_id: AREA, title: 'Çarkta bir kupanın doğuşu', channel: INSTAGRAM, status: 'published', published_at: ago(48 * HOUR), publish_at: ago(48 * HOUR), progress: { index: 7, state: 'done' }, actions: { studio: { project_id: AREA } } }),
  postRow('slot:s-reel', { area_id: AREA, title: 'Yılbaşı kupası atölyesi', channel: INSTAGRAM, format: 'reel', media: { images: 0, video_seconds: 15 }, status: 'scheduled', publish_at: ahead(20 * HOUR), actions: { studio: { project_id: AREA } } }),
  postRow('slot:s-page', { area_id: AREA, title: 'Yılbaşı kupası atölyesi', channel: { capability_id: 'cap-fb', kind: 'facebook_page', name: 'Alfa Atölye', label: 'Facebook' }, format: 'feed_post', status: 'waiting_you', publish_at: ahead(44 * HOUR), actions: { studio: { project_id: AREA } } }),
  postRow(COMPOSED_ROW, { area_id: COMPOSED, title: 'Hafta sonu atölye duyurusu', channel: INSTAGRAM, status: 'scheduled', publish_at: ahead(30 * HOUR), actions: { studio: { project_id: COMPOSED } } }),
];

/** A node's read as the server answers it: every read signs its previews again (`sig=r<n>`). */
export function resigned(out: StudioNodeOut, read: number): StudioNodeOut {
  return {
    ...out,
    media: Object.fromEntries(Object.entries(out.media).map(([id, m]) => [id, m.url ? { ...m, url: m.url.replace(/sig=[^&]*/, `sig=r${read}`) } : m])),
  };
}

/**
 * The page's answers with the studio's: `graph` as the area's, a read for each of `nodes` (by id),
 * and the declared models. Each read of a node answers newly signed previews, as the server does.
 */
export function studioAnswers(graph: StudioGraph = graphOf(), nodes: Record<string, StudioNodeOut> = {}, extra: FetchRoutes = {}): FetchRoutes {
  const reads: Record<string, StudioNodeOut> = {};
  // A production made before the studio, or composed without one, has no edit document (§2.3).
  const noDocument = graph.legacy || graph.project_id === COMPOSED;
  for (const node of graph.nodes) {
    reads[`GET ${nodePath(node.id, graph.project_id)}`] = nodes[node.id] ?? nodeOut(node, noDocument ? { edit: null, files: node.key === 'image' || node.key === 'versions' ? ['k1'] : [] } : {});
  }
  const answers = postsAnswers(postsOut({ rows: studioRows }), {
    [`GET /api/content/areas/${graph.project_id}/studio`]: graph,
    'GET /api/content/models': MODELS,
    ...extra,
  });
  for (const [key, out] of Object.entries(reads)) {
    if (key in extra) continue;
    let read = 0;
    Object.defineProperty(answers, key, { enumerable: true, configurable: true, get: () => resigned(out, (read += 1)) });
  }
  return answers;
}
