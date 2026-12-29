import { describe, expect, it } from 'vitest';
import { screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import type { ReviewOut, ReviewsOut } from '@/api/reviews';
import { me } from '@/test/fixtures';
import { LOADED } from '@/test/leads';
import { resultsRoutes } from '@/test/modules';
import { mockFetch, renderAt, withStatus } from '@/test/render';

const owner = {
  ...me,
  memberships: [{ ...me.memberships[0], workspace_status: 'active' as const, permissions: [...new Set([...me.memberships[0].permissions, 'flow.work' as const, 'team.manage' as const])] }],
};
const sums = { posts: 4, stories: 0, reach: 1250, engagements: 40, followers: 72, gained: 4, profile_visits: null, link_clicks: 9, sales: 0, revenue_minor: 0, spent_minor: 0, currency: null };
const post = { source: 'post:p1', title: 'O figür kimin olsun?', url: 'https://example.com/p1', day: '2026-12-08', channel: 'instagram', format: 'feed_post', reach: 150, engagements: 8, engagement_rate: 5.3, against_own: 120 };
const line = { id: 'r1', review: 'month' as const, from: '2026-12-01', to: '2026-12-31', report: true, written_at: '2027-01-01T06:00:00Z', mailed_at: null, answered: false, shared: false };
const report: ReviewOut = {
  ...line,
  facts: { now: sums, before: { ...sums, reach: null, followers: 68 }, best: [post], worst: [] },
  words: {
    summary: 'Aralıkta dört paylaşım çıktı.', best: [{ text: 'En çok bu görüldü', source: 'post:p1', because: 'Soru soruyor' }],
    decisions: [{ text: 'Haftada üç paylaşım', because: 'Az paylaştık' }], questions: [{ text: 'Ocakta indirim var mı?' }],
  },
  sections: ['summary', 'goals', 'best', 'worst', 'decisions', 'questions'],
  asks_satisfaction: false, answer: null,
};
const list: ReviewsOut = {
  due: [{ review: 'audit', from: '2026-10-03', to: '2026-12-31', since: '2027-01-01' }],
  notices: [{ kind: 'reach_jump', at: '2026-12-26T09:00:00Z', data: { account: 'Instagram', day: '2026-12-25', value: 400, usual: 50 } }],
  reviews: [line],
};

describe('reports', () => {
  it('tells_what_to_know_and_opens_a_report_that_is_answered_and_shared', async () => {
    const user = userEvent.setup();
    const calls = mockFetch({
      'GET /api/auth/me': owner,
      ...resultsRoutes,
      'GET /api/results/reviews': list,
      'GET /api/results/reviews/r1': report,
      'PUT /api/results/reviews/r1/link': { path: '/rapor/abc' },
      'PUT /api/results/reviews/r1/answer': { ...report, answered: true, answer: { text: 'İndirim yok', satisfaction: null, at: '2027-01-01T08:00:00Z' } },
    });
    renderAt('/results');
    expect(await screen.findByText(/Instagram reached 400 people on 25 Dec 2026; its middle day reaches 50/, undefined, LOADED)).toBeInTheDocument();
    const region = screen.getByRole('region', { name: 'Reports and checks' });
    expect(within(region).getByText('Account audit')).toBeInTheDocument();
    await user.click(within(region).getByRole('button', { name: /Monthly report.*December 2026/ }));
    expect(await screen.findByText('Aralıkta dört paylaşım çıktı.')).toBeInTheDocument();
    expect(screen.getByRole('link', { name: /O figür kimin olsun/ })).toHaveAttribute('href', 'https://example.com/p1');
    expect(screen.getByText('1,250')).toBeInTheDocument();
    // What nobody counted is not shown as zero.
    expect(screen.queryByText('Profile visits')).toBeNull();
    await user.click(screen.getByRole('button', { name: 'Share' }));
    await user.click(await screen.findByRole('button', { name: 'Create a link' }));
    expect(await screen.findByLabelText('Report link')).toHaveValue(`${window.location.origin}/rapor/abc`);
    await user.keyboard('{Escape}');
    await user.type(screen.getByLabelText('Your answer'), 'İndirim yok');
    await user.click(screen.getByRole('button', { name: 'Send the answer' }));
    expect(await screen.findByText('İndirim yok')).toBeInTheDocument();
    await waitFor(() => expect(calls.find((c) => c.path.endsWith('/answer'))?.body).toEqual({ text: 'İndirim yok', satisfaction: null }));
  });

  it('opens_from_its_link_with_no_account_until_it_is_closed', async () => {
    const calls = mockFetch({ 'GET /api/report/abc': { ...report, business: 'Atölye Örnek' }, 'GET /api/report/old': withStatus(404, { error: { code: 'NOT_FOUND', message: 'no such report' } }) });
    const view = renderAt('/rapor/abc');
    expect(await screen.findByRole('heading', { name: 'Monthly report' })).toBeInTheDocument();
    expect(screen.getByText('Atölye Örnek')).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Save as PDF' })).toBeInTheDocument();
    expect(calls.map((c) => c.path)).toEqual(['/api/report/abc']);
    view.unmount();
    renderAt('/rapor/old');
    expect(await screen.findByText('This link is no longer open')).toBeInTheDocument();
  });
});
