import type { ReactNode } from 'react';
import { useTranslation } from 'react-i18next';
import { ExternalLink } from 'lucide-react';
import type { Facts, PostFact, ReviewBody, ReviewRow, Sums } from '@/api/reviews';
import { cn } from '@/components/ui';
import { formatName, platformName } from '@/pages/posts/words';
import { SiteSources, siteTotals } from './SiteVisits';
import { countWords, moneyWords, percentWords, words as wordsIn } from './words';

const TONE: Record<string, string> = {
  good: 'bg-success-subtle text-success', weak: 'bg-warning-subtle text-warning', slow: 'bg-warning-subtle text-warning',
  change: 'bg-warning-subtle text-warning', missing: 'bg-danger-subtle text-danger', broken: 'bg-danger-subtle text-danger', poor: 'bg-danger-subtle text-danger',
};

/** The period's numbers, each with the period before under it; only what was counted. */
function Numbers({ now, before }: { now: Sums; before: Sums }) {
  const { i18n } = useTranslation();
  const w = wordsIn(i18n.language);
  const n = (v: number) => countWords(v, i18n.language);
  const money = (s: Sums, v: number) => moneyWords(v, s.currency, i18n.language);
  const rows: { label: string; is: number; was: number | null; show: (s: Sums, v: number) => string }[] = [];
  const count = (label: string, key: 'posts' | 'stories' | 'reach' | 'engagements' | 'followers' | 'profile_visits' | 'link_clicks' | 'sales', shown = true) => {
    const is = now[key];
    if (is != null && shown) rows.push({ label, is, was: before[key], show: (_, v) => n(v) });
  };
  count(w.sums.posts, 'posts');
  count(w.sums.stories, 'stories', now.stories + before.stories > 0);
  count(w.sums.reach, 'reach');
  count(w.sums.engagements, 'engagements');
  count(w.sums.followers, 'followers');
  count(w.sums.profile_visits, 'profile_visits');
  count(w.sums.link_clicks, 'link_clicks');
  if (now.sales + before.sales > 0) {
    count(w.sums.sales, 'sales');
    rows.push({ label: w.sums.revenue, is: now.revenue_minor, was: before.revenue_minor, show: money });
  }
  const spent = now.spent_minor + before.spent_minor > 0;
  if (spent) rows.push({ label: w.sums.spent, is: now.spent_minor, was: before.spent_minor, show: money });
  // A shorter time and fewer unanswered messages are the better ones, as is a lower cost.
  const time = (minutes: number) => (Math.abs(minutes) >= 2880 ? `${n(Math.round(minutes / 1440))} ${w.days}`
    : Math.abs(minutes) >= 120 ? `${n(Math.round(minutes / 60))} ${w.hours}` : `${n(minutes)} ${w.minutes}`);
  const less = new Set([w.sums.perResult, w.sums.post, w.sums.idea, w.sums.shoot, w.sums.reply, w.sums.unanswered]);
  const extra = (label: string, is: number | null | undefined, was: number | null | undefined, show: (s: Sums, v: number) => string) => {
    if (is != null) rows.push({ label, is, was: was ?? null, show });
  };
  if ((now.orders ?? 0) + (before.orders ?? 0) > 0) extra(w.sums.orders, now.orders, before.orders, (_, v) => n(v));
  extra(w.sums.paid, now.paid_minor, before.paid_minor, money);
  extra(w.sums.impressions, now.impressions, before.impressions, (_, v) => n(v));
  extra(w.sums.clicks, now.clicks, before.clicks, (_, v) => n(v));
  extra(w.sums.results, now.results, before.results, (_, v) => n(v));
  extra(w.sums.perResult, now.cost_per_result_minor, before.cost_per_result_minor, money);
  extra(w.sums.work, now.work_minor, before.work_minor, money);
  extra(w.sums.post, now.post_minor, before.post_minor, money);
  extra(w.sums.idea, now.idea_days, before.idea_days, (_, v) => `${n(v)} ${w.days}`);
  extra(w.sums.shoot, now.shoot_days, before.shoot_days, (_, v) => `${n(v)} ${w.days}`);
  extra(w.sums.reply, now.reply_minutes, before.reply_minutes, (_, v) => time(v));
  if ((now.unanswered ?? 0) + (before.unanswered ?? 0) > 0) extra(w.sums.unanswered, now.unanswered, before.unanswered, (_, v) => n(v));
  const site = siteTotals(now.site);
  if (site.visits > 0) {
    const was = siteTotals(before.site);
    extra(w.sums.visits, site.visits, was.visits, (_, v) => n(v));
    extra(w.sums.carts, site.carts, was.carts, (_, v) => n(v));
  }
  return (
    <dl className="grid grid-cols-2 overflow-hidden rounded-lg border border-border bg-surface sm:grid-cols-4">
      {rows.map((r) => {
        const move = r.was == null ? 0 : r.is - r.was;
        return (
          <div key={r.label} className="-mb-px -me-px border-b border-e border-border px-4 py-3">
            <dt className="text-xs text-muted-foreground">{r.label}</dt>
            <dd className="mt-0.5 text-xl font-semibold tabular-nums">{r.show(now, r.is)}</dd>
            <dd className="text-xs tabular-nums text-muted-foreground">
              {move !== 0 && <span className={cn('font-medium', [w.sums.spent, w.sums.paid, w.sums.work].includes(r.label) ? '' : (move > 0) !== less.has(r.label) ? 'text-success' : 'text-danger')}>{move > 0 ? '+' : ''}{r.show(now, move)} · </span>}
              {w.before} {r.was == null ? '—' : r.show(before, r.was)}
            </dd>
          </div>
        );
      })}
    </dl>
  );
}

