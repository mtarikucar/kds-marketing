import { useMemo, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { ChevronLeft, ChevronRight } from 'lucide-react';
import { stageOf, type PostRow } from '@/api/postsPage';
import { Button, cn, Skeleton } from '@/components/ui';
import { ChannelBadge, StatusPill } from './PostsTable';
import { failReason } from './words';

const COPY = {
  tr: {
    week: 'Hafta', today: 'Bugün', prev: 'Önceki hafta', next: 'Sonraki hafta',
    approvals: 'Onayını bekleyenler', approvalsHint: 'Stüdyo\'dan gelen hazır içerikler. Onaylarsan gününe yerleşir.',
    noApprovals: 'Onay bekleyen yok.',
    problems: 'Paylaşılamayanlar', undated: 'Günü belli değil', nothing: 'Bu gün paylaşım yok.',
    days: ['Pzt', 'Sal', 'Çar', 'Per', 'Cum', 'Cmt', 'Paz'],
  },
  en: {
    week: 'Week', today: 'Today', prev: 'Previous week', next: 'Next week',
    approvals: 'Waiting for your approval', approvalsHint: 'Finished contents from the Studio. Approved, they take their day.',
    noApprovals: 'Nothing waiting.',
    problems: 'Could not post', undated: 'No day yet', nothing: 'Nothing posted this day.',
    days: ['Mon', 'Tue', 'Wed', 'Thu', 'Fri', 'Sat', 'Sun'],
  },
};

const dayKey = (d: Date) => `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, '0')}-${String(d.getDate()).padStart(2, '0')}`;
function mondayOf(d: Date): Date {
  const m = new Date(d.getFullYear(), d.getMonth(), d.getDate());
  m.setDate(m.getDate() - ((m.getDay() + 6) % 7));
  return m;
}
const when = (r: PostRow) => r.published_at ?? r.publish_at;

function Entry({ row, onSelect, selected }: { row: PostRow; onSelect: (r: PostRow) => void; selected: boolean }) {
  const { t, i18n } = useTranslation();
  const at = when(row);
  const time = at ? new Date(at).toLocaleTimeString(i18n.language, { hour: '2-digit', minute: '2-digit' }) : '';
  return (
    <li>
      <button type="button" onClick={() => onSelect(row)} className={cn('flex w-full flex-col gap-1 rounded-lg border bg-background p-2 text-left text-xs hover:border-primary focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring', selected ? 'border-primary' : 'border-border')}>
        {time && <span className="whitespace-nowrap font-semibold tabular-nums">{time}</span>}
        <span className="min-w-0"><ChannelBadge channel={row.channel} /></span>
        <span className="line-clamp-3 min-w-0 text-[0.8125rem] font-medium leading-4 [overflow-wrap:anywhere]">{row.title}</span>
        <StatusPill row={row} />
        {row.status === 'failed' && (
          <span className="line-clamp-2 text-[0.6875rem] leading-4 text-danger first-letter:uppercase">{failReason(t, row.fail_reason ?? row.waits.find((w) => w.code === 'failed')?.facts.reason)}</span>
        )}
      </button>
    </li>
  );
}

/**
 * Takvim's own screen: the week, day by day, with what goes out on which account and when, and
 * beside it what waits for the owner's yes; a post opens its panel to approve, move or cancel.
 */
export function PublishCalendar({ rows, loading, onSelect, selectedId, more }: {
  rows: PostRow[];
  loading: boolean;
  onSelect: (row: PostRow) => void;
  selectedId?: string;
  more?: React.ReactNode;
}) {
  const { i18n } = useTranslation();
  const copy = i18n.language?.startsWith('en') ? COPY.en : COPY.tr;
  const [start, setStart] = useState(() => mondayOf(new Date()));
  const days = useMemo(() => Array.from({ length: 7 }, (_, i) => { const d = new Date(start); d.setDate(d.getDate() + i); return d; }), [start]);
  const today = dayKey(new Date());
  const posting = useMemo(() => rows.filter((r) => r.kind !== 'content' && r.kind !== 'need' && (!!when(r) || ['onay', 'yayin', 'sonuc'].includes(stageOf(r)))), [rows]);
  const byDay = useMemo(() => {
    const map = new Map<string, PostRow[]>();
    for (const r of posting) {
      const at = when(r);
      if (!at) continue;
      const k = dayKey(new Date(at));
      map.set(k, [...(map.get(k) ?? []), r]);
    }
    for (const list of map.values()) list.sort((a, b) => (when(a) ?? '').localeCompare(when(b) ?? ''));
    return map;
  }, [posting]);
  const approvals = posting.filter((r) => r.waits.some((w) => w.code === 'approval' || w.code === 'posting_screen'));
  const failed = posting.filter((r) => r.status === 'failed');
  const undated = posting.filter((r) => !when(r) && !approvals.includes(r) && !failed.includes(r));
  const shift = (n: number) => setStart((s) => { const d = new Date(s); d.setDate(d.getDate() + n * 7); return d; });
  const range = `${days[0].toLocaleDateString(i18n.language, { day: 'numeric', month: 'short' })} – ${days[6].toLocaleDateString(i18n.language, { day: 'numeric', month: 'short', year: 'numeric' })}`;

  const side = (title: string, list: PostRow[], hint?: string, none?: string, tone?: string) => (
    <section className="rounded-2xl border border-border bg-surface p-3">
      <h2 className={cn('flex items-center justify-between text-sm font-semibold', tone)}>{title}<span className="rounded-full bg-surface-muted px-2 text-xs text-muted-foreground">{list.length}</span></h2>
      {hint && <p className="mb-2 text-xs text-muted-foreground">{hint}</p>}
      {list.length === 0 ? <p className="text-xs text-muted-foreground">{none}</p> : (
        <ul className="flex flex-col gap-2">{list.map((r) => <Entry key={r.id} row={r} onSelect={onSelect} selected={r.id === selectedId} />)}</ul>
      )}
    </section>
  );

  return (
    // The week keeps the width its days need: with a post open beside it, what waits goes under it.
    <div className="flex min-w-0 flex-col gap-4 lg:flex-row lg:flex-wrap lg:items-start">
      <div className="min-w-0 lg:flex-[999_1_40rem]">
        <div className="mb-3 flex flex-wrap items-center gap-2">
          <Button size="sm" variant="outline" aria-label={copy.prev} onClick={() => shift(-1)}><ChevronLeft className="h-4 w-4" aria-hidden="true" /></Button>
          <Button size="sm" variant="outline" onClick={() => setStart(mondayOf(new Date()))}>{copy.today}</Button>
          <Button size="sm" variant="outline" aria-label={copy.next} onClick={() => shift(1)}><ChevronRight className="h-4 w-4" aria-hidden="true" /></Button>
          <span className="text-sm font-semibold">{range}</span>
        </div>
        <ol data-tour="posts-list" aria-label={copy.week} className="grid grid-cols-1 gap-2 sm:grid-cols-7">
          {days.map((d, i) => {
            const k = dayKey(d);
            const list = byDay.get(k) ?? [];
            return (
              <li key={k} className={cn('flex min-w-0 flex-col rounded-xl border p-2 sm:min-h-[8rem]', k === today ? 'border-primary bg-primary/5' : 'border-border bg-surface')}>
                <p className="mb-2 flex items-baseline justify-between text-xs">
                  <span className="font-semibold">{copy.days[i]}</span>
                  <span className={cn('tabular-nums', k === today ? 'font-bold text-primary' : 'text-muted-foreground')}>{d.getDate()}</span>
                </p>
                {loading ? <Skeleton className="h-12 w-full" /> : list.length === 0 ? <p className="text-[0.6875rem] text-muted-foreground sm:sr-only">{copy.nothing}</p> : (
                  <ul className="flex flex-col gap-1.5">{list.map((r) => <Entry key={r.id} row={r} onSelect={onSelect} selected={r.id === selectedId} />)}</ul>
                )}
              </li>
            );
          })}
        </ol>
        {more && <div className="mt-3">{more}</div>}
      </div>
      <div className="order-first flex w-full flex-col gap-3 lg:order-none lg:w-auto lg:flex-[1_1_16rem]">
        {side(copy.approvals, approvals, copy.approvalsHint, copy.noApprovals)}
        {failed.length > 0 && side(copy.problems, failed, undefined, undefined, 'text-danger')}
        {undated.length > 0 && side(copy.undated, undated)}
      </div>
    </div>
  );
}
