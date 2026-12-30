import { describe, expect, it, vi } from 'vitest';
import { screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import en from '@/i18n/en.json';
import type { StudioGraph, StudioNodeOut } from '@/api/postsStudio';
import { delayed, mockFetch, renderAt, withStatus, type FetchCall, type FetchRoutes } from '@/test/render';
import { setViewport } from '@/test/postsPage';
import { archivedGraph, AREA, COMPOSED, composedGraph, deliveredGraph, graphOf, legacyGraph, LEGACY_ROW, photoGraph, readOnly, studioAnswers, studioNode, undecidedGraph } from '@/test/postsStudio';
import { BUSY_MS, IDLE_MS, isBusy, nodeInterval, pollInterval, PREVIEW_MARGIN_MS } from './queries';

// Each test mounts the whole page (its lazy studio chunk too): a busy machine needs more than five seconds.
vi.setConfig({ testTimeout: 20_000 });

// The studio view (design 2026-11-29 §11, §14.5): the header and its two writes, the canvas of each
// kind with every pill word, a node opened through the address, the desk panel, the tablet sheet,
// the phone's bottom sheet, and every state of §11.7.

const S = en.postsStudio;
const canvas = () => screen.findByRole('region', { name: S.canvas.label }, { timeout: 5000 });
const sent = (calls: FetchCall[], method: string, path: string) => calls.find((c) => c.method === method && c.path === path);

function open(path = `/content?studio=${AREA}`, graph: StudioGraph = graphOf(), nodes: Record<string, StudioNodeOut> = {}, extra: FetchRoutes = {}, viewport: 'desk' | 'tablet' | 'phone' = 'desk') {
  setViewport(viewport);
  const calls = mockFetch(studioAnswers(graph, nodes, extra));
  return { calls, ...renderAt(path) };
}

describe('the header', () => {
  it('says the production, how it runs, its kind and formats and its declared total, with the way back', async () => {
    open();
    expect(await screen.findByRole('heading', { level: 1, name: 'Yılbaşı kupası atölyesi' }, { timeout: 5000 })).toBeInTheDocument();
    const where = screen.getByRole('navigation', { name: S.where });
    expect(within(where).getByRole('link', { name: S.back })).toHaveAttribute('href', `/content?content=${AREA}`);
    expect(within(where).getByText(S.title)).toHaveAttribute('aria-current', 'page');
    const mode = screen.getByRole('group', { name: S.mode.label });
    expect(within(mode).getByRole('button', { name: S.mode.auto })).toHaveAttribute('aria-pressed', 'true');
    expect(within(mode).getByRole('button', { name: S.mode.guided })).toHaveAttribute('aria-pressed', 'false');
    expect(screen.getByTestId('studio-kind')).toHaveTextContent('Video· Vertical 9:16 · Horizontal 16:9');
    expect(screen.getByTestId('studio-header-total')).toHaveTextContent(/Total\sTRY\s19\.50/);
  });

  it('switches to Ben yöneteyim at once, naming the area revision it saw', async () => {
    const user = userEvent.setup();
    const { calls } = open('/content?studio=area-s1', graphOf(), {}, { [`PUT /api/content/areas/${AREA}/studio`]: { revision: 10 } });
    await user.click(await screen.findByRole('button', { name: S.mode.guided }, { timeout: 5000 }));
    await waitFor(() => expect(sent(calls, 'PUT', `/api/content/areas/${AREA}/studio`)?.body).toEqual({ expected_revision: 9, mode: 'guided' }));
  });

  it('changes the kind and the formats in a small popover, one click each, never the last format', async () => {
    const user = userEvent.setup();
    const { calls } = open('/content?studio=area-s1', graphOf(), {}, { [`PUT /api/content/areas/${AREA}/studio`]: { revision: 10 } });
    await user.click(await screen.findByRole('button', { name: S.aspects.change }, { timeout: 5000 }));
    const formats = await screen.findByRole('group', { name: S.aspects.label });
    expect(within(formats).getByRole('button', { name: S.aspect['9x16'] })).toHaveAttribute('aria-pressed', 'true');
    await user.click(within(formats).getByRole('button', { name: S.aspect['1x1'] }));
    await waitFor(() => expect(sent(calls, 'PUT', `/api/content/areas/${AREA}/studio`)?.body).toEqual({ expected_revision: 9, aspects: ['9x16', '16x9', '1x1'] }));
  });

  it('keeps the last format and offers no change to a viewer without content.manage', async () => {
    const user = userEvent.setup();
    open('/content?studio=area-s1', graphOf({ aspects: ['9x16'] }));
    await user.click(await screen.findByRole('button', { name: S.aspects.change }, { timeout: 5000 }));
    const formats = await screen.findByRole('group', { name: S.aspects.label });
    expect(within(formats).getByRole('button', { name: S.aspect['9x16'] })).toBeDisabled();
  });

  it('shows the mode and formats without a way to change them when the server gives none', async () => {
    open('/content?studio=area-s1', graphOf({ actions: { set: false } }));
    const mode = await screen.findByRole('group', { name: S.mode.label }, { timeout: 5000 });
    for (const b of within(mode).getAllByRole('button')) expect(b).toBeDisabled();
    expect(screen.queryByRole('button', { name: S.aspects.change })).not.toBeInTheDocument();
  });
});

describe('the canvas', () => {
  it('draws every node of a video production, each a button saying what it is and its state', async () => {
    open();
    const c = await canvas();
    const names = [
      'Raw footage: You made it · locked',
      'Idea: Agent · done',
      'Script: You changed it · locked',
      'Material: Agent · done',
      'Edit: Your turn',
      'Voice and captions: Agent at work',
      'Cover: Waiting',
      'Vertical 9:16: Waiting',
      'Horizontal 16:9: Out of date',
      'Instagram · TikTok: Waiting',
      'Post: Stuck',
      'Kil-1: Video generation',
      'Yazar-2: Text',
      'Ses-3: Narration',
      'Ezgi-1: Music',
    ];
    for (const name of names) expect(await within(c).findByRole('button', { name })).toBeVisible();
    expect(within(c).getByRole('button', { name: 'Post: Stuck' })).toHaveAttribute('data-status', 'blocked');
    // A chosen model not used yet is drawn dashed; one the runs used, solid.
    expect(within(c).getByRole('button', { name: 'Yazar-2: Text' }).className).toContain('border-dashed');
    expect(within(c).getByRole('button', { name: 'Kil-1: Video generation' }).className).not.toContain('border-dashed');
    // The screen reader's list mirrors the nodes in reading order.
    const list = within(c).getByRole('list', { name: S.canvas.list });
    expect(within(list).getAllByRole('listitem').map((li) => li.textContent).slice(0, 3)).toEqual(['Raw footage: You made it · locked', 'Idea: Agent · done', 'Script: You changed it · locked']);
  });

  it('draws the edges of the layout', async () => {
    open();
    const c = await canvas();
    await within(c).findByRole('button', { name: 'Idea: Agent · done' });
    await waitFor(() => expect(c.querySelectorAll('.react-flow__edge').length).toBe(14));
    expect(c.querySelector('[data-id="model:edit:text->edit"] path')?.getAttribute('style')).toContain('stroke-dasharray');
  });

  it('draws a photo production, a production whose kind is not decided and one made before the studio', async () => {
    const photo = open('/content?studio=area-s1', photoGraph());
    const p = await canvas();
    expect(await within(p).findByRole('button', { name: 'Photos: Agent · done' })).toBeInTheDocument();
    expect(within(p).getByRole('button', { name: 'Picture: Your turn' })).toBeInTheDocument();
    expect(within(p).getByRole('button', { name: 'Square 1:1: Waiting' })).toBeInTheDocument();
    expect(within(p).getByRole('button', { name: 'Rötuş-1: Image editing' })).toBeInTheDocument();
    expect(screen.getByRole('button', { name: S.mode.guided })).toHaveAttribute('aria-pressed', 'true');
    photo.unmount();

    const undecided = open('/content?studio=area-s1', undecidedGraph());
    const u = await canvas();
    expect(await within(u).findByRole('button', { name: 'What follows: Waiting' })).toBeInTheDocument();
    expect(within(u).getByRole('button', { name: 'Raw footage: Not needed' })).toBeInTheDocument();
    expect(screen.queryByTestId('studio-header-total')).not.toBeInTheDocument();
    // The chip says what it is for until a kind is chosen.
    expect(screen.getByTestId('studio-kind')).toHaveTextContent(S.kind.label);
    undecided.unmount();

    open('/content?studio=area-s1', legacyGraph());
    const l = await canvas();
    expect(await within(l).findByRole('button', { name: 'Edit: Agent · done' })).toBeInTheDocument();
    // No format branch yet (§10.7); the delivered post says its row's account and pill.
    expect(within(l).queryByRole('button', { name: /^Formats/ })).not.toBeInTheDocument();
    expect(within(l).getByRole('button', { name: 'Instagram: Live' })).toBeInTheDocument();
    expect(within(l).queryByRole('button', { name: /Voice and captions/ })).not.toBeInTheDocument();
  });

  it('transposes on a phone so the page scrolls downward', async () => {
    open('/content?studio=area-s1', graphOf(), {}, {}, 'phone');
    const c = await canvas();
    await within(c).findByRole('button', { name: 'Idea: Agent · done' });
    const flow = screen.getByTestId('studio-canvas');
    expect(flow).toHaveAttribute('data-orientation', 'phone');
    expect(Number.parseInt(flow.style.height, 10)).toBeGreaterThan(400);
    expect(within(c).queryByRole('button', { name: S.canvas.zoomIn })).not.toBeInTheDocument();
  });
});

describe('the states the canvas draws (§11.7)', () => {
  it('a production composed without a document reads finished, its picture showing what was delivered, nothing to edit', async () => {
    open(`/content?studio=${COMPOSED}&node=image`, composedGraph());
    const c = await canvas();
    for (const name of ['Idea: Agent · done', 'Picture: Agent · done', 'Text: Agent · done', 'Square 1:1: Agent · done', 'Instagram: Scheduled']) {
      expect(await within(c).findByRole('button', { name })).toBeInTheDocument();
    }
    const panel = await screen.findByRole('complementary', { name: S.panel.label });
    await within(panel).findByRole('heading', { name: S.history.title });
    expect(panel.querySelector('img[src="/files/k1?sig=r1"]')).not.toBeNull();
    expect(within(panel).queryByRole('group', { name: S.candidates.label })).not.toBeInTheDocument();
    expect(within(panel).queryByRole('region', { name: S.items.label })).not.toBeInTheDocument();
  });

  it('a delivered video shows its posts with their rows’ pills, scheduled and waiting', async () => {
    open('/content?studio=area-s1', deliveredGraph());
    const c = await canvas();
    expect(await within(c).findByRole('button', { name: 'Instagram: Scheduled' })).toBeInTheDocument();
    expect(within(c).getByRole('button', { name: 'Facebook: Waiting for you' })).toBeInTheDocument();
    expect(within(c).getByRole('button', { name: 'Edit: Agent · done' })).toBeInTheDocument();
  });

  it('an archived production says it is no longer listed and draws its line to read', async () => {
    open('/content?studio=area-s1', archivedGraph());
    expect(await screen.findByText(S.gone, {}, { timeout: 5000 })).toBeInTheDocument();
    expect(await within(await canvas()).findByRole('button', { name: 'Edit: Your turn' })).toBeInTheDocument();
    for (const b of within(screen.getByRole('group', { name: S.mode.label })).getAllByRole('button')) expect(b).toBeDisabled();
  });

  it('a read-only viewer sees the line and every panel, and nothing to change', async () => {
    open(`/content?studio=${AREA}&node=edit`, readOnly(graphOf()));
    const panel = await screen.findByRole('complementary', { name: S.panel.label }, { timeout: 5000 });
    await within(panel).findByRole('heading', { name: S.history.title });
    expect(screen.queryByRole('button', { name: S.aspects.change })).not.toBeInTheDocument();
    expect(within(panel).queryByRole('textbox', { name: S.ask.label })).not.toBeInTheDocument();
    expect(within(panel).queryByRole('button', { name: S.approve })).not.toBeInTheDocument();
  });
});

describe('a node opened in place', () => {
  it('writes the node into the address as a new history entry and opens its panel beside the canvas', async () => {
    const user = userEvent.setup();
    const { router } = open();
    await user.click(await within(await canvas()).findByRole('button', { name: 'Edit: Your turn' }));
    await waitFor(() => expect(router.state.location.search).toBe(`?studio=${AREA}&node=edit`));
    expect(router.state.historyAction).toBe('PUSH');
    const panel = await screen.findByRole('complementary', { name: S.panel.label });
    expect(await within(panel).findByRole('heading', { name: S.node.edit })).toBeInTheDocument();
    expect(within(panel).getByTestId('node-why')).toHaveTextContent(S.why.edit_conflict);
    expect(within(await canvas()).getByRole('button', { name: 'Edit: Your turn' })).toHaveAttribute('aria-current', 'true');
  });

  it('opens as a right sheet on a tablet', async () => {
    open(`/content?studio=${AREA}&node=idea`, graphOf(), {}, {}, 'tablet');
    const sheet = await screen.findByRole('dialog', { name: S.panel.label }, { timeout: 5000 });
    expect(await within(sheet).findByRole('heading', { name: S.node.idea })).toBeInTheDocument();
    expect(screen.queryByRole('complementary', { name: S.panel.label })).not.toBeInTheDocument();
  });

  it('opens from the bottom on a phone, with ‹ Stüdyo back to the canvas', async () => {
    const user = userEvent.setup();
    const { router } = open(`/content?studio=${AREA}&node=idea`, graphOf(), {}, {}, 'phone');
    const sheet = await screen.findByRole('dialog', { name: S.panel.label }, { timeout: 5000 });
    expect(sheet.className).toContain('h-[90dvh]');
    await user.click(within(sheet).getByRole('button', { name: S.panel.back }));
    await waitFor(() => expect(router.state.location.search).toBe(`?studio=${AREA}`));
  });

  it('opens a delivered post of a production made before the studio as the post panel', async () => {
    open(`/content?studio=${AREA}&node=${encodeURIComponent(`publish:${LEGACY_ROW}`)}`, legacyGraph());
    const panel = await screen.findByRole('complementary', { name: S.panel.label }, { timeout: 5000 });
    expect(await within(panel).findByRole('heading', { name: 'Çarkta bir kupanın doğuşu' })).toBeInTheDocument();
    expect(within(panel).getByRole('list', { name: en.postsPage.panel.versions })).toBeInTheDocument();
    // Inside the studio the post panel offers no way back into it.
    expect(within(panel).queryByRole('link', { name: en.postsPage.actions.studio })).not.toBeInTheDocument();
  });

  it('opens a legacy edit with no clip list and no notice', async () => {
    open(`/content?studio=${AREA}&node=edit`, legacyGraph());
    const panel = await screen.findByRole('complementary', { name: S.panel.label }, { timeout: 5000 });
    expect(await within(panel).findByRole('heading', { name: S.node.edit })).toBeInTheDocument();
    expect(within(panel).getByText('Dört klip, 0:24')).toBeInTheDocument();
    await within(panel).findByRole('heading', { name: S.history.title });
    expect(within(panel).queryByRole('region', { name: S.clip.list })).not.toBeInTheDocument();
  });

  it('says what a production whose kind is not decided waits for', async () => {
    open(`/content?studio=${AREA}&node=undecided`, undecidedGraph());
    const panel = await screen.findByRole('complementary', { name: S.panel.label }, { timeout: 5000 });
    expect(within(panel).getByTestId('node-why')).toHaveTextContent(S.why.kind_undecided);
  });
});

describe('the states of §11.7', () => {
  it('shows grey nodes while it loads', async () => {
    setViewport('desk');
    mockFetch(studioAnswers(graphOf(), {}, { [`GET /api/content/areas/${AREA}/studio`]: delayed(400, graphOf()) }));
    renderAt(`/content?studio=${AREA}`);
    expect(await screen.findByRole('status', { name: S.loading }, { timeout: 5000 })).toBeInTheDocument();
    expect(await screen.findByRole('heading', { level: 1, name: 'Yılbaşı kupası atölyesi' }, { timeout: 5000 })).toBeInTheDocument();
  });

  it('says it could not load, with Yeniden dene', async () => {
    const user = userEvent.setup();
    const { calls } = open('/content?studio=area-s1', graphOf(), {}, { [`GET /api/content/areas/${AREA}/studio`]: withStatus(500, { code: 'INTERNAL', message: 'x', details: {} }) });
    expect(await screen.findByText(S.error, {}, { timeout: 5000 })).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: en.common.retry }));
    await waitFor(() => expect(calls.filter((c) => c.path === `/api/content/areas/${AREA}/studio`).length).toBe(2));
  });

  it('says a production that is gone is no longer listed, with Kapat back to the table', async () => {
    open('/content?studio=area-s1', graphOf(), {}, { [`GET /api/content/areas/${AREA}/studio`]: withStatus(404, { code: 'NOT_FOUND', message: 'x', details: {} }) });
    expect(await screen.findByText(S.gone, {}, { timeout: 5000 })).toBeInTheDocument();
    expect(screen.getByRole('link', { name: S.close })).toHaveAttribute('href', '/content');
    open('/content?studio=area-s1', graphOf({ archived: true }));
    expect(await screen.findAllByText(S.gone, {}, { timeout: 5000 })).not.toHaveLength(0);
  });
});

