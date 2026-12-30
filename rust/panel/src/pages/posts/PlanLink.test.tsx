import { expect, it } from 'vitest';
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { render, screen, waitFor } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { MemoryRouter } from 'react-router-dom';
import { me } from '@/test/fixtures';
import { mockFetch } from '@/test/render';
import { PlanLinkButton } from './PlanLink';

it('opens the link to look only, until the owner lets its holder approve', async () => {
  const user = userEvent.setup();
  const calls = mockFetch({
    'GET /api/auth/me': me,
    'POST /api/social/plan-link': { path: '/plan/abc', opened_at: '2026-12-26T09:00:00Z', may_approve: false },
  });
  render(<QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}><MemoryRouter><PlanLinkButton /></MemoryRouter></QueryClientProvider>);
  await user.click(await screen.findByRole('button', { name: 'Share the plan' }));
  expect(await screen.findByDisplayValue(`${window.location.origin}/plan/abc`)).toBeInTheDocument();
  const may = screen.getByRole('switch', { name: 'Let them approve' });
  expect(may).not.toBeChecked();
  await user.click(may);
  await waitFor(() => expect(calls.filter((c) => c.path === '/api/social/plan-link').map((c) => c.body)).toEqual([{ renew: false }, { renew: false, may_approve: true }]));
});
