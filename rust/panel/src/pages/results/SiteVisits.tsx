import { useState } from 'react';
import { useQuery } from '@tanstack/react-query';
import { useTranslation } from 'react-i18next';
import { Code2 } from 'lucide-react';
import { getSite, type SiteCount } from '@/api/results';
import { useSession } from '@/auth/useSession';
import { CopyField } from '@/components/CopyField';
import { QueryState } from '@/components/QueryState';
import { Button } from '@/components/ui';
import { platformName } from '@/pages/posts/words';
import { countWords, words as wordsIn } from './words';

const TR = {
  title: 'Siten', days: 'Son 30 gün', line: 'Site satırı', put: 'Bu satırı sitenin her sayfasına ekle', waits: 'Site henüz ses vermedi', none: 'Bu dönemde ziyaret yok', show: 'Satırı göster',
  visits: 'ziyaret', carts: 'sepet',
};
const EN: typeof TR = {
  title: 'Your site', days: 'Last 30 days', line: 'Site line', put: 'Add this line to every page of your site', waits: 'Nothing heard from the site yet', none: 'No visits in this period', show: 'Show the line',
  visits: 'visits', carts: 'carts',
};

type Sources = Partial<Record<string, SiteCount>>;

export const siteTotals = (sources: Sources | undefined): SiteCount =>
  Object.values(sources ?? {}).reduce<SiteCount>((all, c) => ({ visits: all.visits + (c?.visits ?? 0), carts: all.carts + (c?.carts ?? 0) }), { visits: 0, carts: 0 });

/** Visits by where they came from, the most first; what went into the cart stands beside them. */
export function SiteSources({ sources }: { sources: Sources }) {
  const { i18n } = useTranslation();
  const copy = i18n.language?.startsWith('en') ? EN : TR;
  const w = wordsIn(i18n.language);
  const rows = Object.entries(sources).flatMap(([k, c]) => (c ? [{ k, ...c }] : [])).sort((a, b) => b.visits - a.visits || b.carts - a.carts);
  const most = Math.max(1, ...rows.map((r) => r.visits));
  const cell = 'pl-3 text-right tabular-nums';
  return (
    <table className="w-full text-sm">
      <thead><tr className="text-xs text-muted-foreground"><th /><th /><th className={`${cell} font-medium`}>{copy.visits}</th><th className={`${cell} font-medium`}>{copy.carts}</th></tr></thead>
      <tbody>
        {rows.map((r) => (
          <tr key={r.k}>
            <th scope="row" className="whitespace-nowrap py-1 pr-3 text-left font-normal">{w.from[r.k] ?? platformName(r.k)}</th>
            <td className="w-full"><span className="block h-2 rounded-full bg-primary" style={{ width: `${(r.visits / most) * 100}%` }} /></td>
            <td className={cell}>{countWords(r.visits, i18n.language)}</td>
            <td className={cell}>{countWords(r.carts, i18n.language)}</td>
          </tr>
        ))}
      </tbody>
    </table>
  );
}

/** The business's own site: what came to it from where, or the line that makes it count. */
export function SiteVisits() {
  const { i18n } = useTranslation();
  const copy = i18n.language?.startsWith('en') ? EN : TR;
  const workspace = useSession().data?.current_workspace;
  const site = useQuery({ queryKey: ['results-site', workspace], queryFn: getSite, enabled: !!workspace });
  const [line, setLine] = useState(false);
  const out = site.data;
  // A server without a public address has nothing a site could call.
  if (out && !out.snippet && !out.last_at) return null;
  const heard = siteTotals(out?.sources).visits > 0;
  return (
    <section aria-labelledby="results-site" className="min-w-0 rounded-lg border border-border bg-surface p-4 shadow-xs">
      <div className="mb-2 flex items-center justify-between gap-2">
        <h2 id="results-site" className="text-sm font-semibold">{copy.title}</h2>
        {heard && <span className="text-xs text-muted-foreground">{copy.days}</span>}
      </div>
      <QueryState query={site}>
        {heard ? <SiteSources sources={out!.sources} /> : <p className="text-sm text-muted-foreground">{out?.last_at ? copy.none : copy.put}</p>}
        {out?.snippet && (line || !heard ? (
          <div className="mt-2 space-y-1"><CopyField label={copy.line} value={out.snippet} />{!out.last_at && <p className="text-xs text-muted-foreground">{copy.waits}</p>}</div>
        ) : (
          <Button size="sm" variant="ghost" className="mt-1" onClick={() => setLine(true)}><Code2 aria-hidden="true" className="h-3.5 w-3.5" />{copy.show}</Button>
        ))}
      </QueryState>
    </section>
  );
}
