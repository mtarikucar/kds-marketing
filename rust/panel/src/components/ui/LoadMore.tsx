import { useTranslation } from 'react-i18next';
import { Button } from './Button';
import { cn } from './cn';

/** What a paged read says of itself (`useInfiniteQuery`'s answer has it). */
interface Paged { hasNextPage: boolean; isFetchingNextPage: boolean; fetchNextPage: () => Promise<unknown> }

/**
 * The end of a list that comes a page at a time: how much of it is on screen, and the rest on
 * demand. Every paged list ends with it, in the same place; it is gone once all is shown.
 */
export function LoadMore({ query, shown, total, className }: { query: Paged; shown: number; total: number; className?: string }) {
  const { t } = useTranslation();
  if (!query.hasNextPage) return null;
  return (
    <div className={cn('mt-3 flex flex-wrap items-center justify-between gap-2', className)}>
      <p aria-live="polite" className="text-sm tabular-nums text-muted-foreground">{t('common.shownOf', { shown, total })}</p>
      <Button type="button" variant="outline" size="sm" loading={query.isFetchingNextPage} onClick={() => void query.fetchNextPage()}>{t('common.loadMore')}</Button>
    </div>
  );
}
