import { useMemo } from 'react';
import { useTranslation } from 'react-i18next';
import { Link } from 'react-router-dom';
import { useQuery } from '@tanstack/react-query';
import { Lightbulb, PenLine } from 'lucide-react';
import { getFlowRecords } from '@/api/flow';
import { stageOf, type PostRow } from '@/api/postsPage';
import type { StageKey } from '@/api/content';
import { cn, Skeleton } from '@/components/ui';
import { groupCover, groupRows, type PostGroup } from './groups';
import { Thumb } from './PostsTable';

/** The studio's columns: where a content stands in its making, before it goes to the calendar. */
export const BOARD_COLUMNS: { key: string; stages: readonly StageKey[] }[] = [
  { key: 'idea', stages: ['hazirlik', 'fikir'] },
  { key: 'text', stages: ['metin'] },
  { key: 'visual', stages: ['gorsel'] },
  { key: 'adapt', stages: ['paket'] },
  { key: 'ready', stages: ['onay'] },
];
const MAKING: readonly StageKey[] = BOARD_COLUMNS.flatMap((c) => c.stages);

const COPY = {
  tr: {
    columns: { idea: 'Fikir', text: 'Metin', visual: 'Görsel', adapt: 'Uyarlama', ready: 'Takvime hazır' },
    hints: {
      idea: 'Üretime alınan fikirler',
      text: 'Yazısı hazırlanıyor',
      visual: 'Görseli ya da videosu yapılıyor',
      adapt: 'Her platforma göre uyarlanıyor',
      ready: 'Bitti, onayla Takvim\'e geçer',
    },
    empty: 'Burada içerik yok.',
    waits: 'Seni bekliyor',
    open: 'Üretimi aç',
    versions: '{{n}} platform',
    incoming: 'Fikir ve kampanyadan gelenler',
    incomingHint: 'Son fikirler. Planlanan her fikir Fikir sütununa düşer ve ajan üretmeye başlar; kendi fikrini aşağıdaki kutuya yaz.',
    noIncoming: 'Henüz fikir yok.',
    allIdeas: 'Tüm fikirler',
  },
  en: {
    columns: { idea: 'Idea', text: 'Text', visual: 'Visual', adapt: 'Adapting', ready: 'Ready for the calendar' },
    hints: {
      idea: 'Ideas taken into production',
      text: 'Its text is being written',
      visual: 'Its image or video is being made',
      adapt: 'Adapted to each platform',
      ready: 'Done; approved, it moves to the calendar',
    },
    empty: 'Nothing here.',
    waits: 'Waiting for you',
    open: 'Open production',
    versions: '{{n}} platforms',
    incoming: 'From Ideas and campaigns',
    incomingHint: 'Latest ideas. Each planned idea lands in the Idea column and the agent starts making it; write your own in the box below.',
    noIncoming: 'No idea yet.',
    allIdeas: 'All ideas',
  },
};
type Copy = (typeof COPY)['tr'];
export function useBoardCopy(): Copy {
  const { i18n } = useTranslation();
  return i18n.language?.startsWith('en') ? COPY.en : COPY.tr;
}

/** The least-made stage among a content's rows: where the content as a whole stands. */
function groupStage(group: PostGroup): StageKey {
  return group.members.map(stageOf).sort((a, b) => MAKING.indexOf(a) - MAKING.indexOf(b)).find((s) => MAKING.includes(s)) ?? stageOf(group.lead);
}

/** The ideas waiting for the studio on the map (records sent to `content`), newest first. */
function IncomingIdeas() {
  const copy = useBoardCopy();
  const inbox = useQuery({ queryKey: ['flow-records', 'board', 'ideas', 'produced'], queryFn: () => getFlowRecords('ideas', 'produced', 8) });
  const ideas = (inbox.data?.records ?? []).filter((r) => r.kind === 'idea');
  return (
    <section aria-labelledby="incoming-ideas" className="rounded-2xl border border-border bg-surface p-4">
      <div className="flex flex-wrap items-baseline justify-between gap-2">
        <h2 id="incoming-ideas" className="flex items-center gap-2 text-sm font-semibold"><Lightbulb aria-hidden="true" className="h-4 w-4 text-warning" />{copy.incoming}{ideas.length > 0 && <span className="rounded-full bg-warning-subtle px-2 text-xs text-warning">{ideas.length}</span>}</h2>
        <Link to="/ideas" className="text-xs text-muted-foreground underline">{copy.allIdeas}</Link>
      </div>
      <p className="mt-1 text-xs text-muted-foreground">{copy.incomingHint}</p>
      {inbox.isLoading ? <Skeleton className="mt-3 h-16 w-full" /> : ideas.length === 0 ? (
        <p className="mt-3 text-sm text-muted-foreground">{copy.noIncoming}</p>
      ) : (
        <ul className="mt-3 flex gap-3 overflow-x-auto pb-1">
          {ideas.map((idea) => (
            <li key={idea.id} className="w-64 shrink-0 rounded-xl border border-border bg-background p-3 text-sm">
              <p className="font-medium [overflow-wrap:anywhere]">{idea.title}</p>
              {idea.summary && <p className="mt-1 line-clamp-3 text-xs text-muted-foreground">{idea.summary}</p>}
            </li>
          ))}
        </ul>
      )}
    </section>
  );
}

