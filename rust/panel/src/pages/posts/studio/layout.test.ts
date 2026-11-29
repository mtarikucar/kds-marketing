import { describe, expect, it } from 'vitest';
import { composedGraph, deliveredGraph, graphOf, legacyGraph, photoGraph, studioNode, undecidedGraph, videoNodes } from '@/test/postsStudio';
import { bounds, DESK, edgesOf, handlesOf, NODE_SIZE, PHONE, placeNodes, readingOrder } from './layout';
import { deskHeight, fitLine, READABLE_ZOOM, reveal, startOf } from './StudioCanvas';

// The canvas's pure layout (design 2026-11-29 §11.3, D32): the server's grid to pixels at fixed
// sizes, the phone's transposition, and the edges drawn from the node keys.

const at = (placed: ReturnType<typeof placeNodes>, id: string) => placed.find((p) => p.id === id)!;
const pairs = (edges: ReturnType<typeof edgesOf>) => edges.map((e) => `${e.source}->${e.target}${e.dashed ? ' (model)' : ''}`);

describe('the grid in pixels', () => {
  it('places a desk at column × 240 and lane × 80, with fixed sizes by node type', () => {
    const placed = placeNodes(videoNodes(), 'desk');
    expect(at(placed, 'source')).toMatchObject({ x: 0, y: 0, ...NODE_SIZE.stage, type: 'stage' });
    expect(at(placed, 'edit')).toMatchObject({ x: 4 * DESK.column, y: 0 });
    expect(at(placed, 'versions:9x16')).toMatchObject({ x: 7 * 240, y: -80 });
    expect(at(placed, 'versions:16x9')).toMatchObject({ x: 7 * 240, y: 80 });
    expect(at(placed, 'publish:16x9')).toMatchObject({ x: 8 * 240, y: 80, type: 'publish', ...NODE_SIZE.publish });
    // A model sub-node hangs at its stage's lane + 2, below it.
    expect(at(placed, 'model:edit:text')).toMatchObject({ x: 4 * 240, y: 160, type: 'model', width: 184, height: 56 });
  });

  it('stacks the models of one stage instead of drawing them over each other', () => {
    const nodes = [
      studioNode('voice', { column: 5 }),
      studioNode('model:voice:voice', { column: 5, lane: 2 }),
      studioNode('model:voice:music', { column: 5, lane: 2 }),
    ];
    const desk = placeNodes(nodes, 'desk');
    expect(at(desk, 'model:voice:music').y - at(desk, 'model:voice:voice').y).toBe(NODE_SIZE.model.height + 12);
    const phone = placeNodes(nodes, 'phone');
    expect(at(phone, 'model:voice:music').x).toBe(at(phone, 'model:voice:voice').x);
    expect(at(phone, 'model:voice:music').y).toBeGreaterThan(at(phone, 'model:voice:voice').y);
  });

  it('stacks a stage\'s further models, which the server puts a lane lower each, beside it on a phone', () => {
    const placed = placeNodes(videoNodes(), 'phone');
    const voice = at(placed, 'voice');
    const first = at(placed, 'model:voice:voice');
    const second = at(placed, 'model:voice:music');
    expect(first).toMatchObject({ x: 2 * PHONE.lane, y: voice.y });
    expect(second.x).toBe(first.x);
    expect(second.y - first.y).toBe(NODE_SIZE.model.height + 12);
    // The row is tall enough that the next stage does not meet them.
    expect(at(placed, 'cover').y).toBeGreaterThanOrEqual(second.y + NODE_SIZE.model.height);
    const desk = placeNodes(videoNodes(), 'desk');
    expect(at(desk, 'model:voice:music').y).toBe(3 * DESK.lane);
  });

  it('transposes a phone: columns become rows downward, branches and models sit side by side', () => {
    const placed = placeNodes(videoNodes(), 'phone');
    const source = at(placed, 'source');
    const idea = at(placed, 'idea');
    expect(source).toMatchObject({ x: 0, y: 0 });
    expect(idea.x).toBe(0);
    expect(idea.y).toBe(PHONE.row);
    // The two formats share a row, left and right of the line.
    const vertical = at(placed, 'versions:9x16');
    const horizontal = at(placed, 'versions:16x9');
    expect(vertical.y).toBe(horizontal.y);
    expect(vertical.x).toBe(-PHONE.lane);
    expect(horizontal.x).toBe(PHONE.lane);
    expect(horizontal.x - vertical.x).toBeGreaterThanOrEqual(NODE_SIZE.stage.width);
    // A model stands to the right of its stage, in its row.
    expect(at(placed, 'model:edit:text')).toMatchObject({ x: 2 * PHONE.lane, y: at(placed, 'edit').y });
    // The flow is taller than wide: it scrolls downward.
    const box = bounds(placed);
    expect(box.height).toBeGreaterThan(box.width);
  });

  it('meets edges left to right on a desk and top to bottom on a phone', () => {
    expect(handlesOf('stage', 'desk').map((h) => `${h.id}:${h.position}`)).toEqual(['in:left', 'out:right', 'model:bottom']);
    expect(handlesOf('stage', 'phone').map((h) => `${h.id}:${h.position}`)).toEqual(['in:top', 'out:bottom', 'model:right']);
    expect(handlesOf('model', 'desk').map((h) => `${h.id}:${h.position}`)).toEqual(['out:top']);
    expect(handlesOf('publish', 'phone').map((h) => `${h.id}:${h.position}`)).toEqual(['in:top']);
    const right = handlesOf('stage', 'desk')[1];
    expect(right).toMatchObject({ x: NODE_SIZE.stage.width - 1, y: NODE_SIZE.stage.height / 2 - 0.5, width: 1, height: 1 });
  });
});