/** Where the period's customers say they heard of the business, the most named first. */
function Heard({ sums }: { sums: Sums }) {
  const { t, i18n } = useTranslation();
  const w = wordsIn(i18n.language);
  const orders = sums.orders ?? 0;
  const named = Object.entries(sums.heard ?? {}).sort((a, b) => b[1] - a[1]);
  const silent = orders - named.reduce((all, [, count]) => all + count, 0);
  const rows = [...named.map(([k, count]) => ({ label: t(`sales.heard.from.${k}`, { defaultValue: k }), count })), ...(silent > 0 ? [{ label: w.notAsked, count: silent }] : [])];
  return (
    <ul className="space-y-1.5 rounded-lg border border-border bg-surface p-4 text-sm">
      {rows.map((r) => (
        <li key={r.label} className="grid grid-cols-[9rem_1fr_2rem] items-center gap-3">
          <span>{r.label}</span>
          <span className="h-2 rounded-full bg-surface-muted"><span className={cn('block h-2 rounded-full', r.label === w.notAsked ? 'bg-border-strong' : 'bg-primary')} style={{ width: `${(r.count / orders) * 100}%` }} /></span>
          <span className="text-right tabular-nums">{countWords(r.count, i18n.language)}</span>
        </li>
      ))}
    </ul>
  );
}

function Post({ post }: { post: PostFact }) {
  const { t, i18n } = useTranslation();
  const w = wordsIn(i18n.language);
  const facts = [
    platformName(post.channel), post.format && formatName(t, post.format),
    post.reach != null && `${w.sums.reach} ${countWords(post.reach, i18n.language)}`,
    post.engagement_rate != null && `${w.sums.engagements} ${percentWords(post.engagement_rate, i18n.language)}`,
  ].filter(Boolean).join(' · ');
  return (
    <>
      <p className="font-medium [overflow-wrap:anywhere]">
        {post.url ? <a href={post.url} target="_blank" rel="noreferrer" className="hover:underline">{post.title}<ExternalLink aria-label={w.openPost} className="ms-1 inline h-3.5 w-3.5 text-muted-foreground print:hidden" /></a> : post.title}
      </p>
      <p className="text-xs text-muted-foreground">{facts}</p>
    </>
  );
}

const isAddress = (v: string) => /^https:\/\/\S+$/.test(v);

function Row({ row, posts, names }: { row: ReviewRow; posts: PostFact[]; names: Map<string, string> }) {
  const { i18n } = useTranslation();
  const w = wordsIn(i18n.language);
  const post = posts.find((p) => p.source === row.source);
  const state = row.state;
  const named = names.get(row.record_id ?? row.campaign ?? '');
  const rest = Object.entries(row).filter(([k]) => !['text', 'source', 'state', 'heading', 'campaign', 'idea_id', 'work', 'record_id'].includes(k));
  return (
    <li className="border-t border-border py-3 first:border-t-0 first:pt-0 last:pb-0 print:break-inside-avoid">
      <div className="flex flex-wrap items-start gap-x-3 gap-y-1">
        <div className="min-w-0 flex-1">
          {post && <Post post={post} />}
          {row.heading && <p className="font-medium">{w.values[row.heading] ?? row.heading}</p>}
          {named && <p className="font-medium [overflow-wrap:anywhere]">{named}</p>}
          <p className="[overflow-wrap:anywhere]">{row.text}</p>
        </div>
        {state && <span className={cn('rounded-full px-2 py-0.5 text-xs font-medium', TONE[state] ?? 'bg-surface-muted text-muted-foreground')}>{w.values[state] ?? state}</span>}
      </div>
      {rest.length > 0 && (
        <dl className="mt-1 text-sm text-muted-foreground">
          {rest.map(([k, v]) => (
            <div key={k} className="[overflow-wrap:anywhere]">
              <dt className="inline">{w.fields[k] ?? k}: </dt>
              <dd className="inline text-foreground">{isAddress(v) ? <a href={v} target="_blank" rel="noreferrer" className="underline">{new URL(v).hostname}</a> : w.values[v] ?? v}</dd>
            </div>
          ))}
        </dl>
      )}
    </li>
  );
}

