import { describe, expect, it, vi } from 'vitest';
import { fireEvent, render, screen } from '@testing-library/react';
import tr from '@/i18n/tr.json';
import { MEDIA } from '@/test/postsStudio';
import { CropEditor, defaultCrop, moveCrop, resizeCrop } from './CropEditor';

// The framing of one aspect over a picture (design 2026-11-29 §6.2, §11.5, §14.5): locked to the
// aspect, moved and resized by pointer and keys, `frame_set` on release.

const label = tr.postsStudio.crop.label.replace('{{aspect}}', tr.postsStudio.aspect['4x5']);

describe('the crop (pure)', () => {
  it('starts as the largest crop of the aspect, centred', () => {
    expect(defaultCrop('9x16', 16 / 9)).toEqual({ x: 342, y: 0, w: 316, h: 1000 });
    expect(defaultCrop('16x9', 1)).toEqual({ x: 0, y: 219, w: 1000, h: 563 });
    expect(defaultCrop('1x1', 1)).toEqual({ x: 0, y: 0, w: 1000, h: 1000 });
  });

  it('keeps the aspect when resized, and stays inside the frame', () => {
    const crop = { x: 100, y: 0, w: 800, h: 1000 };
    expect(resizeCrop(crop, 400, '4x5', 1)).toEqual({ x: 100, y: 0, w: 400, h: 500 });
    expect(resizeCrop(crop, 2000, '4x5', 1)).toEqual({ x: 100, y: 0, w: 800, h: 1000 });
    expect(resizeCrop(crop, 1, '4x5', 1).w).toBeGreaterThanOrEqual(50);
    expect(moveCrop(crop, 500, -50)).toEqual({ x: 200, y: 0, w: 800, h: 1000 });
    expect(moveCrop(crop, -500, 0).x).toBe(0);
  });

  it('never reaches past the frame, whatever the size, place, aspect and source', () => {
    for (const aspect of ['9x16', '4x5', '1x1', '16x9'] as const) {
      for (const ratio of [9 / 16, 0.8, 1, 4 / 3, 16 / 9]) {
        for (let y = 0; y < 1000; y += 37) {
          for (let x = 0; x < 1000; x += 41) {
            for (const w of [50, 333, 789, 1200]) {
              const out = resizeCrop({ x, y, w: 100, h: 100 }, w, aspect, ratio);
              if (out.x + out.w > 1000 || out.y + out.h > 1000) {
                // Only the 50-permille floor may push past a frame too small for it.
                expect(Math.min(out.w, out.h)).toBeLessThanOrEqual(50 * Math.max(1, ratio / 0.5625));
              }
            }
          }
        }
      }
    }
    expect(resizeCrop({ x: 0, y: 13, w: 700, h: 875 }, 2000, '4x5', 1)).toEqual({ x: 0, y: 13, w: 789, h: 987 });
  });
});

describe('the editor', () => {
  it('moves by the arrow keys (faster with Shift) and resizes with + and −, committing on release', () => {
    const onCommit = vi.fn();
    render(<CropEditor media={MEDIA.p1} aspect="4x5" crop={{ x: 100, y: 0, w: 800, h: 1000 }} onCommit={onCommit} />);
    const rect = screen.getByRole('group', { name: label });
    rect.focus();
    fireEvent.keyDown(rect, { key: 'ArrowRight' });
    expect(onCommit).not.toHaveBeenCalled();
    fireEvent.keyUp(rect, { key: 'ArrowRight' });
    expect(onCommit).toHaveBeenLastCalledWith({ x: 110, y: 0, w: 800, h: 1000 });
    fireEvent.keyDown(rect, { key: 'ArrowLeft', shiftKey: true });
    fireEvent.keyUp(rect, { key: 'ArrowLeft' });
    expect(onCommit).toHaveBeenLastCalledWith({ x: 60, y: 0, w: 800, h: 1000 });
    fireEvent.keyDown(rect, { key: '-' });
    fireEvent.keyUp(rect, { key: '-' });
    expect(onCommit).toHaveBeenLastCalledWith({ x: 60, y: 0, w: 790, h: 987 });
  });

  it('moves with the pointer and commits when let go', () => {
    const onCommit = vi.fn();
    render(<CropEditor media={MEDIA.p1} aspect="4x5" crop={{ x: 0, y: 0, w: 800, h: 1000 }} onCommit={onCommit} />);
    const rect = screen.getByRole('group', { name: label });
    const box = rect.parentElement!;
    box.getBoundingClientRect = () => ({ top: 0, left: 0, width: 200, height: 200, right: 200, bottom: 200, x: 0, y: 0, toJSON: () => ({}) });
    fireEvent.pointerDown(rect, { pointerId: 1, clientX: 50, clientY: 50 });
    fireEvent.pointerMove(box, { pointerId: 1, clientX: 70, clientY: 50 });
    expect(rect).toHaveAttribute('data-crop', '100,0,800,1000');
    fireEvent.pointerUp(box, { pointerId: 1, clientX: 70, clientY: 50 });
    expect(onCommit).toHaveBeenCalledWith({ x: 100, y: 0, w: 800, h: 1000 });
  });

  it('shows the agent’s crop or the default, and takes no change when disabled', () => {
    const onCommit = vi.fn();
    render(<CropEditor media={MEDIA.p1} aspect="4x5" crop={null} disabled onCommit={onCommit} />);
    const rect = screen.getByRole('group', { name: label });
    expect(rect).toHaveAttribute('data-crop', '100,0,800,1000');
    fireEvent.keyDown(rect, { key: 'ArrowRight' });
    fireEvent.keyUp(rect, { key: 'ArrowRight' });
    expect(onCommit).not.toHaveBeenCalled();
  });
});