function Card({ group, onOpen, selected }: { group: PostGroup; onOpen: (row: PostRow) => void; selected: boolean }) {
  const copy = useBoardCopy();
  const cover = groupCover(group);
  const waits = group.members.some((m) => m.waits.length > 0);
  const channels = new Set(group.members.map((m) => m.channel?.capability_id).filter(Boolean)).size;
  return (
    <li>
      <button
        type="button"
        onClick={() => onOpen(group.lead)}
        aria-label={`${group.lead.title}, ${copy.open}`}
        className={cn(
          'flex w-full items-start gap-3 rounded-xl border bg-background p-3 text-left text-sm shadow-xs transition hover:border-primary focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring',
          selected ? 'border-primary' : 'border-border',
        )}
      >
        <Thumb cover={cover.cover} format={cover.format} seconds={cover.media?.video_seconds ?? null} size="h-11 w-11" />
        <span className="min-w-0 flex-1">
          <span className="block font-medium leading-5 [overflow-wrap:anywhere]">{group.lead.title}</span>
          <span className="mt-1 flex flex-wrap items-center gap-1.5 text-xs text-muted-foreground">
            {waits && <span className="rounded-full bg-warning-subtle px-2 py-0.5 font-semibold text-warning">{copy.waits}</span>}
            {channels > 0 && <span>{copy.versions.replace('{{n}}', String(channels))}</span>}
            <PenLine aria-hidden="true" className="ml-auto h-3.5 w-3.5" />
          </span>
        </span>
      </button>
    </li>
  );
}

/**
 * Stüdyo's own screen: the contents in the making as a board, one column per step, each card
 * opening that content's production; no channels or dates, which are the calendar's.
 */
export function ProductionBoard({ rows, loading, onOpen, selectedKey, more }: {
  rows: PostRow[];
  loading: boolean;
  onOpen: (row: PostRow) => void;
  selectedKey?: string;
  more?: React.ReactNode;
}) {
  const copy = useBoardCopy();
  const groups = useMemo(() => groupRows(rows).filter((g) => MAKING.includes(groupStage(g))), [rows]);
  const byColumn = useMemo(() => {
    const map = new Map<string, PostGroup[]>(BOARD_COLUMNS.map((c) => [c.key, []]));
    for (const g of groups) {
      const stage = groupStage(g);
      const column = BOARD_COLUMNS.find((c) => c.stages.includes(stage));
      if (column) map.get(column.key)!.push(g);
    }
    return map;
  }, [groups]);
  return (
    <div className="flex min-w-0 flex-col gap-4">
      <IncomingIdeas />
      <div data-tour="posts-list" className="-mx-1 flex snap-x gap-3 overflow-x-auto px-1 pb-2" role="list" aria-label="Üretim panosu">
        {BOARD_COLUMNS.map((column) => {
          const items = byColumn.get(column.key) ?? [];
          return (
            <section key={column.key} role="listitem" aria-labelledby={`col-${column.key}`} className="flex w-[17rem] shrink-0 snap-start flex-col rounded-2xl border border-border bg-surface-muted/60 p-3 lg:w-auto lg:min-w-[13rem] lg:flex-1">
              <h2 id={`col-${column.key}`} className="flex items-center justify-between text-sm font-semibold">
                {copy.columns[column.key as keyof Copy['columns']]}
                <span className="rounded-full bg-background px-2 text-xs text-muted-foreground">{loading ? '…' : items.length}</span>
              </h2>
              <p className="mb-3 text-xs text-muted-foreground">{copy.hints[column.key as keyof Copy['hints']]}</p>
              {loading ? <Skeleton className="h-20 w-full" /> : items.length === 0 ? (
                <p className="text-xs text-muted-foreground">{copy.empty}</p>
              ) : (
                <ul className="flex flex-col gap-2">
                  {items.map((g) => <Card key={g.key} group={g} onOpen={onOpen} selected={g.key === selectedKey} />)}
                </ul>
              )}
            </section>
          );
        })}
      </div>
      {more}
    </div>
  );
}
