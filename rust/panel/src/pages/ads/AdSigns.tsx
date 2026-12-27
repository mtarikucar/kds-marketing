import { AlertTriangle } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import type { Campaign, Sign } from '@/api/ads';
import { formatNumber } from '@/lib/format';
import { useAdsCopy } from './words';

const number = (v: unknown) => (typeof v === 'number' ? v : 0);

/** What asks for a look on a running campaign, each with the ad it is about. */
export function AdSigns({ campaign: c }: { campaign: Campaign }) {
  const { t, i18n } = useTranslation();
  const copy = useAdsCopy();
  const signs = (c.signs ?? []).filter((s) => copy.sign[s.kind]);
  if (!signs.length) return null;
  const read = (s: Sign) => ({
    n: (k: string) => formatNumber(number(s.data[k]), i18n.language),
    // Kept in hundredths: `230` is 2.3.
    x: (k: string) => formatNumber(number(s.data[k]) / 100, i18n.language),
    sec: (k: string) => formatNumber(Math.round(number(s.data[k]) / 100) / 10, i18n.language),
    s: (k: string) => String(s.data[k] ?? ''),
    on: (k: string) => s.data[k] === true,
  });
  return (
    <ul aria-label={copy.signs} className="divide-y divide-warning/20 rounded-lg border border-warning/30 bg-warning-subtle px-4 text-sm">
      {signs.map((s, i) => (
        <li key={i} className="flex items-start gap-2 py-2">
          <AlertTriangle className="mt-0.5 h-4 w-4 shrink-0 text-warning" aria-hidden="true" />
          <span className="min-w-0 [overflow-wrap:anywhere]">
            {s.ad !== null && <strong className="font-medium">{c.plan?.ads[s.ad]?.name || t('adCampaigns.adNumber', { n: s.ad + 1 })}: </strong>}
            {copy.sign[s.kind](read(s))}
          </span>
        </li>
      ))}
    </ul>
  );
}
