import { describe, expect, it, vi } from 'vitest';
import { screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import tr from '@/i18n/tr.json';
import { me, workspace } from '@/test/fixtures';
import { mockFetch, renderAt } from '@/test/render';

// The version comes from Git at build time; the tests fix one.
vi.mock('@/lib/release', async (original) => ({
  ...(await original<typeof import('@/lib/release')>()),
  RELEASE: {
    step: 12,
    version: 'v3.2.1',
    date: '2026-12-22',
    notes: [
      { step: 11, version: 'v3.2.0', date: '2026-12-21', tr: { title: 'Yeni ekran', body: 'Açıklama' }, en: { title: 'New screen', body: 'Text' } },
      { step: 8, version: 'v3.1.0', date: '2026-12-10', tr: { title: 'Eski iş', body: 'Eski açıklama' }, en: { title: 'Old', body: 'Text' } },
    ],
  },
}));

const open = async () => {
  mockFetch({ 'GET /api/auth/me': me, 'GET /api/workspace': workspace });
  const view = renderAt('/knowledge');
  const sidebar = await screen.findByTestId('sidebar');
  return { ...view, sidebar };
};

describe('the version at the foot of the menu', () => {
  it('announces a new version once and lists what is new', async () => {
    const user = userEvent.setup();
    window.localStorage.setItem('jeeta.release.told', '9');
    window.localStorage.setItem('jeeta.release.opened', '9');
    const { sidebar, unmount } = await open();
    expect(await screen.findByText('Jeeta yenilendi: v3.2.1')).toBeInTheDocument();
    expect(within(sidebar).getByTestId('release-dot')).toBeInTheDocument();
    await user.click(within(sidebar).getByRole('button', { name: 'Sürüm v3.2.1, yeni' }));
    const items = within(await screen.findByRole('dialog', { name: tr.release.news })).getAllByRole('listitem');
    // This version has no note of its own; what came since the last look is marked.
    expect(items.map((i) => within(i).getByRole('heading').textContent)).toEqual([tr.release.small, 'Yeni ekran', 'Eski iş']);
    expect(items.map((i) => within(i).queryByText(tr.release.new) !== null)).toEqual([true, true, false]);
    await waitFor(() => expect(screen.queryByText('Jeeta yenilendi: v3.2.1')).not.toBeInTheDocument());
    await user.keyboard('{Escape}');
    await waitFor(() => expect(screen.queryByTestId('release-dot')).not.toBeInTheDocument());
    unmount();

    const again = await open();
    expect(within(again.sidebar).getByRole('button', { name: 'Sürüm v3.2.1' })).toBeInTheDocument();
    expect(window.localStorage.getItem('jeeta.release.told')).toBe('12');
  });

  it('only marks the version when nothing was written about it', async () => {
    window.localStorage.setItem('jeeta.release.told', '11');
    const { sidebar } = await open();
    expect(within(sidebar).getByTestId('release-dot')).toBeInTheDocument();
    expect(screen.queryByText('Jeeta yenilendi: v3.2.1')).not.toBeInTheDocument();
  });

  it('opens the news from the phone drawer, which closes', async () => {
    const user = userEvent.setup();
    await open();
    await user.click(screen.getByRole('button', { name: tr.nav.label }));
    const drawer = await screen.findByRole('dialog');
    await user.click(within(drawer).getByRole('button', { name: /Sürüm v3/ }));
    expect(await screen.findByRole('dialog', { name: tr.release.news })).toBeInTheDocument();
    await waitFor(() => expect(screen.getAllByRole('dialog')).toHaveLength(1));
  });
});
