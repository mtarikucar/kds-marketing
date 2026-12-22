import type { TFunction } from 'i18next';
import { isKindKey, kindsInGroup } from './capabilities';

/** Capability groups a requirement expression may name (`jt_capability::KindGroup`). */
export const CAPABILITY_GROUPS = [
  'social_account', 'messaging', 'telephony', 'community', 'ads', 'calendar',
  'device', 'agent_connection', 'computer_access', 'third_party', 'commerce', 'tool',
] as const;
export type CapabilityGroupKey = (typeof CAPABILITY_GROUPS)[number];
export function isGroupKey(key: string): key is CapabilityGroupKey {
  return (CAPABILITY_GROUPS as readonly string[]).includes(key);
}

/** A requirement line's alternatives when it gates (kind or group keys joined by `|`), else null. */
export function requirementTerms(line: string): string[] | null {
  const terms = line.split('|').map(term => term.trim());
  if (terms.some(term => !term || !(isKindKey(term) || isGroupKey(term)))) return null;
  return new Set(terms).size === terms.length ? terms : null;
}

/** A requirement in words: "Mesajlaşma", or "E-posta kutusu, SMS hattı veya WhatsApp Business". */
export function requirementLabel(t: TFunction, line: string, or: string): string {
  const terms = requirementTerms(line);
  if (!terms) return line;
  const labels = terms.map(term => isGroupKey(term) ? t(`capabilities.groups.${term}`) : t(`capabilities.kinds.${term}` as never));
  return labels.length > 1 ? `${labels.slice(0, -1).join(', ')} ${or} ${labels[labels.length - 1]}` : labels[0];
}

/** The capability kinds any of `lines` accepts: a group's every kind, a kind itself. */
export function requirementKinds(lines: readonly string[]): string[] {
  const kinds = lines.flatMap(line => requirementTerms(line) ?? []).flatMap(term => isGroupKey(term) ? kindsInGroup(term).map(k => k.key as string) : [term]);
  return [...new Set(kinds)];
}

/** Where a module's missing account is connected: the one picker, narrowed to what it takes. */
export function connectForModule(moduleId: string): string {
  return `/capabilities?new=1&for=${encodeURIComponent(moduleId)}`;
}
