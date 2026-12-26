import { useState } from 'react';
import { useQuery } from '@tanstack/react-query';
import { getReport, type KindTimes } from '@/api/community';
import { COMMENT_LABELS } from '@/api/types';
import { QueryState } from '@/components/QueryState';
import { SegmentedControl, StatCard } from '@/components/ui';
import { useInboxKey } from '../InboxShared';
import { Section } from './shared';
import { fill, useWords } from './words';

const DAYS = ['7', '30', '90'] as const;

/** The kinds of one side (comments, messages) as one row of figures. */
function side(times: KindTimes[], comments: boolean) {
  const rows = times.filter((t) => t.comments === comments);
  const sum = (pick: (t: KindTimes) => number) => rows.reduce((n, t) => n + pick(t), 0);
  // The middle of several kinds is not known from their middles: the busiest kind speaks.
  const busiest = [...rows].sort((a, b) => b.answered - a.answered)[0];
  return { waits: sum((t) => t.waits), waiting: sum((t) => t.waiting), inTarget: sum((t) => t.in_target), target: rows[0]?.target_hours ?? 0, median: busiest?.median_minutes ?? null };
}

function Bars({ rows }: { rows: { key: string; label: string; count: number }[] }) {
  const most = Math.max(1, ...rows.map((r) => r.count));
  return (
    <ul className="space-y-2 p-4 text-sm">
      {rows.map((r) => (
        <li key={r.key} className="grid grid-cols-[8rem_1fr_2.5rem] items-center gap-3">
          <span className="truncate">{r.label}</span>
          <span className="h-2 overflow-hidden rounded-full bg-surface-muted" aria-hidden="true"><span className="block h-full rounded-full bg-primary" style={{ width: `${(r.count / most) * 100}%` }} /></span>
          <span className="text-right tabular-nums">{r.count}</span>
        </li>
      ))}
    </ul>
  );
}

/** How fast customers were answered, what the comments say and who writes most. */
export function Numbers() {
  const w = useWords();
  const key = useInboxKey();
  const [days, setDays] = useState<(typeof DAYS)[number]>('30');
  const report = useQuery({ queryKey: [...key, 'community-report', days], queryFn: () => getReport(Number(days)) });
  const time = (minutes: number | null) => (minutes === null ? '—' : minutes < 90 ? fill(w.numbers.min, { n: minutes }) : fill(w.numbers.hour, { n: Math.round(minutes / 60) }));
  const data = report.data;
  const labels = COMMENT_LABELS.map((l) => ({ key: l, label: w.labels[l], count: data?.labels[l] ?? 0 })).filter((r) => r.count > 0);
  return (
    <div className="space-y-4">
      <SegmentedControl aria-label={w.tabs.numbers} value={days} onChange={setDays} options={DAYS.map((d) => ({ value: d, label: fill(w.numbers.days, { n: d }) }))} />
      <QueryState query={report}>
        {data && (
          <>
            {[true, false].map((comments) => {
              const s = side(data.times, comments);
              const name = comments ? w.numbers.comments : w.numbers.messages;
              return (
                <Section key={name} title={name}>
                  {s.waits === 0 ? <p className="p-4 text-sm text-muted-foreground">{w.numbers.none}</p> : (
                    <div className="grid gap-3 p-4 sm:grid-cols-3">
                      <StatCard label={fill(w.numbers.inTarget, { h: s.target })} value={`%${Math.round((s.inTarget / s.waits) * 100)}`} tone={s.inTarget / s.waits >= 0.9 ? 'success' : 'warning'} />
                      <StatCard label={w.numbers.median} value={time(s.median)} />
                      <StatCard label={w.numbers.waiting} value={String(s.waiting)} tone={s.waiting ? 'warning' : 'neutral'} />
                    </div>
                  )}
                </Section>
              );
            })}
            {labels.length > 0 && <Section title={w.numbers.labels}><Bars rows={labels} /></Section>}
            {data.complaint_topics.length > 0 && <Section title={w.numbers.topics}><Bars rows={data.complaint_topics.map((t) => ({ key: t.topic, label: t.topic, count: t.count }))} /></Section>}
            <Section title={w.numbers.cases}>
              <p className="p-4 text-sm"><strong className="tabular-nums">{data.cases_opened}</strong> {w.numbers.opened} · <strong className="tabular-nums">{data.cases_closed}</strong> {w.numbers.closed}</p>
            </Section>
            {data.regulars.length > 0 && (
              <Section title={w.numbers.regulars}>
                <ul className="divide-y divide-border text-sm">
                  {data.regulars.map((r) => (
                    <li key={r.person_id} className="flex items-center justify-between gap-3 px-4 py-3">
                      <span className="min-w-0 truncate font-medium">{r.name}</span>
                      <span className="shrink-0 text-xs text-muted-foreground">{fill(w.numbers.wrote, { d: r.days, m: r.messages })}</span>
                    </li>
                  ))}
                </ul>
              </Section>
            )}
          </>
        )}
      </QueryState>
    </div>
  );
}
