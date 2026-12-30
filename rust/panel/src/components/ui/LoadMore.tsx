import { useTranslation } from 'react-i18next';
import { Button } from './Button';
import { cn } from './cn';

/** What a paged read says of itself (`useInfiniteQuery`'s answer has it). */
interface Paged { hasNextPage: boolean; isFetchingNextPage: boolean; isFetchNextPageError: boolean; fetchNextPage: () => Promise<unknown> }

/**
 * The end of a list that comes a page at a time: how much of it is on screen, and the rest on
 * demand. Once all is shown it only says so to a screen reader.
 */
export function LoadMore({ query, shown, total, className }: { query: Paged; shown: number; total: number; className?: string }) {
  const { t } = useTranslation();
  const more = query.hasNextPage;
  return (
    <div className={cn(more && 'mt-3 flex flex-wrap items-center justify-between gap-2', className)}>
      <p aria-live="polite" className={more ? 'text-sm tabular-nums text-muted-foreground' : 'sr-only'}>
        {t('common.shownOf', { shown, total })}
        {query.isFetchNextPageError && <span className="text-danger"> {t('common.moreFailed')}</span>}
      </p>
      {more && <Button type="button" variant="outline" size="sm" loading={query.isFetchingNextPage} onClick={() => void query.fetchNextPage()}>{t(query.isFetchNextPageError ? 'common.retry' : 'common.loadMore')}</Button>}
    </div>
  );
}
