import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { beforeEach, expect, it, vi } from 'vitest';
import type { Capability, ShopOrderTemplate } from '@/api/types';
import '@/i18n/config';
import { ShopOrderPanel } from './ShopOrderPanel';

const setShopOrder = vi.hoisted(() => vi.fn());
vi.mock('@/api/connectors', () => ({ setShopOrder }));

const ORDER: ShopOrderTemplate = {
  enabled: true,
  tool: 'create',
  currency: 'TRY',
  arguments: { ref: '{{ref}}', total: '{{amount}}', customer: '{{name}}', to: { street: '{{street}}', city: '{{province}}' } },
  result: { url: '/url', amount_minor: '/amount' },
};

const show = (order?: ShopOrderTemplate) => render(
  <QueryClientProvider client={new QueryClient()}>
    <ShopOrderPanel capability={{ id: 'c1', kind_key: 'shop_mcp', connector_public: order ? { order } : {} } as unknown as Capability} />
  </QueryClientProvider>,
);

beforeEach(async () => {
  setShopOrder.mockReset().mockResolvedValue({});
});

it('stops asking for the details taken off, once saved', async () => {
  show(ORDER);
  expect(screen.queryByRole('button', { name: 'Save' })).toBeNull();
  fireEvent.click(screen.getByRole('button', { name: 'Stop asking for Address' }));
  fireEvent.click(screen.getByRole('button', { name: 'Stop asking for Full name' }));
  expect(screen.getByText('Nothing')).toBeTruthy();
  expect(setShopOrder).not.toHaveBeenCalled();
  fireEvent.click(screen.getByRole('button', { name: 'Save' }));
  await waitFor(() => expect(setShopOrder).toHaveBeenCalledWith('c1', { ...ORDER, arguments: { ref: '{{ref}}', total: '{{amount}}' } }));
});

it('cancels back to the saved template', () => {
  show(ORDER);
  fireEvent.click(screen.getByRole('button', { name: 'Stop asking for Address' }));
  fireEvent.click(screen.getByRole('button', { name: 'Cancel' }));
  expect(screen.getByRole('button', { name: 'Stop asking for Address' })).toBeTruthy();
});

it('starts a template for a shop without one, and saves no broken text', () => {
  show();
  fireEvent.click(screen.getByRole('button', { name: 'Set up orders' }));
  fireEvent.change(screen.getByRole('textbox', { name: 'Order template' }), { target: { value: '{' } });
  expect((screen.getByRole('button', { name: 'Save' }) as HTMLButtonElement).disabled).toBe(true);
});
