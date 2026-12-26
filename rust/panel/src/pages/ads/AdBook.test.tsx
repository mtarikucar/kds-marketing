import { expect, it } from 'vitest';
import { screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { adsAnswers, campaign } from '@/test/ads';
import { mockFetch, renderAt } from '@/test/render';
import { minorOf } from './AdBook';

it('reads amounts as people write them', () => {
  expect(['3250', '3.250,00', '3,250.5', '12,5', '1.234'].map(minorOf)).toEqual([325000, 325000, 325050, 1250, 123400]);
  expect(minorOf('üç')).toBeNull();
});

it('shows what a month really cost, asks for its bill and saves it', async () => {
  const calls = mockFetch({ ...adsAnswers, 'POST /api/ads/invoices': { ...adsAnswers['GET /api/ads/book'], months: [] } });
  renderAt('/ads');
  const costs = await screen.findByRole('region', { name: 'Gerçek maliyet' });
  const [month] = within(costs).getAllByRole('listitem');
  expect(month).toHaveTextContent('Kasım 2026');
  expect(month).toHaveTextContent('3.900');
  expect(month).toHaveTextContent('Fatura eklenmedi');
  const user = userEvent.setup();
  await user.click(within(month).getByRole('button', { name: 'Fatura ekle' }));
  await user.type(within(month).getByLabelText('Fatura numarası'), 'F-11');
  await user.click(within(month).getByRole('button', { name: 'Kaydet' }));
  await waitFor(() => expect(calls.find((c) => c.path === '/api/ads/invoices')?.body).toMatchObject({ month: '2026-11-01', platform: 'meta', number: 'F-11', amount_minor: 325000, tax_minor: 65000, link: null }));
  expect(await screen.findByRole('region', { name: 'Siteden gelen sinyaller' })).toHaveTextContent('Satın alma');
});

it('names what a campaign needs and its stop rule', async () => {
  const c = { ...campaign, plan: { ...campaign.plan, stop_rule: { max_cost_per_result_minor: 20000, after_spend_minor: 60000 } },
    signs: [{ kind: 'seen_too_often', ad: null, data: { times_x100: 340, limit_x100: 300 } }, { kind: 'ad_old', ad: 0, data: { days: 34 } }, { kind: 'from_the_future', ad: null, data: {} }] };
  mockFetch({ ...adsAnswers, 'GET /api/ads/campaigns/campaign-1': { ...adsAnswers['GET /api/ads/campaigns/campaign-1'], campaign: c } });
  renderAt('/ads?campaign=campaign-1');
  const signs = await screen.findByRole('list', { name: 'Bakılması gerekenler' });
  expect(within(signs).getAllByRole('listitem')).toHaveLength(2);
  expect(signs).toHaveTextContent('3,4 kez görmüş');
  expect(screen.getByText(/bir sonuç .*200.* tutarından pahalıysa durur/)).toBeVisible();
});
