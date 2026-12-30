import { describe, expect, it } from 'vitest';
import { screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import en from '@/i18n/en.json';
import { mockFetch, renderAt, withStatus } from '@/test/render';
import { CAMPAIGN_ID, LOADED, campaignRow, leadsMe, outreachSettings } from '@/test/leads';

describe('OutreachPage', () => {
  it('campaigns_with_status_and_the_lock', async () => {
    const user = userEvent.setup();
    const calls = mockFetch({
      'GET /api/auth/me': leadsMe,
      'GET /api/outreach/settings': { ...outreachSettings, platform_enabled: false },
      'GET /api/outreach/campaigns': {
        items: [{ ...campaignRow({ status: 'paused', pause_reason: 'bounce_rate', launched_at: '2026-11-04T09:00:00Z' }), nobody_reached: false, waiting_for: null }],
        next: null,
      },
    });
    renderAt('/outreach');
    const link = await screen.findByRole('link', { name: 'İzmir kafeleri tanışma' }, LOADED);
    expect(link).toHaveAttribute('href', `/outreach/${CAMPAIGN_ID}`);
    const row = link.closest('tr')!;
    expect(within(row).getByText(en.leads.campaignStatus.paused)).toBeInTheDocument();
    expect(within(row).getByText(en.leads.pauseReasons.bounce_rate)).toBeInTheDocument();
    expect(screen.getByText(en.leads.outreach.locked.title)).toBeInTheDocument();
    await user.selectOptions(screen.getByRole('combobox', { name: en.leads.outreach.statusFilter }), 'running');
    await waitFor(() =>
      expect(new URLSearchParams(calls.filter((c) => c.path === '/api/outreach/campaigns').at(-1)!.search).get('status')).toBe(
        'running',
      ),
    );
  });

  it('a_campaign_that_reached_nobody_does_not_read_completed', async () => {
    mockFetch({
      'GET /api/auth/me': leadsMe,
      'GET /api/outreach/settings': outreachSettings,
      'GET /api/outreach/campaigns': {
        items: [
          { ...campaignRow({ status: 'completed', completed_at: '2026-11-04T09:00:00Z' }), nobody_reached: true, waiting_for: null },
          { ...campaignRow({ id: 'c2', name: 'Pending', status: 'running' }), nobody_reached: false, waiting_for: 'iys_lookup_unavailable' },
        ],
        next: null,
      },
    });
    renderAt('/outreach');
    const row = (await screen.findByRole('link', { name: 'İzmir kafeleri tanışma' }, LOADED)).closest('tr')!;
    expect(within(row).getByText(en.leads.campaignStatus.nobodyReached)).toBeInTheDocument();
    expect(within(row).queryByText(en.leads.campaignStatus.completed)).not.toBeInTheDocument();
    const waiting = screen.getByRole('link', { name: 'Pending' }).closest('tr')!;
    expect(within(waiting).getByText(en.leads.campaignStatus.waitingIys)).toBeInTheDocument();
  });

  it('reads the older campaigns on demand and keeps the list when that fails', async () => {
    const user = userEvent.setup();
    const next = { before_at: '2026-11-01T09:00:00Z', before_id: 'c1' };
    const one = (id: string, name: string) => ({ ...campaignRow({ id, name }), nobody_reached: false, waiting_for: null });
    const answers: Record<string, unknown> = {
      'GET /api/auth/me': leadsMe,
      'GET /api/outreach/settings': outreachSettings,
      'GET /api/outreach/campaigns': { items: [one('c1', 'Newest')], next },
      'GET /api/outreach/campaigns?before_at=2026-11-01T09%3A00%3A00Z&before_id=c1': withStatus(500, { code: 'INTERNAL', message: 'down', details: {} }),
    };
    mockFetch(answers);
    renderAt('/outreach');
    await screen.findByRole('link', { name: 'Newest' }, LOADED);
    await user.click(screen.getByRole('button', { name: 'Load more' }));
    const retry = await screen.findByText('The rest could not be loaded.');
    expect(screen.getByRole('link', { name: 'Newest' })).toBeInTheDocument();
    answers['GET /api/outreach/campaigns?before_at=2026-11-01T09%3A00%3A00Z&before_id=c1'] = { items: [one('c0', 'Oldest')], next: null };
    await user.click(within(retry.closest('div')!).getByRole('button', { name: 'Try again' }));
    expect(await screen.findByRole('link', { name: 'Oldest' })).toBeInTheDocument();
    expect(screen.getByRole('link', { name: 'Newest' })).toBeInTheDocument();
  });

  it('clears an empty status filter and returns to the unfiltered campaigns', async () => {
    const user = userEvent.setup();
    const calls = mockFetch({
      'GET /api/auth/me': leadsMe,
      'GET /api/outreach/settings': outreachSettings,
      'GET /api/outreach/campaigns': { items: [], next: null },
    });
    renderAt('/outreach');
    await screen.findByText(en.leads.outreach.empty, {}, LOADED);
    const status = screen.getByRole('combobox', { name: en.leads.outreach.statusFilter });
    await user.selectOptions(status, 'running');
    const title = await screen.findByText(en.leads.filteredEmpty.title);
    const empty = title.parentElement!.parentElement!;
    expect(within(empty).queryByRole('link', { name: en.leads.outreach.newCampaign })).not.toBeInTheDocument();
    await waitFor(() => expect(new URLSearchParams(calls.filter((c) => c.path === '/api/outreach/campaigns').at(-1)!.search).get('status')).toBe('running'));
    await user.click(within(empty).getByRole('button', { name: en.leads.filteredEmpty.clear }));
    expect(status).toHaveValue('');
    await waitFor(() => expect(new URLSearchParams(calls.filter((c) => c.path === '/api/outreach/campaigns').at(-1)!.search).get('status')).toBeNull());
    expect(await screen.findByText(en.leads.outreach.empty)).toBeInTheDocument();
  });

});
