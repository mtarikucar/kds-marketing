import { expect, it } from 'vitest';
import { screen, waitFor } from '@testing-library/react';
import tr from '@/i18n/tr.json';
import { mockFetch, renderAt } from '@/test/render';
import { studioAnswers } from '@/test/studio';
import { postsAnswers } from '@/test/postsPage';
import { ideasRoutes } from '@/test/modules';

// Every old address lands where it now lives, with its query mapped and the obsolete history
// entry replaced (design 2026-11-19 §2.11's whole table). Paylaşımlar is gone (owner 2026-12-11):
// each place lands on the module screen that holds it, Stüdyo, Takvim or Materyal.
it.each([
  ['/content?view=all', '/content', ''],
  ['/content?view=queue', '/materials', '?files=1&queue=1'],
  ['/content?view=queue&file=m1', '/materials', '?files=1&queue=1&file=m1'],
  ['/content?olay=o1', '/materials', '?files=1&category=o1'],
  ['/content?olay=genel', '/materials', '?files=1&category=genel'],
  ['/content?day=ramazan_bayrami:2027', '/ideas', '?settings=1&section=days&day=ramazan_bayrami%3A2027'],
  ['/content?area=a1', '/content', '?content=a1'],
  ['/content?project=a1', '/content', '?content=a1'],
  ['/content?file=m1', '/materials', '?files=1&file=m1'],
  ['/content?settings=1', '/ideas', '?settings=1&section=days'],
  ['/content?settings=1&year=2027', '/ideas', '?settings=1&section=days&year=2027'],
  ['/content?tab=calendar', '/ideas', '?settings=1&section=days'],
  ['/content?tab=settings', '/ideas', '?settings=1&section=days'],
  ['/content?olay=o1#eksikler', '/content', '?f=you'],
  ['/social?view=all', '/content', ''],
  ['/social?account=c1', '/social', '?accounts=1&account=c1'],
  ['/social?account=c1&days=7', '/social', '?accounts=1&account=c1&days=7'],
  ['/social?filter=approvals', '/content', '?f=you'],
  ['/social?filter=tiktok', '/content', '?f=you'],
  ['/social?filter=failed', '/content', '?f=you'],
  ['/social?filter=blocked', '/content', '?f=you'],
  ['/social?filter=times', '/content', '?f=onay'],
  ['/social?settings=1', '/social', '?settings=1&section=rules'],
  ['/social?tab=settings', '/social', '?settings=1&section=rules'],
  ['/social?section=settings', '/social', '?settings=1&section=rules'],
  ['/social?tab=posts&view=settings', '/social', '?settings=1&section=rules'],
  ['/social?tab=packages#version-v1', '/social', '?version=v1'],
  ['/social?tab=packages', '/content', '?f=onay'],
  ['/studio?tab=materials', '/materials', '?files=1'],
  ['/studio?tab=materials&view=olays&olay=o1', '/materials', '?files=1&category=o1'],
  ['/studio?tab=materials&olay=o1&material=m1', '/materials', '?files=1&category=o1&file=m1'],
  ['/studio?tab=materials&olay=review', '/materials', '?files=1'],
  ['/studio?tab=projects&project=p1', '/content', '?content=p1'],
  ['/studio?tab=posts&view=week', '/content', ''],
  ['/studio?slot=s1', '/social', '?slot=s1'],
  ['/studio', '/content', ''],
  ['/materials?olay=o1&material=m1', '/materials', '?files=1&category=o1&file=m1'],
  ['/materials?olay=review', '/materials', '?files=1'],
  ['/posts?slot=s1', '/social', '?slot=s1'],
  ['/posts?studio=a1', '/content', '?studio=a1'],
  ['/posts?files=1', '/materials', '?files=1'],
  ['/posts', '/content', ''],
  ['/team?member=u1', '/users', '?member=u1'],
  ['/roles?role=rep', '/users', '?role=rep'],
  ['/activity?filter=pending', '/', '?filter=pending'],
  ['/ledger?before=e1', '/', '?before=e1'],
  // The strategy page became Bilgi bankası (design 2026-11-19 §2.11): any query lands on it.
  ['/strategy', '/knowledge', ''],
  ['/strategy?version=v1#gaps', '/knowledge', ''],
])('redirects %s preserving its query and replacing history', async (from, path, search) => {
  mockFetch({ ...postsAnswers(), ...studioAnswers, ...ideasRoutes });
  const { router } = renderAt(from);
  await waitFor(() => expect(`${router.state.location.pathname}${router.state.location.search}`).toBe(`${path}${search}`));
  expect(router.state.historyAction).toBe('REPLACE');
});

// An old special-day link opens Ayarlar at that day's own year, not this year's (§2.12 #6).
it('opens an old special-day link at its own year', async () => {
  const calls = mockFetch({
    ...postsAnswers(),
    ...studioAnswers,
    ...ideasRoutes,
    'GET /api/studio/calendar': { year: 2027, entries: [{ key: 'yilbasi', year: 2027, name: 'Yılbaşı', kind: 'special_day', window_start: '2027-01-01', window_end: '2027-01-01', lead_days: null, enabled: true }], rows: [], policy: { lead_days: 21, reuse_days: 14, recap_days: 30, ai_standalone: false } },
  });
  renderAt('/content?day=yilbasi:2027');
  expect(await screen.findByRole('combobox', { name: tr.materials.calendar.year })).toHaveValue('2027');
  await waitFor(() => expect(calls.some((c) => c.path === '/api/studio/calendar' && c.search === '?year=2027')).toBe(true));
  expect(await screen.findByTestId('calendar-yilbasi')).toHaveAttribute('aria-current', 'true');
});
