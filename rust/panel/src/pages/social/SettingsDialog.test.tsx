import { describe, expect, it } from 'vitest';
import { screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { mockFetch, renderAt, withStatus } from '@/test/render';
import { repMe } from '@/test/materials';
import { defaultSettings, postsAnswers } from '@/test/posts';
import { socialAnswers, socialSettings } from '@/test/social';
import { postsAnswers as postsPageAnswers } from '@/test/postsPage';

// Ayarlar › Paylaşım kuralları on Paylaşımlar (design 2026-11-19 §2.9.3): the posting rules as sentences.

const answers = { ...postsPageAnswers(), ...socialAnswers, 'GET /api/studio/posts': { posts: [], settings: socialSettings } };
const open = () => renderAt('/posts?settings=1&section=rules');
const dialog = async () => within(await screen.findByRole('dialog', { name: 'Settings' })).getByRole('region', { name: 'Posting rules' });
/** Opens the edit of the rule whose sentence starts with `start`. */
async function edit(start: string) {
  const d = await dialog();
  await userEvent.click(await within(d).findByRole('button', { name: new RegExp(`^Change: ${start}`) }));
  return within(d).getByRole('form');
}
const sent = (calls: ReturnType<typeof mockFetch>) => calls.filter((c) => c.method === 'PUT');

describe('Paylaşım ayarları as sentences', () => {
  it('states the rules in words, the rare ones folded under Gelişmiş', async () => {
    mockFetch(answers);
    open();
    const d = await dialog();
    expect(await within(d).findByText('At most 2 posts a day, at least 3 hours apart')).toBeVisible();
    expect(within(d).getByText('At most 25 stories a day, at least 10 minutes apart')).toBeVisible();
    expect(within(d).getByText('At most 3 TikTok videos a day')).toBeVisible();
    expect(within(d).getByText('Nothing is posted between 00:00 and 08:00')).toBeVisible();
    expect(within(d).getByText('Time zone: Europe/Istanbul')).toBeVisible();
    expect(within(d).queryByText(/^Reel: preparation starts 48 hours/)).not.toBeInTheDocument();
    await userEvent.click(within(d).getByRole('button', { name: 'Advanced' }));
    expect(within(d).getByText('Reel: preparation starts 48 hours ahead; it may go out up to 6 hours late')).toBeVisible();
    expect(within(d).getByText('After 4 days with no post on a channel, one general post is asked for')).toBeVisible();
    expect(within(d).getByText('A plan is asked for 30 minutes after files stop arriving')).toBeVisible();
    expect(within(d).getByText('Posts are planned at most 30 days ahead')).toBeVisible();
    expect(within(d).getByRole('switch', { name: "Use the platform's own scheduler" })).not.toBeChecked();
  });

  it('saves one sentence’s values into the whole settings read again, in minutes', async () => {
    const calls = mockFetch({ ...answers, 'PUT /api/studio/posting-policy': { ...socialSettings, feed_cap: undefined, revision: 8, policy: { ...socialSettings.policy, feed_cap: { per_day: 3, spacing_minutes: 150 } } } });
    open();
    const form = await edit('At most 2 posts a day');
    const spacing = within(form).getByLabelText('At least between posts (hours)');
    expect(spacing).toHaveValue('3');
    await userEvent.clear(within(form).getByLabelText('Daily post limit (per channel)'));
    await userEvent.type(within(form).getByLabelText('Daily post limit (per channel)'), '3');
    await userEvent.clear(spacing);
    await userEvent.type(spacing, '2,5');
    const reads = calls.filter((c) => c.path === '/api/studio/posts').length;
    await userEvent.click(within(form).getByRole('button', { name: 'Save' }));
    await waitFor(() => expect(sent(calls)).toHaveLength(1));
    // Read again just before the write.
    expect(calls.filter((c) => c.path === '/api/studio/posts').length).toBeGreaterThan(reads);
    expect(sent(calls)[0].path).toBe('/api/studio/posting-policy');
    expect(sent(calls)[0].body).toEqual({
      tz: 'Europe/Istanbul',
      provider_scheduling: false,
      policy: { ...defaultSettings.policy, feed_cap: { per_day: 3, spacing_minutes: 150 } },
    });
    expect(await within(await dialog()).findByText('At most 3 posts a day, at least 2.5 hours apart')).toBeVisible();
  });

  it.each([
    ['Nothing is posted between 00:00 and 08:00', 'Quiet hours end', '25'],
    ['At most 2 posts a day', 'At least between posts (hours)', '25'],
    ['At most 25 stories a day', 'At least between stories (minutes)', '1,5'],
  ])('refuses an out-of-range value of “%s” before sending', async (rule, label, value) => {
    const calls = mockFetch(answers);
    open();
    const form = await edit(rule);
    await userEvent.clear(within(form).getByLabelText(label));
    await userEvent.type(within(form).getByLabelText(label), value);
    await userEvent.click(within(form).getByRole('button', { name: 'Save' }));
    expect(await within(form).findByRole('alert')).toHaveTextContent(/hours 0–23/);
    expect(sent(calls)).toHaveLength(0);
  });

  it('refuses a horizon shorter than a format’s lead', async () => {
    const calls = mockFetch(answers);
    open();
    await userEvent.click(await within(await dialog()).findByRole('button', { name: 'Advanced' }));
    const form = await edit('Posts are planned at most 30 days ahead');
    await userEvent.clear(within(form).getByLabelText('Planning horizon (days)'));
    await userEvent.type(within(form).getByLabelText('Planning horizon (days)'), '1');
    await userEvent.click(within(form).getByRole('button', { name: 'Save' }));
    expect(await within(form).findByRole('alert')).toHaveTextContent('no shorter than any format’s preparation lead');
    expect(sent(calls)).toHaveLength(0);
  });

  it('sends nothing when the settings changed meanwhile, and shows them as they are now', async () => {
    const routes: Record<string, unknown> = { ...answers };
    const calls = mockFetch(routes);
    open();
    const form = await edit('At most 3 TikTok');
    // Someone else saved meanwhile: the next read has a newer revision and another cap.
    routes['GET /api/studio/posts'] = { posts: [], settings: { ...socialSettings, revision: 9, policy: { ...socialSettings.policy, tiktok_video_cap: { per_day: 5, spacing_minutes: 0 } } } };
    await userEvent.clear(within(form).getByLabelText('Daily TikTok video limit'));
    await userEvent.type(within(form).getByLabelText('Daily TikTok video limit'), '4');
    await userEvent.click(within(form).getByRole('button', { name: 'Save' }));
    expect(await within(form).findByRole('alert')).toHaveTextContent('The settings changed meanwhile');
    expect(sent(calls)).toHaveLength(0);
    expect(within(await dialog()).getByText('At most 5 TikTok videos a day')).toBeVisible();
  });

  it('says when the zone is not one the server knows', async () => {
    mockFetch({ ...answers, 'PUT /api/studio/posting-policy': withStatus(422, { code: 'VALIDATION', message: 'an IANA time zone', details: { field: 'tz' } }) });
    open();
    const form = await edit('Time zone');
    await userEvent.clear(within(form).getByLabelText('Time zone'));
    await userEvent.type(within(form).getByLabelText('Time zone'), 'Mars/Olympus');
    await userEvent.click(within(form).getByRole('button', { name: 'Save' }));
    expect(await within(form).findByText('Time zone not recognised (e.g. Europe/Istanbul).')).toBeVisible();
  });

  it('changes a format’s lead and grace on its own', async () => {
    const calls = mockFetch({ ...answers, 'PUT /api/studio/posting-policy': socialSettings });
    open();
    await userEvent.click(await within(await dialog()).findByRole('button', { name: 'Advanced' }));
    const form = await edit('Reel: preparation starts 48 hours');
    const lead = within(form).getByLabelText('Reel · Preparation (hours before)');
    expect(lead).toHaveValue('48');
    await userEvent.clear(lead);
    await userEvent.type(lead, '36');
    await userEvent.click(within(form).getByRole('button', { name: 'Save' }));
    await waitFor(() => expect(sent(calls)[0]?.body).toEqual({
      tz: 'Europe/Istanbul', provider_scheduling: false,
      policy: { ...defaultSettings.policy, lead_minutes: { ...defaultSettings.policy.lead_minutes, reel: 2160 } },
    }));
  });

  it('saves the platform scheduler choice on its own', async () => {
    const calls = mockFetch({ ...answers, 'PUT /api/studio/posting-policy': { ...socialSettings, provider_scheduling: true } });
    open();
    await userEvent.click(await within(await dialog()).findByRole('button', { name: 'Advanced' }));
    await userEvent.click(screen.getByRole('switch', { name: "Use the platform's own scheduler" }));
    await waitFor(() => expect((sent(calls)[0]?.body as { provider_scheduling?: boolean })?.provider_scheduling).toBe(true));
    expect(await screen.findByText(/a post is left with the platform’s own scheduler before its time/)).toBeVisible();
  });

  it('turns the weekly summary email off', async () => {
    const off = { ...socialSettings, policy: { ...socialSettings.policy, weekly_report: false } };
    const calls = mockFetch({ ...answers, 'PUT /api/studio/posting-policy': off });
    open();
    const choice = await within(await dialog()).findByRole('switch', { name: 'Weekly summary email' });
    expect(choice).toBeChecked();
    await userEvent.click(choice);
    await waitFor(() => expect((sent(calls)[0]?.body as { policy?: object })?.policy).toEqual({ ...defaultSettings.policy, weekly_report: false }));
    expect(await screen.findByText('No weekly summary email')).toBeVisible();
  });

  it('a member who is no owner or manager reads them only', async () => {
    mockFetch({ ...postsAnswers, ...answers, 'GET /api/auth/me': { ...repMe, memberships: [{ ...repMe.memberships[0], permissions: [...repMe.memberships[0].permissions, 'social.work'] }] } });
    open();
    const d = await dialog();
    expect(await within(d).findByText('At most 2 posts a day, at least 3 hours apart')).toBeVisible();
    expect(within(d).queryByRole('button', { name: /^Change/ })).not.toBeInTheDocument();
    expect(within(d).getByText('Only an owner or manager changes these settings.')).toBeVisible();
  });

  it('closes back to the page, out of the address', async () => {
    mockFetch(answers);
    const { router } = open();
    await dialog();
    await userEvent.keyboard('{Escape}');
    await waitFor(() => expect(router.state.location.search).toBe(''));
    expect(router.state.location.pathname).toBe('/social');
  });
});
