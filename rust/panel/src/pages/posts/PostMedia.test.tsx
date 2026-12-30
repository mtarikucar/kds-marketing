import { describe, expect, it } from 'vitest';
import { fireEvent, render, screen, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import en from '@/i18n/en.json';
import type { Cover } from '@/api/postsPage';
import { postRow } from '@/test/postsPage';
import { PostMedia } from './PostMedia';
import { Thumb } from './PostsTable';
import { SlidePicker } from './SlidePicker';

const M = en.postsPage.media;
const pic = (id: string, url: string): Cover => ({ material_id: id, mime: 'image/jpeg', preview_url: url, preview_expires_at: null, ai_generated: false });
const row = postRow('slot:m', { title: 'Örnek görsel' });

describe('a file that cannot be signed (preview_url: null)', () => {
  // The server answers a row's cover and a post's materials with no address when the stored file
  // cannot be signed (gone from the store): the placeholder, never an image or a request to "null".
  const gone = (id: string, mime = 'image/jpeg'): Cover => ({ material_id: id, mime, preview_url: null, preview_expires_at: null, ai_generated: false });

  it('a row’s cover draws the format’s icon', () => {
    const { container } = render(<Thumb cover={gone('m1', 'video/mp4')} format="reel" seconds={12} />);
    expect(container.querySelector('img, video')).toBeNull();
    expect(container.querySelector('svg')).not.toBeNull();
    expect(container.innerHTML).not.toContain('null');
  });

  it('a row’s cover shows the small copy, and the file as it is when that cannot be read', () => {
    const { container } = render(<Thumb cover={{ ...pic('m1', '/whole.jpg'), small_url: '/small.jpg' }} format="feed_post" />);
    const shown = () => container.querySelector('img')?.getAttribute('src');
    expect(shown()).toBe('/small.jpg');
    fireEvent.error(container.querySelector('img')!);
    expect(shown()).toBe('/whole.jpg');
    fireEvent.error(container.querySelector('img')!);
    expect(shown()).toBeUndefined();
  });

  it('a slide to pick shows the small copy, and the file as it is when that cannot be read', () => {
    const slide = { url: '/small.jpg', fallback: '/whole.jpg', video: false };
    const { container } = render(<SlidePicker slides={[slide, slide]} picked={[]} onPick={() => {}} />);
    const img = container.querySelector('img')!;
    fireEvent.error(img);
    expect(img.getAttribute('src')).toBe('/whole.jpg');
    expect(img.hidden).toBe(false);
    fireEvent.error(img);
    expect(img.hidden).toBe(true);
  });

  it('a post’s materials draw the placeholder, one of them or all', () => {
    const { container, rerender } = render(<PostMedia row={row} materials={[gone('m1')]} loading={false} />);
    expect(container.querySelector('img, video')).toBeNull();
    expect(container.innerHTML).not.toContain('null');
    // One signed, one not: the signed one shows, the other stands as the placeholder.
    rerender(<PostMedia row={row} materials={[pic('m1', '/a.jpg'), gone('m2', 'video/mp4')]} loading={false} />);
    expect(container.querySelectorAll('img')).toHaveLength(1);
    expect(container.querySelector('video')).toBeNull();
    expect(container.innerHTML).not.toContain('null');
  });
});

describe('PostMedia', () => {
  it('tries a picture again once a later read gives it a fresh address', () => {
    const { rerender } = render(<PostMedia row={row} materials={[pic('m1', '/old.jpg')]} loading={false} />);
    const media = screen.getByRole('region', { name: M.label });
    fireEvent.error(within(media).getByRole('img', { name: 'Örnek görsel' }));
    // The expired address: the placeholder, no broken image.
    expect(within(media).queryByRole('img', { name: 'Örnek görsel' })).not.toBeInTheDocument();
    rerender(<PostMedia row={row} materials={[pic('m1', '/fresh.jpg')]} loading={false} />);
    expect(within(media).getByRole('img', { name: 'Örnek görsel' })).toHaveAttribute('src', '/fresh.jpg');
  });

  it('shows the full-size picture from the current read, and says when it cannot be opened', async () => {
    const user = userEvent.setup();
    const slides = (v: string) => [pic('m1', `/a-${v}.jpg`), pic('m2', `/b-${v}.jpg`)];
    const { rerender } = render(<PostMedia row={row} materials={slides('1')} loading={false} />);
    await user.click(screen.getByRole('button', { name: `${M.slide.replace('{{n}}', '2').replace('{{count}}', '2')} · ${M.full}` }));
    const dialog = await screen.findByRole('dialog');
    expect(within(dialog).getByRole('img', { name: 'Örnek görsel' })).toHaveAttribute('src', '/b-1.jpg');
    // A refetch signs the files again: the open view follows the new address of the same slide.
    rerender(<PostMedia row={row} materials={slides('2')} loading={false} />);
    expect(within(dialog).getByRole('img', { name: 'Örnek görsel' })).toHaveAttribute('src', '/b-2.jpg');
    fireEvent.error(within(dialog).getByRole('img', { name: 'Örnek görsel' }));
    expect(within(dialog).getByRole('status')).toHaveTextContent(M.failed);
    rerender(<PostMedia row={row} materials={slides('3')} loading={false} />);
    expect(within(dialog).getByRole('img', { name: 'Örnek görsel' })).toHaveAttribute('src', '/b-3.jpg');
  });
});
