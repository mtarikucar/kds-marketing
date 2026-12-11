import { describe, expect, it, vi } from 'vitest';
import { fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import tr from '@/i18n/tr.json';
import type { EditView } from '@/api/postsStudio';
import { delayed, mockFetch, renderAt, withStatus } from '@/test/render';
import { setViewport } from '@/test/postsPage';
import { AREA, EDIT, graphOf, MEDIA, nodePath, photoEdit, studioAnswers, videoEdit } from '@/test/postsStudio';
import { ClipList, maker } from './ClipList';
import { applyLocal, mergeChanged } from './queries';

// Each test mounts the whole page (its lazy studio chunk too): a busy machine needs more than five seconds.
vi.setConfig({ testTimeout: 20_000 });

// The clip list (design 2026-11-29 §11.5, §14.5): trim with the slider and its keys, move by
// buttons, keys and the handle, remove and `Geri al`, replace, unlock — each sends the values the
// person saw (`expect`); and over the page, a change shows at once and an `edit_changed` answer
// reads the document again.

const S = tr.postsStudio;

function setup(edit: EditView = videoEdit(), props: Partial<Parameters<typeof ClipList>[0]> = {}) {
  const send = vi.fn();
  render(<ClipList edit={edit} media={MEDIA} choices={['m1', 'm2', 'm3', 'm4']} kind="video" canEdit send={send} {...props} />);
  return send;
}
const row = (id: string) => document.querySelector<HTMLElement>(`[data-item="${id}"]`)!;

describe('the rows', () => {
  it('say each clip, where it sits in the output and who made it as it is', () => {
    setup();
    expect(within(row('c1')).getByText('Açılış: boyama masası')).toBeInTheDocument();
    expect(within(row('c1')).getByText('0:00–0:04')).toBeInTheDocument();
    expect(within(row('c1')).getByTestId('clip-maker')).toHaveTextContent(S.clip.agent);
    expect(within(row('c2')).getByText('0:04–0:11')).toBeInTheDocument();
    expect(within(row('c2')).getByTestId('clip-maker')).toHaveTextContent(S.clip.trimmed);
    expect(within(row('c3')).getByTestId('clip-maker')).toHaveTextContent(S.clip.moved);
    expect(within(row('c4')).getByText(S.clip.removed)).toBeInTheDocument();
    expect(maker({ ...videoEdit().items[0], locked: ['material', 'in_ms'] })).toBe('replaced');
  });

  it('offer no change to a viewer without the right', () => {
    setup(videoEdit(), { canEdit: false });
    expect(screen.queryByRole('button', { name: /Kaldır|Yukarı|Geri al/ })).not.toBeInTheDocument();
    for (const thumb of screen.getAllByRole('slider')) expect(thumb).toHaveAttribute('data-disabled');
  });
});

describe('the changes', () => {
  it('trim with the slider’s keys, naming the values the person saw', async () => {
    const user = userEvent.setup();
    const send = setup();
    const head = within(within(row('c1')).getByRole('group', { name: `1. klip: ${S.clip.range}` })).getByRole('slider', { name: S.clip.head });
    head.focus();
    await user.keyboard('{ArrowRight}');
    expect(send).toHaveBeenLastCalledWith([{ op: 'trim', item: 'c1', in_ms: 100, expect: { in_ms: 0, out_ms: 4000 } }]);
    const tail = within(row('c2')).getByRole('slider', { name: S.clip.tail });
    expect(tail).toHaveAttribute('aria-valuetext', '0:09');
    tail.focus();
    await user.keyboard('{ArrowLeft}');
    expect(send).toHaveBeenLastCalledWith([{ op: 'trim', item: 'c2', out_ms: 8900, expect: { in_ms: 2000, out_ms: 9000 } }]);
  });

  it('move by the buttons and by the handle’s arrow keys, each with the place it saw', async () => {
    const user = userEvent.setup();
    const send = setup();
    expect(within(row('c1')).getByRole('button', { name: `1. klip: ${S.clip.up}` })).toBeDisabled();
    // A removed clip has no place to move; the last live one goes no lower.
    expect(within(row('c4')).queryByRole('button', { name: /Aşağı/ })).not.toBeInTheDocument();
    expect(within(row('c3')).getByRole('button', { name: `4. klip: ${S.clip.down}` })).toBeDisabled();
    await user.click(within(row('c2')).getByRole('button', { name: `2. klip: ${S.clip.up}` }));
    expect(send).toHaveBeenLastCalledWith([{ op: 'move', item: 'c2', after: null, expect: 'c1' }]);
    await user.click(within(row('c1')).getByRole('button', { name: `1. klip: ${S.clip.down}` }));
    expect(send).toHaveBeenLastCalledWith([{ op: 'move', item: 'c1', after: 'c2', expect: null }]);
    // Up from the last clip passes the removed one: it then follows the first.
    fireEvent.keyDown(within(row('c3')).getByRole('button', { name: `4. klip: ${S.clip.drag}` }), { key: 'ArrowUp' });
    expect(send).toHaveBeenLastCalledWith([{ op: 'move', item: 'c3', after: 'c1', expect: 'c2' }]);
  });

  it('move by dragging the handle to another row', () => {
    const send = setup();
    document.querySelectorAll<HTMLElement>('li[data-item]').forEach((li, i) => {
      li.getBoundingClientRect = () => ({ top: i * 60, height: 60, bottom: i * 60 + 60, left: 0, right: 300, width: 300, x: 0, y: i * 60, toJSON: () => ({}) });
    });
    const handle = within(row('c1')).getByRole('button', { name: `1. klip: ${S.clip.drag}` });
    fireEvent.pointerDown(handle, { button: 0, pointerId: 1, clientY: 30 });
    fireEvent.pointerMove(handle, { pointerId: 1, clientY: 230 });
    fireEvent.pointerUp(handle, { pointerId: 1, clientY: 230 });
    expect(send).toHaveBeenLastCalledWith([{ op: 'move', item: 'c1', after: 'c3', expect: null }]);
  });

  it('remove with ×, and bring back with Geri al', async () => {
    const user = userEvent.setup();
    const send = setup();
    await user.click(within(row('c3')).getByRole('button', { name: `4. klip: ${S.clip.remove}` }));
    expect(send).toHaveBeenLastCalledWith([{ op: 'remove', item: 'c3', expect: false }]);
    await user.click(within(row('c4')).getByRole('button', { name: S.clip.undo }));
    // `restore` names no expect: the server refuses one.
    expect(send).toHaveBeenLastCalledWith([{ op: 'restore', item: 'c4' }]);
  });

  it('replace from the area’s files, naming the source it saw', async () => {
    const user = userEvent.setup();
    const send = setup();
    await user.click(within(row('c2')).getByRole('button', { name: `2. klip: ${S.clip.more}` }));
    await user.click(await screen.findByRole('menuitem', { name: S.clip.replace }));
    const dialog = await screen.findByRole('dialog', { name: S.clip.pick });
    expect(within(dialog).queryByRole('button', { name: 'Masa başında boyama' })).not.toBeInTheDocument();
    await user.click(within(dialog).getByRole('button', { name: 'Fırının kapağı açılıyor' }));
    expect(send).toHaveBeenLastCalledWith([{
      op: 'replace', item: 'c2', material_id: 'm2', in_ms: 0, out_ms: 7000,
      expect: { material_id: 'm1', in_ms: 2000, out_ms: 9000 },
    }]);
  });

  it('give a locked clip back to the agent with Kilidi aç, every field the person holds', async () => {
    const user = userEvent.setup();
    const send = setup();
    await user.click(within(row('c2')).getByRole('button', { name: `2. klip: ${S.clip.more}` }));
    await user.click(await screen.findByRole('menuitem', { name: S.clip.unlock }));
    expect(send).toHaveBeenLastCalledWith([
      { op: 'unlock', target: { kind: 'item', id: 'c2' }, field: 'in_ms' },
      { op: 'unlock', target: { kind: 'item', id: 'c2' }, field: 'out_ms' },
    ]);
  });

  it('list a carousel’s pictures; a click selects one', async () => {
    const user = userEvent.setup();
    const onSelect = vi.fn();
    setup(photoEdit(), { kind: 'photo', selected: 'k1', onSelect });
    expect(screen.queryByRole('slider')).not.toBeInTheDocument();
    expect(within(row('k1')).getByTestId('clip-maker')).toHaveTextContent(S.candidates.youPicked);
    await user.click(screen.getByRole('button', { name: '2. görsel · Tabak' }));
    expect(onSelect).toHaveBeenCalledWith('k2');
  });
});

describe('a change on the page', () => {
  it('shows at once, before the server answers, as the server will apply it', () => {
    const edit = videoEdit();
    const trimmed = applyLocal(edit, { op: 'trim', item: 'c1', out_ms: 3000, expect: { in_ms: 0, out_ms: 4000 } });
    expect(trimmed.items[0]).toMatchObject({ out_ms: 3000, locked: ['out_ms'] });
    const moved = applyLocal(edit, { op: 'move', item: 'c3', after: null, expect: 'c2' });
    expect(moved.items.map((i) => i.id)).toEqual(['c3', 'c1', 'c2', 'c4']);
    expect(applyLocal(edit, { op: 'remove', item: 'c1', expect: false }).items[0].removed).toBe(true);
    expect(applyLocal(edit, { op: 'restore', item: 'c4' }).items[2]).toMatchObject({ id: 'c4', removed: false, locked: [] });
    expect(applyLocal(edit, { op: 'proposal_dismiss', proposal: 'p15.0' }).proposals).toEqual([]);
    expect(applyLocal(edit, { op: 'caption_edit', target: { kind: 'cue', id: 'q1' }, text: 'Yeni', expect: 'x' }).captions[0]).toMatchObject({ text: 'Yeni', locked: true });
    expect(applyLocal(edit, { op: 'caption_edit', target: { kind: 'voice' }, text: 'Ses', expect: 'x' }).voice).toEqual({ text: 'Ses', locked: true });
    expect(applyLocal(edit, { op: 'lock', target: { kind: 'item', id: 'c1' }, field: 'in_ms', expect: 0 }).items[0].locked).toEqual(['in_ms']);
    expect(applyLocal(edit, { op: 'unlock', target: { kind: 'cue', id: 'q2' }, field: 'text' }).captions[1].locked).toBe(false);
  });

  it('puts the server’s merged view on screen when it answers edit_changed, keeping each line’s locks', () => {
    const edit = videoEdit();
    const merged = mergeChanged(edit, {
      kind: 'video',
      aspects: ['9x16', '16x9'],
      items: [
        { id: 'c3', material_id: 'm2', in_ms: 1000, out_ms: 4000, label: 'Fırının kapağı açılıyor' },
        { id: 'c1', material_id: 'm3', in_ms: 0, out_ms: 4000, label: 'Açılış: boyama masası' },
        { id: 'c2', material_id: 'm1', in_ms: 2000, out_ms: 9000, label: 'Fırça kupanın kenarında' },
      ],
      removed: [{ id: 'c4' }],
      captions: [{ id: 'q1', start_ms: 0, end_ms: 2500, text: 'Elde boyandı' }],
      voice: { text: 'Yeni ses' },
    });
    expect(merged.items.map((i) => [i.id, i.removed])).toEqual([['c3', false], ['c1', false], ['c2', false], ['c4', true]]);
    expect(merged.items[0]).toMatchObject({ out_ms: 4000, locked: ['after'] });
    expect(merged.captions).toEqual([{ id: 'q1', start_ms: 0, end_ms: 2500, text: 'Elde boyandı', locked: false }]);
    expect(merged.voice).toEqual({ text: 'Yeni ses', locked: false });
  });

  it('removes a clip in the list and the preview at once, then reads again; an edit_changed answer reads the document again', async () => {
    const user = userEvent.setup();
    setViewport('desk');
    const calls = mockFetch(studioAnswers(graphOf(), {}, {
      [`POST /api/content/edits/${EDIT}/commands`]: delayed(300, withStatus(409, { code: 'CONFLICT', message: 'edit_changed', details: { reason: 'edit_changed', revision: 15, merged: { kind: 'video', aspects: ['9x16', '16x9'], items: [{ id: 'c2', material_id: 'm1', in_ms: 2000, out_ms: 9000, label: 'Fırça kupanın kenarında' }, { id: 'c1', material_id: 'm3', in_ms: 0, out_ms: 4000, label: 'Açılış: boyama masası' }], removed: [], captions: [] } } })),
    }));
    renderAt(`/content?studio=${AREA}&node=edit`);
    const panel = await screen.findByRole('complementary', { name: S.panel.label }, { timeout: 5000 });
    await within(panel).findByRole('heading', { name: S.history.title }, { timeout: 5000 });
    const reads = () => calls.filter((c) => c.method === 'GET' && c.path === nodePath('edit')).length;
    const before = reads();
    await user.click(within(panel).getByRole('button', { name: `1. klip: ${S.clip.remove}` }));
    // At once: the row says it is removed before any answer.
    expect(within(panel.querySelector<HTMLElement>('[data-item="c1"]')!).getByText(S.clip.removed)).toBeInTheDocument();
    expect(calls.find((c) => c.method === 'POST' && c.path === `/api/content/edits/${EDIT}/commands`)?.body).toMatchObject({ expected_revision: 14 });
    // The server's merged view comes on screen at once (c2 now first), then the node is read again.
    await waitFor(() => expect(panel.querySelector('[data-item]')?.getAttribute('data-item')).toBe('c2'), { timeout: 3000 });
    await waitFor(() => expect(reads()).toBeGreaterThan(before), { timeout: 3000 });
    expect(await screen.findByText(S.refusals.edit_changed)).toBeInTheDocument();
  });
});
