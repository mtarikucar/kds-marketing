import { useTranslation } from 'react-i18next';
import { Link, useLocation } from 'react-router-dom';
import type { ProspectRow, ProspectStatus, ScoreBucket } from '@/api/types';
import { cn } from '@/components/ui';
import { formatRelative } from '@/lib/format';
import { usePoolCopy } from './copy';

/** The latest score, the same mark in the list and on the prospect: green from the top band only. */
export function ScoreMark({ score, bucket, className }: { score: number | undefined; bucket: ScoreBucket | null; className?: string }) {
  const copy = usePoolCopy();
  return (
    <span
      title={score === undefined ? copy('noScore') : copy('score', { score })}
      className={cn(
        'flex h-9 w-9 shrink-0 items-center justify-center rounded-md text-sm font-semibold tabular-nums',
        bucket === '75-100' ? 'bg-success-subtle text-success' : score !== undefined && 'bg-surface-muted',
        bucket === '50-74' ? 'text-foreground' : bucket !== '75-100' && 'text-muted-foreground',
        className,
      )}
    >
      <span className="sr-only">{copy(score === undefined ? 'noScore' : 'scoreWord')} </span>
      <span aria-hidden={score === undefined ? 'true' : undefined}>{score ?? '—'}</span>
    </span>
  );
}

const STATUS_DOT: Record<ProspectStatus, string> = {
  new: 'bg-info',
  qualified: 'bg-success',
  promoted: 'bg-primary',
  rejected: 'bg-border-strong',
  do_not_contact: 'bg-danger',
};

function StatusWord({ status }: { status: ProspectStatus }) {
  const { t } = useTranslation();
  return (
    <span className="inline-flex shrink-0 items-center gap-1.5 whitespace-nowrap font-medium text-foreground">
      <span aria-hidden="true" className={cn('h-2 w-2 rounded-full', STATUS_DOT[status])} />
      {t(`leads.status.${status}`)}
    </span>
  );
}

/**
 * One prospect as a card: the name opens it (the link covers the card); while selecting, the box
 * picks it. While the list has a wide page to itself the same facts of every card stand under one
 * another, so a column can be read down without lines or headings.
 */
export function PoolRow({
  row,
  group,
  current,
  wide,
  selecting,
  checked,
  onToggle,
}: {
  row: ProspectRow;
  /** Whom it belongs to: its audience's or its purpose's name, when it has one. */
  group?: string;
  current: boolean;
  /** The list has the page to itself. */
  wide: boolean;
  selecting: boolean;
  checked: boolean;
  onToggle: () => void;
}) {
  const { t } = useTranslation();
  const { search } = useLocation();
  const place = [row.district, row.city].filter(Boolean).join(', ');
  const about = [row.sector, place].filter(Boolean).join(' · ');
  return (
    <li
      className={cn(
        'relative flex items-center gap-3 rounded-lg border px-3 py-2.5 transition-colors',
        wide && 'xl:gap-4 xl:px-4',
        current ? 'border-primary bg-primary/10' : checked ? 'border-primary bg-surface' : 'border-border bg-surface hover:border-border-strong',
      )}
      data-testid="prospect-row"
    >
      {selecting && (
        <input
          type="checkbox"
          // Its hit area is the whole card, over the link, so a thumb need not find the box.
          className="z-10 h-4 w-4 shrink-0 before:absolute before:inset-0 before:content-['']"
          aria-label={t('leads.prospects.selectRow', { name: row.business_name })}
          checked={checked}
          onChange={onToggle}
        />
      )}
      <ScoreMark score={row.latest_score?.score} bucket={row.bucket} className="h-10 w-10" />
      <div className={cn('flex min-w-0 flex-1 flex-col gap-1', wide && 'xl:flex-row xl:items-center xl:gap-4')}>
        <div className="flex min-w-0 flex-1 flex-col gap-0.5">
          <Link
            to={{ pathname: `/prospects/${encodeURIComponent(row.id)}`, search }}
            aria-current={current ? 'page' : undefined}
            className="truncate text-sm font-semibold text-foreground after:absolute after:inset-0 after:rounded-lg focus-visible:outline-none focus-visible:after:ring-2 focus-visible:after:ring-ring"
          >
            {row.business_name}
          </Link>
          {about && <span className="truncate text-caption text-muted-foreground">{about}</span>}
        </div>
        <div className={cn('flex min-w-0 items-center gap-x-2 text-caption text-muted-foreground', wide && 'xl:shrink-0 xl:gap-x-4')}>
          <span className={cn('order-2 min-w-0 truncate', wide && 'xl:order-none xl:w-52')}>{group}</span>
          <span className={cn('shrink-0', wide && 'xl:w-32')}>
            <StatusWord status={row.status} />
          </span>
          <span className={cn('order-3 ms-auto shrink-0 whitespace-nowrap text-xs', wide && 'xl:order-none xl:ms-0 xl:w-24 xl:text-end')}>{formatRelative(row.created_at)}</span>
        </div>
      </div>
    </li>
  );
}
