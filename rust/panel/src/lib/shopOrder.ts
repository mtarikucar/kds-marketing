import type { ShopOrderTemplate } from '@/api/types';

// A shop's order template (`connector_public.order`, `jt_inbox::order::OrderTemplate`): the
// customer is asked for exactly the details its arguments name as `"{{var}}"` or `"{{var?}}"`.

/** The details a customer may be asked for, the address as one, with the variables of each. */
export const ORDER_DETAILS = {
  name: ['name'],
  email: ['email'],
  phone: ['phone'],
  address: ['street', 'neighbourhood', 'district', 'province', 'postcode'],
  payment_method: ['payment_method'],
} as const;
export type OrderDetail = keyof typeof ORDER_DETAILS;

/** What a new template starts from: the parts every shop needs. */
export const EMPTY_ORDER: ShopOrderTemplate = {
  enabled: true,
  tool: '',
  currency: 'TRY',
  arguments: { ref: '{{ref}}', item: '{{item}}', amount: '{{amount}}' },
  result: { ok: '/ok', url: '/url', amount_minor: '/amount_minor' },
};

const isObject = (value: unknown): value is Record<string, unknown> =>
  typeof value === 'object' && value !== null && !Array.isArray(value);

/** Every variable `value` names. */
function variables(value: unknown): string[] {
  if (typeof value === 'string') {
    const found = /^\{\{(\w+)\??\}\}$/.exec(value);
    return found?.[1] ? [found[1]] : [];
  }
  if (Array.isArray(value)) return value.flatMap(variables);
  return isObject(value) ? Object.values(value).flatMap(variables) : [];
}

/** The details the template asks the customer for. */
export function askedDetails(template: ShopOrderTemplate): OrderDetail[] {
  const named = new Set(variables(template.arguments));
  return (Object.keys(ORDER_DETAILS) as OrderDetail[]).filter((d) => ORDER_DETAILS[d].some((v) => named.has(v)));
}

const GONE = Symbol('gone');

/**
 * `value` without the placeholders of `names`: their keys go, and with them an object left empty
 * and a list item (`{name, value}`) left with no placeholder of its own.
 */
function without(value: unknown, names: readonly string[]): unknown {
  if (typeof value === 'string') return variables(value).some((v) => names.includes(v)) ? GONE : value;
  if (Array.isArray(value)) {
    const kept = value.flatMap((item) => {
      const next = without(item, names);
      return next === GONE || (variables(item).length > 0 && variables(next).length === 0) ? [] : [next];
    });
    return value.length > 0 && kept.length === 0 ? GONE : kept;
  }
  if (!isObject(value)) return value;
  const kept = Object.entries(value).map(([key, item]) => [key, without(item, names)] as const).filter(([, item]) => item !== GONE);
  return Object.keys(value).length > 0 && kept.length === 0 ? GONE : Object.fromEntries(kept);
}

/** The template no longer asking for `detail`. */
export function withoutDetail(template: ShopOrderTemplate, detail: OrderDetail): ShopOrderTemplate {
  const next = without(template.arguments, ORDER_DETAILS[detail]);
  return { ...template, arguments: next === GONE ? {} : next };
}

/** `text` as a template, or null when it is not a JSON object with its parts. */
export function parseOrder(text: string): ShopOrderTemplate | null {
  try {
    const value: unknown = JSON.parse(text);
    return isObject(value) && 'arguments' in value ? (value as unknown as ShopOrderTemplate) : null;
  } catch {
    return null;
  }
}
