import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { beforeEach, expect, it, vi } from 'vitest';
import type { Capability, ShopOrderTemplate } from '@/api/types';
import i18n from '@/i18n/config';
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
  await i18n.changeLanguage('tr');
  setShopOrder.mockReset().mockResolvedValue({});
});

it('stops asking for the details taken off, once saved', async () => {
  show(ORDER);
  expect(screen.queryByRole('button', { name: 'Kaydet' })).toBeNull();
  fireEvent.click(screen.getByRole('button', { name: 'Adres isteme' }));
  fireEvent.click(screen.getByRole('button', { name: 'Ad soyad isteme' }));
  expect(screen.getByText('Hiçbiri')).toBeTruthy();
  expect(setShopOrder).not.toHaveBeenCalled();
  fireEvent.click(screen.getByRole('button', { name: 'Kaydet' }));
  await waitFor(() => expect(setShopOrder).toHaveBeenCalledWith('c1', { ...ORDER, arguments: { ref: '{{ref}}', total: '{{amount}}' } }));
});

it('cancels back to the saved template', () => {
  show(ORDER);
  fireEvent.click(screen.getByRole('button', { name: 'Adres isteme' }));
  fireEvent.click(screen.getByRole('button', { name: 'Vazgeç' }));
  expect(screen.getByRole('button', { name: 'Adres isteme' })).toBeTruthy();
});

it('starts a template for a shop without one, and saves no broken text', () => {
  show();
  fireEvent.click(screen.getByRole('button', { name: 'Siparişi ayarla' }));
  fireEvent.change(screen.getByRole('textbox', { name: 'Sipariş şablonu' }), { target: { value: '{' } });
  expect((screen.getByRole('button', { name: 'Kaydet' }) as HTMLButtonElement).disabled).toBe(true);
});
