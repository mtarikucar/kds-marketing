import { describe, expect, it, vi } from 'vitest';
import { fireEvent, render, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import tr from '@/i18n/tr.json';
import type { Aspect, EditView } from '@/api/postsStudio';
import { MEDIA, videoEdit } from '@/test/postsStudio';
import { cropStyle, EditPreview, segmentAt, timeline } from './EditPreview';

// The preview of the merged view (design 2026-11-29 §5.7, §14.5): two stacked videos play the items
// in order between their in and out points, the next one loaded and seeked while the current plays;
// each framed by the aspect's crop; captions and overlays at their times; a fresh render instead.

const S = tr.postsStudio;
const video = (slot: 0 | 1) => screen.getByTestId(`preview-video-${slot}`) as HTMLVideoElement;

function show(edit: EditView = videoEdit(), aspect: Aspect = '9x16') {
  return render(<EditPreview edit={edit} media={MEDIA} aspect={aspect} aspects={['9x16', '16x9']} onAspect={vi.fn()} />);
}

describe('the timeline (pure)', () => {
  it('lays the live items end to end, skipping the removed', () => {
    const segments = timeline(videoEdit(), MEDIA);
    expect(segments.map((s) => [s.item.id, s.start, s.duration])).toEqual([['c1', 0, 4000], ['c2', 4000, 7000], ['c3', 11000, 4000]]);
    expect(segmentAt(segments, 0)).toBe(0);
    expect(segmentAt(segments, 4000)).toBe(1);
    expect(segmentAt(segments, 14_999)).toBe(2);
    expect(segmentAt(segments, 99_000)).toBe(2);
    expect(segmentAt([], 0)).toBe(-1);
  });

  it('frames a source by its crop with CSS alone', () => {
    expect(cropStyle({ x: 250, y: 0, w: 500, h: 1000 })).toMatchObject({ width: '200%', height: '100%', left: '-50%', top: '0%', objectFit: 'cover' });
    expect(cropStyle(null)).toMatchObject({ width: '100%', height: '100%', objectFit: 'cover' });
  });
});

describe('the player', () => {
  it('loads the first item at its in point and the next one seeked behind it', () => {
    show();
    expect(video(0).src).toContain('/files/m3');
    expect(video(0).currentTime).toBe(0);
    expect(video(0)).toHaveAttribute('data-active', 'true');
    expect(video(1).src).toContain('/files/m1');
    expect(video(1).currentTime).toBe(2);
    expect(video(1)).not.toHaveAttribute('data-active');
    expect(screen.getByTestId('preview-kind')).toHaveTextContent(S.preview.draft);
  });

  it('plays the items in order, each to its out point, preloading the one after', async () => {
    const user = userEvent.setup();
    const play = vi.spyOn(HTMLMediaElement.prototype, 'play');
    show();
    await user.click(screen.getByRole('button', { name: S.preview.play }));
    expect(play.mock.contexts.at(-1)).toBe(video(0));
    // The first clip reaches its out point: the second plays, the third waits in the first element.
    video(0).currentTime = 4;
    fireEvent.timeUpdate(video(0));
    expect(video(1)).toHaveAttribute('data-active', 'true');
    expect(play.mock.contexts.at(-1)).toBe(video(1));
    expect(video(0).src).toContain('/files/m2');
    expect(video(0).currentTime).toBe(1);
    // Short of its out point nothing moves on.
    video(1).currentTime = 8.5;
    fireEvent.timeUpdate(video(1));
    expect(video(1)).toHaveAttribute('data-active', 'true');
    video(1).currentTime = 9;
    fireEvent.timeUpdate(video(1));
    expect(video(0)).toHaveAttribute('data-active', 'true');
    // The last one ends: the player stops.
    video(0).currentTime = 5;
    fireEvent.timeUpdate(video(0));
    expect(screen.getByRole('button', { name: S.preview.play })).toBeInTheDocument();
  });

  it('frames each element by the crop of the item it holds', () => {
    show();
    expect(video(0).style.width).toBe('100%');
    expect(video(1).style.width.startsWith('316.4')).toBe(true);
    expect(video(1).style.left.startsWith('-108.2')).toBe(true);
  });

  it('draws the captions at their times and the overlays of the aspect', () => {
    const { unmount } = show();
    expect(screen.getByTestId('preview-cue')).toHaveTextContent('Yılbaşı için elde boyanır');
    fireEvent.change(screen.getByRole('slider', { name: S.preview.position }), { target: { value: '5000' } });
    expect(screen.getByTestId('preview-cue')).toHaveTextContent('Her kupa bir kez fırınlanır');
    expect(video(1)).toHaveAttribute('data-active', 'true');
    expect(video(1).currentTime).toBe(3);
    fireEvent.change(screen.getByRole('slider', { name: S.preview.position }), { target: { value: '12000' } });
    expect(screen.queryByText('Kadıköy · Cumartesi')).not.toBeInTheDocument();
    unmount();
    // The 16:9 render is fresh in the fixture: without it the timeline plays.
    show(videoEdit({ renders: {} }), '16x9');
    fireEvent.change(screen.getByRole('slider', { name: S.preview.position }), { target: { value: '12000' } });
    expect(screen.getByText('Kadıköy · Cumartesi')).toBeInTheDocument();
  });

  it('shows a hand change at once, from where it stood', () => {
    const { rerender } = show();
    const edit = videoEdit();
    rerender(<EditPreview edit={{ ...edit, items: [edit.items[1], edit.items[0], edit.items[2], edit.items[3]] }} media={MEDIA} aspect="9x16" aspects={['9x16']} onAspect={vi.fn()} />);
    expect(video(0).src).toContain('/files/m1');
    expect(video(0).currentTime).toBe(2);
  });

  it('plays the fresh render of the aspect instead, as Son hâli', () => {
    show(videoEdit({ renders: { '9x16': { material_id: 'r916', edit_revision: 14, fresh: true, by: 'agent' } } }));
    expect(screen.getByTestId('preview-render')).toHaveAttribute('src', '/files/r916?sig=a');
    expect(screen.getByTestId('preview-kind')).toHaveTextContent(S.preview.final);
    expect(screen.queryByTestId('preview-video-0')).not.toBeInTheDocument();
  });

  it('offers the aspects as chips', async () => {
    const user = userEvent.setup();
    const onAspect = vi.fn();
    render(<EditPreview edit={videoEdit()} media={MEDIA} aspect="9x16" aspects={['9x16', '16x9']} onAspect={onAspect} />);
    const group = screen.getByRole('group', { name: S.preview.aspect });
    expect(group.querySelector('[aria-pressed="true"]')).toHaveTextContent(S.aspect['9x16']);
    await user.click(screen.getByRole('button', { name: S.aspect['16x9'] }));
    expect(onAspect).toHaveBeenCalledWith('16x9');
  });
});
