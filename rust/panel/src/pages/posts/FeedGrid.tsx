import { useMemo } from 'react';
import { useTranslation } from 'react-i18next';
import type { Idea } from '@/api/ideas';
import type { PostRow } from '@/api/postsPage';
import { cn } from '@/components/ui';
import type { PlannedIdea } from './Plan';
import { Thumb } from './PostsTable';
import { formatName } from './words';

const COPY = {
  tr: { label: 'Instagram profilinin görüneceği hali', empty: 'Instagram paylaşımı yok.', account: 'Hesap' },
  en: { label: 'How the Instagram profile will look', empty: 'No Instagram posts.', account: 'Account' },
};
const at = (r: PostRow) => r.published_at ?? r.publish_at ?? '';

type Cell = { key: string; when: string; row: PostRow } | { key: string; when: string; plan: PlannedIdea };

/**
 * The profile as visitors will see it: three across, the newest first, what is planned above what
 * is out, each picture cut to the profile's 3:4. Covers that do not sit well side by side show
 * here before they go out. Stories never reach the profile's grid.
 */
export function FeedGrid({ rows, planned, onSelect, onIdea }: { rows: PostRow[]; planned: PlannedIdea[]; onSelect: (row: PostRow) => void; onIdea: (idea: Idea, day: string) => void }) {
  const { t, i18n } = useTranslation();
  const copy = i18n.language?.startsWith('en') ? COPY.en : COPY.tr;
  const cells = useMemo(() => {
    const posts: Cell[] = rows
      .filter((r) => r.channel?.kind === 'instagram' && r.format !== 'story' && r.status !== 'failed' && at(r))
      .map((row) => ({ key: row.id, when: at(row), row }));
    const ideas: Cell[] = planned
      .filter((p) => (!p.idea.channel || p.idea.channel === 'instagram') && p.idea.format !== 'story' && p.idea.format !== 'tiktok_video' && p.state !== 'late')
      .map((plan) => ({ key: plan.idea.id, when: `${plan.day}T12:00:00`, plan }));
    return [...posts, ...ideas].sort((a, b) => new Date(b.when).getTime() - new Date(a.when).getTime());
  }, [rows, planned]);
  if (!cells.length) return <p className="rounded-lg border border-dashed border-border-strong px-3 py-10 text-center text-sm text-muted-foreground">{copy.empty}</p>;
  return (
    <ul aria-label={copy.label} className="mx-auto grid max-w-md grid-cols-3 gap-0.5 overflow-hidden rounded-lg border border-border bg-border">
      {cells.map((c) => {
        const day = new Date(c.when).toLocaleDateString(i18n.language, { day: 'numeric', month: 'short' });
        const out = 'row' in c && !!c.row.published_at;
        const title = 'row' in c ? c.row.title : c.plan.idea.title;
        return (
          <li key={c.key} className="min-w-0">
            <button type="button" title={title} aria-label={`${day}: ${title}`} onClick={() => ('row' in c ? onSelect(c.row) : onIdea(c.plan.idea, c.plan.day))} className="relative block aspect-[3/4] w-full overflow-hidden bg-surface text-left focus-visible:z-10 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-ring">
              {'row' in c ? <Thumb cover={c.row.cover} format={c.row.format} size="h-full w-full !rounded-none !border-0" /> : (
                <span className="flex h-full flex-col justify-center gap-1 bg-surface-muted p-2 text-center text-xs text-muted-foreground">
                  <span className="line-clamp-4 font-medium [overflow-wrap:anywhere]">{title}</span>
                  <span>{formatName(t, c.plan.idea.format)}</span>
                </span>
              )}
              {!out && <span className={cn('absolute start-1 top-1 rounded bg-background/90 px-1.5 py-0.5 text-[0.6875rem] font-semibold')}>{day}</span>}
            </button>
          </li>
        );
      })}
    </ul>
  );
}
