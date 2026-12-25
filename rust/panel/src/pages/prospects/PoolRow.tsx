import { useTranslation } from 'react-i18next';
import { Link } from 'react-router-dom';
import type { ProspectRow, ProspectStatus, ScoreBucket } from '@/api/types';
import { cn } from '@/components/ui';
import { formatRelative } from '@/lib/format';
import { usePoolCopy } from './copy';

/** The columns of the list while it has the page to itself; beside an open prospect a row stacks. */
const COLUMNS = 'xl:grid xl:grid-cols-[minmax(0,2.2fr)_minmax(0,1.8fr)_minmax(0,1.3fr)_minmax(0,1.5fr)_7rem_6.5rem] xl:items-center xl:gap-x-4';

/** The latest score, the same mark in the list and on the prospect: green from the top band only. */
export function ScoreMark({ score, bucket, className }: { score: number | undefined; bucket: ScoreBucket | null; className?: string }) {
  const copy = usePoolCopy();
  return (
    <span
      title={score === undefined ? copy('noScore') : copy('score', { score })}
      className={cn(
        'flex h-9 w-9 shrink-0 items-center justify-center rounded-md text-sm font-semibold tabular-nums',
        bucket === '75-100' ? 'bg-success-subtle text-success' : 'bg-surface-muted',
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

/** The names of the columns, drawn only while the list has the page to itself. */
export function PoolColumns({ selecting }: { selecting: boolean }) {
  const { t } = useTranslation();
  const copy = usePoolCopy();
  return (
    <div aria-hidden="true" className="hidden items-center gap-3 border-b border-border bg-surface-muted/60 px-4 py-1.5 text-xs font-medium text-muted-foreground md:px-6 xl:flex">
      {selecting && <span className="w-4 shrink-0" />}
      <span className="w-9 shrink-0 text-center">{t('leads.prospects.columns.score')}</span>
      <div className={cn('min-w-0 flex-1', COLUMNS)}>
        <span>{t('leads.prospects.columns.business')}</span>
        <span>{t('leads.prospects.columns.sector')}</span>
        <span>{t('leads.prospects.columns.city')}</span>
        <span>{copy('fltSegment')}</span>
        <span>{t('leads.prospects.columns.status')}</span>
        <span className="text-end">{t('leads.prospects.columns.created')}</span>
      </div>
    </div>
  );
}

/** One prospect: the name opens it (the link covers the row); while selecting, the box picks it. */
export function PoolRow({
  row,
  audience,
  current,
  wide,
  selecting,
  checked,
  onToggle,
}: {
  row: ProspectRow;
  /** Whom it belongs to: its audience's name, else its purpose, when it has one. */
  audience?: string;
  current: boolean;
  /** The list has the page to itself: facts stand in columns on a wide screen. */
  wide: boolean;
  selecting: boolean;
  checked: boolean;
  onToggle: () => void;
}) {
  const { t, i18n } = useTranslation();
  const place = [row.district, row.city].filter(Boolean).join(', ');
  // In columns each fact is a cell of its own; stacked, the facts share a line.
  const line = cn('flex min-w-0 items-center gap-x-1.5 text-caption text-muted-foreground', wide && 'xl:contents');
  const cell = cn('truncate', wide && 'xl:text-sm');
  const dot = <span aria-hidden="true" className={cn('shrink-0', wide && 'xl:hidden')}>·</span>;
  return (
    <li
      className={cn(
        'relative flex items-center gap-3 border-b border-border/60 px-4 py-2.5',
        wide && 'md:px-6 xl:py-2',
        current ? 'bg-primary/10 shadow-[inset_3px_0_0_var(--primary)]' : 'hover:bg-surface-muted',
      )}
      data-testid="prospect-row"
    >
      {selecting && (
        <input
          type="checkbox"
          // Its hit area is the whole row, over the link, so a thumb need not find the box.
          className="z-10 h-4 w-4 shrink-0 before:absolute before:inset-0 before:content-['']"
          aria-label={t('leads.prospects.selectRow', { name: row.business_name })}
          checked={checked}
          onChange={onToggle}
        />
      )}
      <ScoreMark score={row.latest_score?.score} bucket={row.bucket} />
      <div className={cn('flex min-w-0 flex-1 flex-col gap-0.5', wide && COLUMNS)}>
        <Link
          to={`/prospects/${encodeURIComponent(row.id)}`}
          aria-current={current ? 'page' : undefined}
          className="truncate text-sm font-medium text-foreground after:absolute after:inset-0 focus-visible:outline-none focus-visible:after:ring-2 focus-visible:after:ring-inset focus-visible:after:ring-ring"
        >
          {row.business_name}
        </Link>
        <div className={line}>
          <span className={cell}>{row.sector ?? (wide || !place ? '—' : '')}</span>
          {row.sector && place && dot}
          <span className={cn(cell, 'max-xl:shrink-0', !wide && 'shrink-0', 'max-w-[60%] xl:max-w-none')}>{place}</span>
        </div>
        <div className={line}>
          <span className={cn(cell, 'order-3', wide && 'xl:order-none')}>{audience}</span>
          {audience && <span aria-hidden="true" className={cn('order-2 shrink-0', wide && 'xl:hidden')}>·</span>}
          <span className={cn('order-1 shrink-0', wide && 'xl:order-none xl:text-sm')}>
            <StatusWord status={row.status} />
          </span>
          <span className={cn('order-4 ms-auto shrink-0 whitespace-nowrap ps-2 text-xs', wide && 'xl:order-none xl:text-end')}>{formatRelative(row.created_at, i18n.language)}</span>
        </div>
      </div>
    </li>
  );
}
