import { expect, it } from 'vitest';
import { render, screen, waitFor } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { Toaster } from '@/components/ui';
import en from '@/i18n/en.json';
import { me } from '@/test/fixtures';
import { mockFetch } from '@/test/render';
import { KeywordRules } from './Rules';

const rule = (key: string) => ({ key, keywords: [key], private_text: 'Hello', auto: false, active: true });

it('takes a rule away at one press and puts it back into the list as it is by then', async () => {
  const answers: Record<string, unknown> = {
    'GET /api/auth/me': me,
    'GET /api/inbox/comment-rules': { rules: [rule('price'), rule('size')], window_days: 7 },
    'PUT /api/inbox/comment-rules': { rules: [], window_days: 7 },
  };
  const calls = mockFetch(answers);
  const puts = () => calls.filter((c) => c.method === 'PUT').map((c) => (c.body as { rules: { key: string }[] }).rules.map((r) => r.key));
  render(
    <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
      <KeywordRules manage />
      <Toaster />
    </QueryClientProvider>,
  );
  await userEvent.click((await screen.findAllByText('price'))[0]);
  await userEvent.click(await screen.findByRole('button', { name: 'Remove' }));
  await waitFor(() => expect(puts()).toEqual([['size']]));
  // Meanwhile somebody added another rule.
  answers['GET /api/inbox/comment-rules'] = { rules: [rule('size'), rule('colour')], window_days: 7 };
  await userEvent.click(await screen.findByRole('button', { name: en.said.undo }));
  await waitFor(() => expect(puts()[1]).toEqual(['price', 'size', 'colour']));
});
