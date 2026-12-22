import { describe, expect, it } from 'vitest';
import type { ShopOrderTemplate } from '@/api/types';
import { ORDER_DETAILS, askedDetails, parseOrder, withoutDetail, type OrderDetail } from './shopOrder';

const TEMPLATE: ShopOrderTemplate = {
  enabled: true,
  tool: 'create',
  currency: 'TRY',
  arguments: {
    confirm: true,
    body: {
      customer: '{{name}}',
      email: '{{email?}}',
      address: { line: '{{street}}', zip: '{{postcode?}}', phone: '{{phone}}' },
      lineItems: [{ description: '{{item}}', price: '{{amount}}', quantity: 1 }],
      attributes: [{ name: 'ref', value: '{{ref}}' }, { name: 'pay', value: '{{payment_method}}' }],
    },
  },
  result: { url: '/url', amount_minor: '/amount' },
};

describe('a shop order template', () => {
  it('asks for what its arguments name', () => {
    expect(askedDetails(TEMPLATE)).toEqual(['name', 'email', 'phone', 'address', 'payment_method']);
  });

  it('drops one detail and leaves the rest', () => {
    const next = withoutDetail(TEMPLATE, 'address');
    expect(askedDetails(next)).toEqual(['name', 'email', 'phone', 'payment_method']);
    expect((next.arguments as { body: { address: unknown } }).body.address).toEqual({ phone: '{{phone}}' });
  });

  it('without any detail keeps only the order itself', () => {
    const bare = (Object.keys(ORDER_DETAILS) as OrderDetail[]).reduce(withoutDetail, TEMPLATE);
    expect(askedDetails(bare)).toEqual([]);
    expect(bare.arguments).toEqual({
      confirm: true,
      body: {
        lineItems: [{ description: '{{item}}', price: '{{amount}}', quantity: 1 }],
        attributes: [{ name: 'ref', value: '{{ref}}' }],
      },
    });
  });

  it('reads only a JSON object with arguments', () => {
    expect(parseOrder('{')).toBeNull();
    expect(parseOrder('[]')).toBeNull();
    expect(parseOrder(JSON.stringify(TEMPLATE))).toEqual(TEMPLATE);
  });
});