describe('the edges', () => {
  it('draws the video line, a branch per format, its posts and the dashed models (§2.1)', () => {
    expect(pairs(edgesOf(graphOf().nodes, 'video'))).toEqual([
      'source->idea',
      'idea->script',
      'script->material',
      'material->edit',
      'edit->voice',
      'voice->cover',
      'cover->versions:9x16',
      'cover->versions:16x9',
      'versions:9x16->publish:9x16',
      'versions:16x9->publish:16x9',
      'model:material:video_gen->material (model)',
      'model:edit:text->edit (model)',
      'model:voice:voice->voice (model)',
      'model:voice:music->voice (model)',
    ]);
  });

  it('draws the photo line: image, then text, then the formats (§2.2)', () => {
    expect(pairs(edgesOf(photoGraph().nodes, 'photo'))).toEqual([
      'source->idea',
      'idea->material',
      'material->image',
      'image->text',
      'text->versions:1x1',
      'text->versions:4x5',
      'versions:1x1->publish:1x1',
      'versions:4x5->publish:4x5',
      'model:image:image_gen->image (model)',
      'model:image:image_edit->image (model)',
    ]);
  });

  it('draws an undecided production as source → idea → ? (D45)', () => {
    expect(pairs(edgesOf(undecidedGraph().nodes, 'undecided'))).toEqual(['source->idea', 'idea->undecided']);
  });

  it('links a legacy production’s posts to its line’s end, its line by what exists (§2.3: no format branch yet)', () => {
    expect(pairs(edgesOf(legacyGraph().nodes, 'video'))).toEqual([
      'source->idea',
      'idea->script',
      'script->material',
      'material->edit',
      'edit->publish:slot:s-legacy',
      'edit->publish:slot:s-legacy-tt',
    ]);
  });

  it('links a composed production’s post to its format branch', () => {
    expect(pairs(edgesOf(composedGraph().nodes, 'photo')).slice(-2)).toEqual(['text->versions:1x1', 'versions:1x1->publish:slot:s-composed']);
  });

  it('links posts after delivery to the branch of their aspect, and with no branch to the line’s end', () => {
    const delivered = [
      studioNode('cover', { column: 6 }),
      studioNode('versions:9x16', { column: 7, lane: -1 }),
      studioNode('versions:16x9', { column: 7, lane: 1 }),
      studioNode('publish:slot:a', { column: 8, lane: 3, aspect: '9x16', row_id: 'slot:a' }),
      studioNode('publish:slot:b', { column: 8, lane: 1, aspect: '16x9', row_id: 'slot:b' }),
    ];
    expect(pairs(edgesOf(delivered, 'video')).slice(-2)).toEqual(['versions:9x16->publish:slot:a', 'versions:16x9->publish:slot:b']);
    const bare = [studioNode('edit', { column: 4 }), studioNode('publish:slot:c', { column: 5, row_id: 'slot:c' })];
    expect(pairs(edgesOf(bare, 'video'))).toEqual(['edit->publish:slot:c']);
  });

  it('never links a model whose stage the graph has not', () => {
    expect(edgesOf([studioNode('model:cover:image_gen', { column: 6, lane: 2 })], 'video')).toEqual([]);
  });
});