function Section({ title, children }: { title: string; children: ReactNode }) {
  return (
    <section>
      <h2 className="mb-2 text-base font-semibold print:break-after-avoid">{title}</h2>
      {children}
    </section>
  );
}

/** An advertising review names its currency once, beside the sums. */
const inCurrency = (sums: Sums, facts: Facts): Sums => (facts.currency ? { ...sums, currency: facts.currency } : sums);

/** A review as its reader sees it: the summary, the numbers, then its other sections in order. */
export function ReportBody({ body }: { body: ReviewBody }) {
  const { i18n } = useTranslation();
  const w = wordsIn(i18n.language);
  const { facts, words } = body;
  const posts = [...(facts.best ?? []), ...(facts.worst ?? [])];
  // The records of the ideas' board a review names, by their title.
  const names = new Map(Object.values(facts).flatMap((v) => (Array.isArray(v) ? v : [])).flatMap((r: { id?: string; title?: string }) => (r.id && r.title ? [[r.id, r.title] as const] : [])));
  const paid = (facts.sources ?? []).filter((s) => s.spent_minor || s.sales || s.results);
  return (
    <div className="flex flex-col gap-7 leading-relaxed">
      {typeof words.summary === 'string' && <p className="whitespace-pre-line text-lg leading-relaxed [overflow-wrap:anywhere]">{words.summary}</p>}
      {facts.now && facts.before && <Section title={w.numbers}><Numbers now={inCurrency(facts.now, facts)} before={inCurrency(facts.before, facts)} /></Section>}
      {(facts.now?.orders ?? 0) > 0 && <Section title={w.heard}><Heard sums={facts.now!} /></Section>}
      {siteTotals(facts.now?.site).visits > 0 && <Section title={w.site}><div className="rounded-lg border border-border bg-surface p-4"><SiteSources sources={facts.now!.site!} /></div></Section>}
      {paid.length > 0 && (
        <Section title={w.money}>
          <div className="overflow-x-auto">
            <table className="w-full text-sm">
              <thead><tr className="text-xs text-muted-foreground"><th className="pb-1 text-left font-medium" /><th className="pb-1 pl-3 text-right font-medium">{w.sums.spent}</th><th className="pb-1 pl-3 text-right font-medium">{w.sums.reach}</th><th className="pb-1 pl-3 text-right font-medium">{w.sums.sales}</th><th className="pb-1 pl-3 text-right font-medium">{w.sums.revenue}</th></tr></thead>
              <tbody>
                {(facts.sources ?? []).map((s) => (
                  <tr key={s.source} className="border-t border-border">
                    <td className="py-1.5 [overflow-wrap:anywhere]">{s.kind === 'channel' ? platformName(s.label) : s.label || s.source}</td>
                    <td className="py-1.5 pl-3 text-right tabular-nums">{s.spent_minor ? moneyWords(s.spent_minor, s.currency, i18n.language) : '—'}</td>
                    <td className="py-1.5 pl-3 text-right tabular-nums">{s.reach == null ? '—' : countWords(s.reach, i18n.language)}</td>
                    <td className="py-1.5 pl-3 text-right tabular-nums">{s.sales}</td>
                    <td className="py-1.5 pl-3 text-right tabular-nums">{s.revenue_minor ? moneyWords(s.revenue_minor, s.currency, i18n.language) : '—'}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        </Section>
      )}
      {body.sections.filter((k) => k !== 'summary').map((k) => {
        const v = words[k];
        if (!v || v.length === 0) return null;
        return (
          <Section key={k} title={w.sections[k] ?? k}>
            {typeof v === 'string' ? <p className="whitespace-pre-line [overflow-wrap:anywhere]">{v}</p>
              : <ul className="rounded-lg border border-border bg-surface p-4">{v.map((r, i) => <Row key={i} row={r} posts={posts} names={names} />)}</ul>}
          </Section>
        );
      })}
    </div>
  );
}