describe('polling (D48)', () => {
  it('reads every 5 s while an agent works or a wake is due, else every 30 s', () => {
    expect(isBusy(graphOf())).toBe(true);
    expect(pollInterval(graphOf())).toBe(BUSY_MS);
    const settled = graphOf({ nodes: [studioNode('idea'), studioNode('script', { status: 'waiting', why: { code: 'agent_settle', facts: {}, until: null } })] });
    expect(pollInterval(settled)).toBe(BUSY_MS);
    const idle = graphOf({ nodes: [studioNode('idea'), studioNode('script', { status: 'waiting', why: { code: 'agent_next', facts: {}, until: null } })] });
    expect(pollInterval(idle)).toBe(IDLE_MS);
    expect(pollInterval(undefined)).toBe(IDLE_MS);
  });

  it('reads a node again five minutes before its signed previews lapse', () => {
    const now = Date.parse('2026-11-29T10:00:00Z');
    expect(nodeInterval(false, null, now)).toBe(IDLE_MS);
    expect(nodeInterval(false, new Date(now + PREVIEW_MARGIN_MS + 10_000).toISOString(), now)).toBe(10_000);
    expect(nodeInterval(true, new Date(now + 60 * 60_000).toISOString(), now)).toBe(BUSY_MS);
    expect(nodeInterval(false, new Date(now).toISOString(), now)).toBe(1_000);
  });
});
