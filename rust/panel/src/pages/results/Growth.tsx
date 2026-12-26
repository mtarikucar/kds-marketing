import { useState } from 'react';
import { useTranslation } from 'react-i18next';
import type { FormatRow, Growth, Week } from '@/api/results';
import { cn } from '@/components/ui';
import { formatName, platformName } from '@/pages/posts/words';
import { sparkBand } from '@/pages/social/AccountHeader';
import { countWords, percentWords, words as wordsIn } from './words';

const TR = {
  accounts: 'Hesaplar hafta hafta', week: 'Hafta', yearly: 'yıllık hız', usual: 'bu boyuttaki hesaplarda', formats: 'Biçimlere göre ortanca paylaşım',
  posts: 'Paylaşım', engagement: 'Etkileşim oranı', saves: 'Kaydetme oranı', shares: 'Gönderme oranı', first: 'İlk hafta ölçüldü. Çizgi gelecek hafta başlar.',
};
const EN: typeof TR = {
  accounts: 'Accounts week by week', week: 'Week', yearly: 'yearly pace', usual: 'usual for this size', formats: 'The middle post of each format',
  posts: 'Posts', engagement: 'Engagement rate', saves: 'Save rate', shares: 'Share rate', first: 'The first week is measured. The line starts next week.',
};
const useCopy = () => (useTranslation().i18n.language?.startsWith('en') ? EN : TR);

const W = 520;
const H = 120;
const PAD = 10;
const day = (iso: string, language: string) => new Intl.DateTimeFormat(language.startsWith('en') ? 'en-GB' : 'tr-TR', { day: 'numeric', month: 'short', timeZone: 'UTC' }).format(new Date(`${iso}T00:00:00Z`));

/** Followers at the end of each week as one line; the week under the pointer tells its number. */
function FollowerLine({ weeks }: { weeks: Week[] }) {
  const { i18n } = useTranslation();
  const w = wordsIn(i18n.language);
  const [at, setAt] = useState<number | null>(null);
  const known = weeks.filter((x): x is Week & { followers: number } => x.followers != null);
  const band = sparkBand(known.map((x) => x.followers));
  if (!band || known.length < 2) return null;
  const first = Date.parse(known[0].from);
  const span = Date.parse(known.at(-1)!.from) - first;
  const points = known.map((x) => ({
    ...x,
    x: PAD + ((Date.parse(x.from) - first) / span) * (W - 2 * PAD),
    y: H - PAD - ((x.followers - band.lo) / (band.hi - band.lo)) * (H - 2 * PAD),
  }));
  const shown = points[at ?? points.length - 1];
  return (
    <figure className="min-w-0">
      <figcaption className="text-xs text-muted-foreground">
        <span className="tabular-nums text-foreground">{countWords(shown.followers, i18n.language)}</span> {w.sums.followers.toLocaleLowerCase(i18n.language)} · {day(shown.from, i18n.language)}
      </figcaption>
      <svg viewBox={`0 0 ${W} ${H}`} role="img" aria-label={`${w.sums.followers}: ${known[0].followers} → ${known.at(-1)!.followers}`} className="mt-1 h-auto w-full text-primary"
        onPointerLeave={() => setAt(null)}
        onPointerMove={(e) => {
          const box = e.currentTarget.getBoundingClientRect();
          const x = ((e.clientX - box.left) / box.width) * W;
          setAt(points.reduce((best, p, i) => (Math.abs(p.x - x) < Math.abs(points[best].x - x) ? i : best), 0));
        }}>
        <line x1={PAD} x2={W - PAD} y1={H - 1} y2={H - 1} className="stroke-border" strokeWidth="1" />
        {at != null && <line x1={shown.x} x2={shown.x} y1={0} y2={H} className="stroke-border-strong" strokeWidth="1" />}
        <polyline points={points.map((p) => `${p.x},${p.y}`).join(' ')} fill="none" stroke="currentColor" strokeWidth="2" strokeLinejoin="round" strokeLinecap="round" />
        <circle cx={shown.x} cy={shown.y} r="5" fill="currentColor" className="stroke-surface" strokeWidth="2" />
      </svg>
    </figure>
  );
}

