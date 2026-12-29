import { describe, expect, it, vi } from 'vitest';
import { screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import en from '@/i18n/en.json';
import type { TFunction } from 'i18next';
import i18n from '@/i18n/config';
import type { WorkItem } from '@/api/types';
import { workItemLink, workItemText } from '@/lib/workItems';
import { mockFetch, renderAt } from '@/test/render';
import { postRow, postsAnswers, postsOut, setViewport, wait } from '@/test/postsPage';
import { AREA, graphOf, studioAnswers } from '@/test/postsStudio';

// Each test mounts the whole page (its lazy studio chunk too): a busy machine needs more than five seconds.
vi.setConfig({ testTimeout: 20_000 });

// Paylaşımlar' ways into the studio (design 2026-11-29 §10.5, §10.6, §11.1, §14.5): the post
// panel's `Stüdyoda aç`, the two new row waits that point at it, and the home items' links.

const P = en.postsPage;
const panel = () => screen.findByRole('complementary', { name: P.panel.label }, { timeout: 5000 });

const rows = [
  postRow('content:area-g', {
    title: 'Yeni yıl kupaları',
    kind: 'content',
    area_id: 'area-g',
    status: 'waiting_you',
    waits: [wait('step_approval', { node: 'script' })],
    actions: { studio: { project_id: 'area-g' } },
  }),
  postRow('content:area-c', {
    title: 'Fırın günlüğü',
    kind: 'content',
    area_id: 'area-c',
    status: 'waiting_you',
    waits: [wait('edit_conflict')],
    actions: { studio: { project_id: 'area-c' } },
  }),
  postRow(`slot:s-plain`, { title: 'Atölyeden bir gün', area_id: AREA, actions: { studio: { project_id: AREA } } }),
  postRow('slot:s-social', { title: 'Yalnız hesaplar', area_id: 'area-z', actions: {} }),
  postRow('content:area-n', {
    title: 'Hesaplara bakan biri',
    kind: 'content',
    area_id: 'area-n',
    status: 'waiting_you',
    waits: [wait('step_approval', { node: 'script' })],
    actions: {},
  }),
];

function open(path = '/posts') {
  setViewport('desk');
  const data = postsOut({ rows });
  const calls = mockFetch({ ...studioAnswers(graphOf()), ...postsAnswers(data) });
  return { calls, ...renderAt(path) };
}

describe('the two waits of the studio', () => {
  it('a guided step: its pill, the step it names and Stüdyoda aç at that node', async () => {
    open('/content?content=area-g');
    const p = await panel();
    expect(await within(p).findByText('Script is waiting for your approval.')).toBeInTheDocument();
    expect(within(p).getAllByText(P.waits.step_approval.status).length).toBeGreaterThan(0);
    const links = within(p).getAllByRole('link', { name: P.actions.studio });
    expect(links.map((l) => l.getAttribute('href'))).toContain('/content?studio=area-g&node=script');
  });

  it('offers no way into the studio where the server gives none, a wait naming it or not', async () => {
    open('/content?content=area-n');
    const p = await panel();
    expect(await within(p).findByText('Script is waiting for your approval.')).toBeInTheDocument();
    expect(within(p).queryByRole('link', { name: P.actions.studio })).not.toBeInTheDocument();
  });

  it('a lost change: its pill, the sentence and Stüdyoda aç', async () => {
    open('/content?content=area-c');
    const p = await panel();
    expect(await within(p).findByText(P.waits.edit_conflict.sentence)).toBeInTheDocument();
    expect(within(p).getAllByText(P.waits.edit_conflict.status).length).toBeGreaterThan(0);
    expect(within(p).getAllByRole('link', { name: P.actions.studio }).map((l) => l.getAttribute('href'))).toContain('/content?studio=area-c');
  });
});

describe('Stüdyoda aç on the post panel', () => {
  it('opens the studio of the post’s production in place of the table', async () => {
    const user = userEvent.setup();
    const { router } = open('/social?slot=s-plain');
    const p = await panel();
    await user.click(await within(p).findByRole('link', { name: P.actions.studio }));
    await waitFor(() => expect(router.state.location.search).toBe(`?studio=${AREA}`));
    expect(await screen.findByRole('heading', { level: 1, name: 'Yılbaşı kupası atölyesi' }, { timeout: 5000 })).toBeInTheDocument();
    expect(screen.queryByRole('region', { name: P.table.label })).not.toBeInTheDocument();
    // The header's buttons stay.
    expect(within(screen.getByRole('main')).getByRole('button', { name: P.header.settings })).toBeInTheDocument();
  });

  it('is not offered where the server gives no way in (a viewer with only social permissions)', async () => {
    open('/social?slot=s-social');
    const p = await panel();
    await within(p).findByRole('heading', { name: 'Yalnız hesaplar' });
    expect(within(p).queryByRole('link', { name: P.actions.studio })).not.toBeInTheDocument();
  });
});

describe('the home items', () => {
  it('link a guided step to its node and a lost change to the studio', () => {
    const step = { kind: 'content_step_approval', project_id: 'area-g', node: 'versions:9x16', priority: 2, hint: '' } as unknown as WorkItem;
    const conflict = { kind: 'content_edit_conflict', project_id: 'area-c', edit_id: 'e1', priority: 2, hint: '' } as unknown as WorkItem;
    expect(workItemLink(step)).toBe('/content?studio=area-g&node=versions%3A9x16');
    expect(workItemLink(conflict)).toBe('/content?studio=area-c');
    const t = i18n.t.bind(i18n) as TFunction;
    expect(workItemText(t, step)).toBe(en.home.pending.content_step_approval);
    expect(workItemText(t, conflict)).toBe(en.home.pending.content_edit_conflict);
  });
});