describe('a desk’s view of the line', () => {
  const desk = (nodes = videoNodes()) => placeNodes(nodes, 'desk');

  it('fits a line whole and centred when it reads at 0.6 or more, the canvas as tall as the line', () => {
    const short = { x: 0, y: 0, width: 664, height: 72 };
    expect(fitLine(short, 1000, 400)).toEqual({ x: (1000 - 664) / 2, y: 24 + (400 - 24 - 56 - 72) / 2, zoom: 1 });
    // The video's line (2104 px) fits whole at 0.6 in a canvas 1310 wide.
    const box = bounds(desk());
    const view = fitLine(box, 1400, deskHeight(box, 1400));
    expect(view.zoom).toBeCloseTo((1400 - 48) / 2104);
    expect(view.x + box.x * view.zoom).toBeCloseTo(24);
    expect(view.x + (box.x + box.width) * view.zoom).toBeCloseTo(1400 - 24);
    expect(deskHeight(box, 1400)).toBe(Math.ceil(box.height * view.zoom + 48 + 56));
  });

  it('starts a line too long for 0.6 at its first node not done, the rest a pan away, never past its end', () => {
    const placed = desk();
    const box = bounds(placed);
    const start = startOf(placed)!;
    // Ham çekim, Fikir, Senaryo and Malzeme are done: the line starts at Kurgu.
    expect(start.id).toBe('edit');
    const view = fitLine(box, 726, deskHeight(box, 726), start.x);
    expect(view.zoom).toBe(READABLE_ZOOM);
    expect(view.x + start.x * view.zoom).toBeCloseTo(24);
    // A delivered line starts at its posts, but shows as much of it as the canvas holds.
    const delivered = desk(deliveredGraph().nodes);
    const end = bounds(delivered);
    const late = fitLine(end, 1166, deskHeight(end, 1166), startOf(delivered)!.x);
    expect(late.x + (end.x + end.width) * late.zoom).toBeCloseTo(1166 - 24);
    // All done and too long: from its start.
    expect(startOf(desk(videoNodes().map((n) => ({ ...n, status: 'done_agent' as const }))))!.id).toBe('source');
  });

  it('brings an opened node into view, moving no more than it must', () => {
    const view = { x: -400, y: 0, zoom: 0.5 };
    const rect = { x: 0, y: 0, width: 184, height: 72 };
    // At the left edge it comes to the margin; already in view it stays.
    expect(reveal(view, rect, 700, 300)).toEqual({ x: 24, y: 24, zoom: 0.5 });
    expect(reveal({ x: 100, y: 50, zoom: 0.5 }, rect, 700, 300)).toEqual({ x: 100, y: 50, zoom: 0.5 });
    // Past the right edge it comes back just inside.
    expect(reveal({ x: 0, y: 50, zoom: 0.5 }, { ...rect, x: 1400 }, 700, 300).x).toBe(700 - 24 - 1584 * 0.5);
  });
});

it('reads the line first, then the models', () => {
  expect(readingOrder(videoNodes()).map((n) => n.id).slice(-4)).toEqual(['model:material:video_gen', 'model:edit:text', 'model:voice:voice', 'model:voice:music']);
});
