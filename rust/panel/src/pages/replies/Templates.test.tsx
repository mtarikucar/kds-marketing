import { expect, it } from 'vitest';
import { render, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { MemoryRouter } from 'react-router-dom';
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { me } from '@/test/fixtures';
import { mockFetch, withStatus } from '@/test/render';
import { WhatsappTemplates } from './Templates';
import { bodyFault, templateName } from './templateText';

const show = (answers: Record<string, unknown>) => {
  const inbox = { ...me, memberships: me.memberships.map((m) => ({ ...m, permissions: [...m.permissions, 'inbox.work', 'inbox.manage'] })) };
  const calls = mockFetch({ 'GET /api/auth/me': inbox, ...answers });
  render(
    <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
      <MemoryRouter><WhatsappTemplates manage /></MemoryRouter>
    </QueryClientProvider>,
  );
  return calls;
};
const list = (templates: object[]) => ({ 'GET /api/inbox/whatsapp-templates': { accounts: [{ capability_id: 'cap-1', name: 'Support', templates }] } });

it('writes a template, with an example for every changing part, and says what Meta refused', async () => {
  const answers: Record<string, unknown> = {
    ...list([]),
    'POST /api/inbox/whatsapp-templates': withStatus(422, { code: 'VALIDATION', message: 'refused', details: { provider: 'meta', provider_error: 'permanent', reason: 'There is already content in this language' } }),
  };
  const calls = show(answers);
  const user = userEvent.setup();
  await user.click(await screen.findByRole('button', { name: 'New template' }));
  const dialog = await screen.findByRole('dialog');
  await user.type(within(dialog).getByLabelText('Name'), 'Sipariş hazır');
  const body = within(dialog).getByLabelText('Message');
  await user.click(within(dialog).getByRole('button', { name: /Add the customer/ }));
  expect(within(dialog).getByText(/cannot start or end with a changing part/)).toBeVisible();
  const submit = within(dialog).getByRole('button', { name: 'Send to Meta for approval' });
  expect(submit).toBeDisabled();
  await user.clear(body);
  await user.click(body);
  await user.paste('Hello {{customer_name}}, your order is ready.');
  expect(submit).toBeDisabled();
  await user.type(within(dialog).getByLabelText('Example for customer name'), 'Ada');
  await user.click(submit);
  expect(await within(dialog).findByText('Meta said: There is already content in this language')).toBeVisible();
  expect(calls.find((c) => c.method === 'POST')?.body).toEqual({
    capability_id: 'cap-1', name: 'siparis_hazir', language: 'en', category: 'utility',
    body: 'Hello {{customer_name}}, your order is ready.', examples: { customer_name: 'Ada' },
  });
});

it('shows where each template stands, and deletes one after asking', async () => {
  const row = { language: 'tr', category: 'utility', body: 'Your order is ready.', variables: [], usable: true };
  const calls = show({
    ...list([
      { ...row, id: '1', name: 'order_ready', status: 'approved' },
      { ...row, id: '2', name: 'offer', category: 'marketing', status: 'rejected', rejected_reason: 'invalid_format', usable: false, reason: 'template_not_approved' },
    ]),
    'DELETE /api/inbox/whatsapp-templates': { deleted: true },
  });
  expect(await screen.findByText('Approved')).toBeVisible();
  expect(screen.getByText('Reason: its format')).toBeVisible();
  await userEvent.click(screen.getByRole('button', { name: 'Remove: offer' }));
  const ask = await screen.findByRole('dialog');
  expect(calls.some((c) => c.method === 'DELETE')).toBe(false);
  await userEvent.click(within(ask).getByRole('button', { name: 'Remove' }));
  await waitFor(() => expect(calls.some((c) => c.method === 'DELETE')).toBe(true));
});

it('is not there while no WhatsApp number is connected', async () => {
  const calls = show({ 'GET /api/inbox/whatsapp-templates': { accounts: [] } });
  await waitFor(() => expect(calls.some((c) => c.path.endsWith('/whatsapp-templates'))).toBe(true));
  expect(screen.queryByText('WhatsApp templates')).not.toBeInTheDocument();
});

it('reads a name and a text as Meta does', () => {
  expect(templateName('  Yeni Yıl İndirimi! ')).toBe('yeni_yil_indirimi_');
  expect(bodyFault('Hello {{name}}!')).toBeNull();
  expect(bodyFault('Hello {{name}}')).toBe('edge');
  expect(bodyFault('Hello {{First Name}}!')).toBe('variable');
  expect(bodyFault('Hello {{1}} and {{2}}!')).toBeNull();
  expect(bodyFault('Hello {{2}}!')).toBe('variable');
  expect(bodyFault('Hello {{1}} {{name}}!')).toBe('variable');
});
