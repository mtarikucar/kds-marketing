import { describe, expect, it, vi } from 'vitest';
import { screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import tr from '@/i18n/tr.json';
import { mockFetch, renderAt } from '@/test/render';
import { setViewport } from '@/test/postsPage';
import { AREA, graphOf, studioAnswers } from '@/test/postsStudio';

// A tab opened before a deploy asks for the studio's chunk under its old name; the new build no
// longer has it and its import fails. The page offers a reload instead of going blank.
vi.mock('./posts/studio/StudioView', () => {
  throw new Error('Failed to fetch dynamically imported module: /assets/StudioView-old.js');
});

vi.setConfig({ testTimeout: 20_000 });

describe('the studio’s chunk gone after a deploy', () => {
  it('offers a reload instead of a blank page', async () => {
    const user = userEvent.setup();
    const reload = vi.fn();
    vi.spyOn(window, 'location', 'get').mockReturnValue({ ...window.location, reload } as Location);
    vi.spyOn(console, 'error').mockImplementation(() => {});
    setViewport('desk');
    mockFetch(studioAnswers(graphOf()));
    renderAt(`/content?studio=${AREA}`);
    expect(await screen.findByText(tr.postsStudio.reload.line, {}, { timeout: 5000 })).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: tr.postsStudio.reload.button }));
    expect(reload).toHaveBeenCalled();
  });
});
