import type { TemplateAccount } from '@/api/types';

/** A changing part of a template's text, `{{name}}`, as the server reads one. */
const PART = /\{\{\s*([^{}]*?)\s*\}\}/g;

/** The changing parts of `body`, each once, in the order they come. */
export const partsOf = (body: string) => [...new Set([...body.matchAll(PART)].map((m) => m[1]))];

/** `body` with its changing parts filled; one without a value stays as it is written. */
export const filled = (body: string, values: Record<string, string>) =>
  body.replace(PART, (whole, name: string) => values[name]?.trim() || whole);

/** What WhatsApp would refuse about `body`, seen while it is written. */
export function bodyFault(body: string): 'edge' | 'variable' | null {
  const text = body.trim();
  const parts = partsOf(text);
  // All names, or all numbers counted from 1.
  const numbered = parts.some((name) => /^\d/.test(name));
  if (numbered ? !parts.every((_, n) => parts.includes(String(n + 1))) : parts.some((name) => !/^[a-z][a-z0-9_]*$/.test(name))) return 'variable';
  return /^\{\{[^{}]*\}\}|\{\{[^{}]*\}\}$/.test(text) ? 'edge' : null;
}

/** What a person types, as Meta takes a template's name: small letters, digits and `_`. */
export const templateName = (typed: string) =>
  typed
    .toLocaleLowerCase('tr')
    .replace(/\u0131/g, 'i')
    .normalize('NFKD')
    .replace(/[\u0300-\u036f]/g, '')
    .replace(/[^a-z0-9]+/g, '_')
    .replace(/^_/, '')
    .slice(0, 100);

/** A changing part's name in words. */
export const partLabel = (name: string) => name.replace(/_/g, ' ');

/** Whether the changing part `name` is the customer's name. */
export const isName = (name: string) => /^(customer_name|full_name|name|customer|musteri_adi|musteri|ad_soyad|ad|isim)$/.test(name);

export const accountOf = (accounts: TemplateAccount[] | undefined, id: string) => accounts?.find((a) => a.capability_id === id);