function Account({ account }: { account: Growth }) {
  const copy = useCopy();
  const { i18n } = useTranslation();
  const w = wordsIn(i18n.language);
  const n = (v: number | null) => (v == null ? '—' : countWords(v, i18n.language));
  const latest = [...account.weeks].reverse().slice(0, 4);
  const pace = account.yearly_percent;
  return (
    <li className="min-w-0">
      <div className="flex flex-wrap items-baseline gap-x-3">
        <h3 className="font-medium">{platformName(account.channel)}{account.name && <span className="text-muted-foreground"> · {account.name}</span>}</h3>
        {pace != null && (
          <span className="text-xs text-muted-foreground">
            {copy.yearly} <span className={cn('font-medium', pace > 0 ? 'text-success' : pace < 0 ? 'text-danger' : '')}>{percentWords(pace, i18n.language)}</span>
            {account.usual_yearly_percent != null && ` · ${copy.usual} ${percentWords(account.usual_yearly_percent, i18n.language)}`}
          </span>
        )}
      </div>
      {account.weeks.length > 1 ? <FollowerLine weeks={account.weeks} /> : <p className="text-xs text-muted-foreground">{copy.first}</p>}
      <div className="mt-2 overflow-x-auto">
        <table className="w-full text-sm">
          <thead>
            <tr className="text-xs text-muted-foreground">
              <th className="pb-1 text-left font-medium">{copy.week}</th>
              {[w.sums.followers, w.sums.reach, w.sums.profile_visits, w.sums.link_clicks].map((h) => <th key={h} className="pb-1 pl-3 text-right font-medium">{h}</th>)}
            </tr>
          </thead>
          <tbody>
            {latest.map((x) => (
              <tr key={x.from} className="border-t border-border tabular-nums">
                <td className="whitespace-nowrap py-1.5">{day(x.from, i18n.language)}</td>
                <td className="whitespace-nowrap py-1.5 pl-3 text-right">{n(x.followers)}{!!x.gained && <span className={cn('ms-1 text-xs', x.gained > 0 ? 'text-success' : 'text-danger')}>{x.gained > 0 ? '+' : ''}{n(x.gained)}</span>}</td>
                <td className="py-1.5 pl-3 text-right">{n(x.reach)}</td>
                <td className="py-1.5 pl-3 text-right">{n(x.profile_visits)}</td>
                <td className="py-1.5 pl-3 text-right">{n(x.link_clicks)}</td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
    </li>
  );
}

export function Accounts({ accounts }: { accounts: Growth[] }) {
  const copy = useCopy();
  if (accounts.length === 0) return null;
  return (
    <section aria-labelledby="results-accounts" className="min-w-0 rounded-lg border border-border bg-surface p-4 shadow-xs">
      <h2 id="results-accounts" className="mb-3 text-sm font-semibold">{copy.accounts}</h2>
      <ul className={cn('grid gap-6', accounts.length > 1 && 'lg:grid-cols-2')}>{accounts.map((a) => <Account key={a.capability_id} account={a} />)}</ul>
    </section>
  );
}

/** Each format's middle post on each account, the furthest reaching first. */
export function Formats({ rows }: { rows: FormatRow[] }) {
  const copy = useCopy();
  const { t, i18n } = useTranslation();
  const w = wordsIn(i18n.language);
  if (rows.length === 0) return null;
  const many = new Set(rows.map((r) => r.capability_id)).size > 1;
  const pct = (v?: number) => (v == null ? '—' : percentWords(v, i18n.language));
  return (
    <section aria-labelledby="results-formats" className="min-w-0 rounded-lg border border-border bg-surface p-4 shadow-xs">
      <h2 id="results-formats" className="mb-3 text-sm font-semibold">{copy.formats}</h2>
      <div className="overflow-x-auto">
        <table className="w-full text-sm">
          <thead>
            <tr className="text-xs text-muted-foreground">
              <th className="pb-1 text-left font-medium" />
              {[copy.posts, w.sums.reach, copy.engagement, copy.saves, copy.shares].map((h) => <th key={h} className="pb-1 pl-3 text-right font-medium">{h}</th>)}
            </tr>
          </thead>
          <tbody>
            {rows.map((r) => (
              <tr key={`${r.capability_id}:${r.format}`} className="border-t border-border tabular-nums">
                <td className="py-1.5">{formatName(t, r.format)}{many && <span className="text-muted-foreground"> · {platformName(r.channel)}</span>}</td>
                <td className="py-1.5 pl-3 text-right">{r.posts}</td>
                <td className="py-1.5 pl-3 text-right font-medium">{r.median_reach == null ? '—' : countWords(r.median_reach, i18n.language)}</td>
                <td className="py-1.5 pl-3 text-right">{pct(r.median_engagement_rate)}</td>
                <td className="py-1.5 pl-3 text-right">{pct(r.median_save_rate)}</td>
                <td className="py-1.5 pl-3 text-right">{pct(r.median_share_rate)}</td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
    </section>
  );
}
